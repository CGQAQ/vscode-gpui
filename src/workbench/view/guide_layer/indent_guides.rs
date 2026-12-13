//! Indentation guides in buffer coordinates. A folded region can span millions
//! of lines, so only return entries for rows the editor laid out.
use gpui_kit::component::input::{Rope, RopeExt};
use std::ops::Range;

// Bound work when a caret is far off screen or a blank run crosses a large fold.
const CONTEXT_ROWS: usize = 2048;
const PREFIX_BYTES: usize = 4096;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Guide {
    pub depth: usize,
    /// One-based guide number. Guide 1 is at column zero.
    pub active_depth: Option<usize>,
}

/// One entry per ascending, zero-based buffer row in `rows`.
pub(super) fn guides(
    text: &Rope,
    tab_size: usize,
    indent_size: usize,
    rows: &[usize],
    caret: usize,
    off_side: bool,
) -> Vec<Guide> {
    let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else {
        return Vec::new();
    };
    let mut model = Model {
        text,
        lines: text.lines_len(),
        tab_size: tab_size.max(1),
        indent_size: indent_size.max(1),
        off_side,
        blank: 0..0,
        blank_depth: 0,
    };
    let active = model.active(first, last, caret);
    rows.iter()
        .map(|&row| {
            let depth = model.depth(row);
            let active_depth = active.as_ref().and_then(|(scope, level)| {
                (scope.contains(&row) && depth >= *level).then_some(*level)
            });
            Guide {
                depth,
                active_depth,
            }
        })
        .collect()
}

struct Model<'a> {
    text: &'a Rope,
    lines: usize,
    tab_size: usize,
    indent_size: usize,
    off_side: bool,
    // Adjacent whitespace-only rows all share the same two neighbors.
    blank: Range<usize>,
    blank_depth: usize,
}

impl Model<'_> {
    /// Visual indentation in columns, before rounding to a guide number.
    fn columns(&self, row: usize) -> Option<usize> {
        let line = self.text.slice_line(row);
        let mut width: usize = 0;
        for (i, b) in line.bytes().take(PREFIX_BYTES).enumerate() {
            match b {
                b' ' => width = width.saturating_add(1),
                b'\t' => width = width.saturating_add(self.tab_size - width % self.tab_size),
                b'\r' if i + 1 == line.len() => return None,
                _ => return Some(width),
            }
        }
        // An unbounded whitespace prefix is not worth scanning on every paint.
        (line.len() > PREFIX_BYTES).then_some(0)
    }

    fn depth(&mut self, row: usize) -> usize {
        if row >= self.lines {
            return 0;
        }
        if self.blank.contains(&row) {
            return self.blank_depth;
        }
        let step = self.indent_size;
        if let Some(width) = self.columns(row) {
            return width.div_ceil(step);
        }

        let mut start = row;
        let mut end = row + 1;
        let above = (0..row).rev().take(CONTEXT_ROWS).find_map(|r| {
            let width = self.columns(r);
            if width.is_none() {
                start = r;
            }
            width
        });
        let below = (end..self.lines).take(CONTEXT_ROWS).find_map(|r| {
            let width = self.columns(r);
            if width.is_none() {
                end = r + 1;
            }
            width
        });
        self.blank = start..end;
        self.blank_depth = match (above, below) {
            (Some(a), Some(b)) if a < b => a / step + 1,
            (Some(a), Some(b)) if a == b || self.off_side => b.div_ceil(step),
            (Some(_), Some(b)) => b / step + 1,
            _ => 0,
        };
        self.blank_depth
    }

    fn active(&mut self, first: usize, last: usize, caret: usize) -> Option<(Range<usize>, usize)> {
        if caret >= self.lines || caret.abs_diff(caret.clamp(first, last)) > CONTEXT_ROWS {
            return None;
        }
        let current = self.depth(caret);
        // On a scope boundary, prefer an immediate child below, then above.
        // A jump of more than one level is not a scope boundary.
        let (anchor, level) = if self.depth(caret + 1).checked_sub(1) == Some(current) {
            (caret + 1, current + 1)
        } else if caret > 0 && self.depth(caret - 1).checked_sub(1) == Some(current) {
            (caret - 1, current + 1)
        } else if current > 0 {
            (caret, current)
        } else {
            return None;
        };
        // Test hidden buffer rows too, since even a single dedent ends a scope.
        let mut start = anchor;
        let mut end = anchor;
        while start > first.max(caret.saturating_sub(CONTEXT_ROWS))
            && self.depth(start - 1) >= level
        {
            start -= 1;
        }
        while end < last.min(caret.saturating_add(CONTEXT_ROWS)) && self.depth(end + 1) >= level {
            end += 1;
        }
        Some((start..end + 1, level))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(source: &str, off_side: bool) -> Vec<usize> {
        let text = Rope::from(source);
        let rows = (0..text.lines_len()).collect::<Vec<_>>();
        guides(&text, 4, 2, &rows, 0, off_side)
            .iter()
            .map(|g| g.depth)
            .collect()
    }

    fn active(source: &str, rows: &[usize], caret: usize) -> Vec<usize> {
        guides(&Rope::from(source), 4, 2, rows, caret, false)
            .iter()
            .map(|g| g.active_depth.unwrap_or(0))
            .collect()
    }

    #[test]
    fn tabs_advance_to_stops_before_partial_indents_round_up() {
        assert_eq!(
            levels("x\n x\n   x\n \tx\n\t x\n\t \tx\n x", false),
            [0, 1, 2, 2, 3, 4, 0]
        );
        assert_eq!(guides(&Rope::from("\tx"), 0, 0, &[0], 0, false)[0].depth, 1);
    }

    #[test]
    fn blank_runs_use_neighbor_columns_even_outside_the_viewport() {
        let text = Rope::from("  header\n\n \t\r\n     child\n\n   peer\n\n  end");
        let subset = |off_side| {
            guides(&text, 4, 2, &[1, 2, 4, 6], 0, off_side)
                .iter()
                .map(|g| g.depth)
                .collect::<Vec<_>>()
        };
        assert_eq!(subset(false), [2, 2, 2, 2]);
        assert_eq!(subset(true), [2, 2, 2, 1]);
        assert_eq!(levels("\n   a\n\n   b\n \n", false), [0, 2, 2, 2, 0, 0]);
        assert_eq!(levels("a\n\n      b\n\nc", true), [0, 1, 3, 0, 0]);
    }

    #[test]
    fn boundary_prefers_next_child_then_previous_and_excludes_header() {
        let source = "  before\nroot\n  child\n    inner\n  sibling\nend";
        let rows = &[0, 1, 2, 3, 4, 5];
        assert_eq!(active(source, rows, 1), [0, 0, 1, 1, 1, 0]);
        assert_eq!(active(source, rows, 2), [0, 0, 0, 2, 0, 0]);
        assert_eq!(active(source, rows, 4), [0, 0, 0, 2, 0, 0]);
        assert_eq!(active(source, rows, 5), [0, 0, 1, 1, 1, 0]);
        assert_eq!(active("root\n    jump", &[0, 1], 0), [0, 0]);
    }

    #[test]
    fn sparse_rows_keep_scope_across_children_but_stop_at_hidden_dedent() {
        let text = "  one\n  two\n      child\n  three\nend\n  next";
        assert_eq!(active(text, &[0, 3, 5], 1), [1, 1, 0]);
        assert_eq!(active(text, &[3, 5], 0), [1, 0]);
        assert_eq!(active(text, &[0, 3], 5), [0, 0]);
        assert_eq!(active("  a\n\n  b", &[0, 1, 2], 1), [1, 1, 1]);
    }

    #[test]
    fn empty_viewport_and_distant_rows_do_not_expand_the_result() {
        let mut text = Rope::from("  x");
        text.insert(text.len(), &"\n  x".repeat(CONTEXT_ROWS * 4));
        assert!(guides(&text, 4, 2, &[], 0, false).is_empty());
        let last = text.lines_len() - 1;
        let result = guides(&text, 4, 2, &[0, last], 0, false);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].active_depth, Some(1));
        assert_eq!(
            result[1],
            Guide {
                depth: 1,
                active_depth: None
            }
        );
    }
}
