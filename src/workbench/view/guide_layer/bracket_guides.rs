//! Lines between the brackets of a pair, placed as in Code OSS.
use super::*;
use brackets::{Brackets, find::Pair};
use gpui_kit::component::input::RopeExt;
use guides::{BracketGuides, Which};
use std::collections::HashMap;

/// A line under or over the row of a bracket, from the column of the
/// vertical line or from the opening bracket to the bracket itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Across {
    row: usize,
    from: Start,
    to: Range<usize>,
    is_top: bool,
    color: u32,
}

#[derive(Clone, Debug, PartialEq)]
enum Start {
    Column(usize),
    Bracket(Range<usize>),
}

/// A line along the rows of a pair. The first row has it only where the
/// text wraps after the bracket.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Down {
    column: usize,
    rows: Range<usize>,
    open: Range<usize>,
    /// The last row has text in front of the closing bracket.
    close: Option<Range<usize>>,
    color: u32,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Lines {
    down: Vec<Down>,
    across: Vec<Across>,
}

/// What an indentation guide has to know about its row.
#[derive(Default)]
pub(super) struct Taken {
    pub columns: Vec<usize>,
}

/// Columns left of a place, or a few more than the limit.
fn column(text: &Rope, at: usize, tab_size: usize, limit: usize) -> usize {
    let start = text.line_start_offset(text.offset_to_point(at).row);
    let mut column = 0;
    for c in text.slice(start..at).chars() {
        if column > limit {
            break;
        }
        column += match c {
            '\t' => tab_size - column % tab_size,
            _ => 1,
        };
    }
    column
}

fn has_text_before(text: &Rope, at: usize) -> bool {
    let start = text.line_start_offset(text.offset_to_point(at).row);
    let mut before = text.slice(start..at).chars();
    before.any(|c| !c.is_whitespace())
}

pub(super) fn lines(
    text: &Rope,
    pairs: &[&Pair],
    active: Option<&Pair>,
    style: BracketGuides,
    rows: Range<usize>,
    color: impl Fn(&Pair, bool) -> Option<u32>,
) -> Lines {
    let tab_size = style.tab_size.max(1);
    let mut lines = Lines::default();
    for pair in pairs {
        let is_active = active.is_some_and(|active| std::ptr::eq(active, *pair));
        let Some(close) = &pair.close else { continue };
        if !is_active && style.pairs == Which::Active {
            continue;
        }
        let Some(color) = color(pair, is_active && style.highlight) else {
            continue;
        };
        let has_across = style.across == Which::All || style.across == Which::Active && is_active;
        let first = text.offset_to_point(pair.open.start).row;
        let last = text.offset_to_point(close.start).row;
        if first == last {
            if has_across {
                lines.across.push(Across {
                    row: first,
                    from: Start::Bracket(pair.open.clone()),
                    to: close.clone(),
                    is_top: false,
                    color,
                });
            }
            continue;
        }
        let opens = column(text, pair.open.start, tab_size, pair.indent);
        let closes = column(text, close.start, tab_size, pair.indent);
        let column = opens.min(closes).min(pair.indent);
        let is_inside = has_text_before(text, close.start);
        lines.down.push(Down {
            column,
            rows: first..last + usize::from(is_inside),
            open: pair.open.clone(),
            close: is_inside.then(|| close.clone()),
            color,
        });
        let ends = [
            (first, opens, &pair.open, false),
            (last, closes, close, !is_inside),
        ];
        for (row, place, bracket, is_top) in ends {
            if has_across && rows.contains(&row) && place > column {
                lines.across.push(Across {
                    row,
                    from: Start::Column(column),
                    to: bracket.clone(),
                    is_top,
                    color,
                });
            }
        }
    }
    lines
}

impl Lines {
    pub(super) fn read(
        editor: &EditorState,
        brackets: &Brackets,
        style: BracketGuides,
    ) -> Option<Self> {
        let rows = editor.visible_row_range().filter(|rows| !rows.is_empty())?;
        let text = editor.text();
        let last = rows.end.min(text.lines_len()).checked_sub(1)?;
        let shown = text.line_start_offset(rows.start)..text.line_end_offset(last);
        let active = brackets.found.enclosing(editor.cursor());
        let pairs = brackets.found.within(shown);
        // An edit just before this frame can leave a pair without its place.
        let is_known = |pair: &&Pair| {
            let close = pair.close.as_ref();
            close.is_some_and(|close| close.end <= text.len() && pair.open.end <= close.start)
        };
        let pairs: Vec<_> = pairs.into_iter().filter(is_known).collect();
        let color = |pair: &Pair, is_active| brackets.guide_color(pair, is_active);
        Some(lines(text, &pairs, active, style, rows, color))
    }

    /// Indentation guides give way to the lines of brackets.
    pub(super) fn taken(&self, rows: &[usize]) -> HashMap<usize, Taken> {
        let mut taken = HashMap::<usize, Taken>::new();
        for line in &self.across {
            taken.entry(line.row).or_default();
        }
        for line in &self.down {
            let from = rows.partition_point(|row| *row <= line.rows.start);
            let to = rows.partition_point(|row| *row < line.rows.end);
            for row in rows.get(from..to).unwrap_or_default() {
                taken.entry(*row).or_default().columns.push(line.column);
            }
        }
        taken
    }

    pub(super) fn paint(
        &self,
        layout: &Layout,
        editor: &EditorState,
        rows: &[usize],
        window: &mut Window,
    ) {
        let line = px(1.);
        let place = |range: &Range<usize>| editor.range_to_bounds(range);
        for guide in &self.down {
            let x = layout.origin + layout.cell * guide.column as f32;
            if x + line <= layout.clip.left() || x >= layout.clip.right() {
                continue;
            }
            let from = rows.partition_point(|row| *row < guide.rows.start);
            let to = rows.partition_point(|row| *row < guide.rows.end);
            for row in rows.get(from..to).unwrap_or_default() {
                let Some(bounds) = editor.row_bounds(*row) else {
                    continue;
                };
                let (mut top, mut bottom) = (bounds.top(), bounds.bottom());
                if *row == guide.rows.start {
                    let Some(open) = place(&guide.open) else {
                        continue;
                    };
                    top = open.top() + layout.height;
                }
                if let Some(close) = &guide.close
                    && *row + 1 == guide.rows.end
                    && let Some(close) = place(close)
                {
                    bottom = close.top() + layout.height;
                }
                if !layout.reaches_wraps(editor, *row, bounds, x) {
                    bottom = bottom.min(bounds.top() + layout.height);
                }
                if bottom > top {
                    window.paint_quad(fill(
                        Bounds::from_corners(point(x, top), point(x + line, bottom)),
                        rgba(guide.color),
                    ));
                }
            }
        }
        for guide in &self.across {
            let Some(to) = place(&guide.to) else { continue };
            let mut left = match &guide.from {
                Start::Column(column) => layout.origin + layout.cell * *column as f32,
                Start::Bracket(open) => match place(open) {
                    Some(open) if open.top() == to.top() => open.right(),
                    // The pair continues on another line of wrapped text.
                    Some(_) => layout.origin,
                    None => continue,
                },
            };
            left = left.max(layout.clip.left());
            let y = match guide.is_top {
                true => to.top(),
                false => to.top() + layout.height - line,
            };
            if to.left() > left {
                window.paint_quad(fill(
                    Bounds::from_corners(point(left, y), point(to.left(), y + line)),
                    rgba(guide.color),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brackets::find::{Languages, find};

    const STYLE: BracketGuides = BracketGuides {
        pairs: Which::All,
        across: Which::All,
        highlight: true,
        tab_size: 4,
    };

    /// `column:rows` for each vertical line, and `row:column-bracket` with
    /// `^` or `_` for each other one. The active pair has a star.
    fn shown(source: &str, cursor: usize, style: BracketGuides) -> String {
        let languages = Languages {
            main: "plaintext".into(),
            tab_size: style.tab_size,
            ..Default::default()
        };
        let found = find(source, &languages).unwrap();
        let text = Rope::from(source);
        let pairs = found.within(0..source.len());
        let rows = 0..text.lines_len();
        let color = |_: &Pair, active| Some(u32::from(active));
        let lines = lines(&text, &pairs, found.enclosing(cursor), style, rows, color);
        let star = |color| if color == 1 { "*" } else { "" };
        let down = lines.down.iter().map(|line| {
            let rows = &line.rows;
            format!(
                "{}:{}-{}{}",
                line.column,
                rows.start,
                rows.end,
                star(line.color)
            )
        });
        let across = lines.across.iter().map(|line| {
            let from = match &line.from {
                Start::Column(column) => column.to_string(),
                Start::Bracket(_) => "(".into(),
            };
            let place = if line.is_top { "^" } else { "_" };
            let to = &source[line.to.clone()];
            format!("{}:{from}{place}{to}{}", line.row, star(line.color))
        });
        down.chain(across).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_line_connects_both_brackets_at_the_smallest_column() {
        assert_eq!(shown("f {\n  a\n}", 0, STYLE), "0:0-2 0:0_{");
        assert_eq!(shown("  f(\n    a\n    )", 0, STYLE), "3:0-2 2:3^)");
        assert_eq!(shown("f(\n\ta\n\t)", 0, STYLE), "1:0-2 2:1^)");
        // The closing bracket has text in front of it.
        assert_eq!(shown("{\n    a }", 0, STYLE), "0:0-2 1:0_}");
        assert_eq!(shown("a (b)", 0, STYLE), "0:(_)");
        // Text that stands further to the left moves the line.
        assert_eq!(shown("  {\nx\n  }", 0, STYLE), "0:0-2 0:0_{ 2:0^}");
    }

    #[test]
    fn the_pair_around_the_cursor_can_be_the_only_one() {
        let text = "{\n  (\n    a\n  )\n}";
        let at = text.find('a').unwrap();
        assert_eq!(shown(text, at, STYLE), "0:0-4 2:1-3*");
        let active = BracketGuides {
            pairs: Which::Active,
            ..STYLE
        };
        assert_eq!(shown(text, at, active), "2:1-3*");
        assert_eq!(shown(text, text.len(), active), "");
        let plain = BracketGuides {
            highlight: false,
            ..STYLE
        };
        assert_eq!(shown(text, at, plain), "0:0-4 2:1-3");
        let text = "a {\n  b(c)\n}";
        let some = BracketGuides {
            across: Which::Active,
            ..STYLE
        };
        assert_eq!(shown(text, text.find('b').unwrap(), some), "0:0-2* 0:0_{*");
        let none = BracketGuides {
            across: Which::None,
            ..STYLE
        };
        assert_eq!(shown(text, 0, none), "0:0-2");
    }

    #[test]
    fn indentation_guides_know_which_places_are_taken() {
        let source = "f {\n  a\n  b\n}\nc";
        let languages = Languages {
            main: "plaintext".into(),
            tab_size: 2,
            ..Default::default()
        };
        let found = find(source, &languages).unwrap();
        let text = Rope::from(source);
        let pairs = found.within(0..source.len());
        let lines = lines(&text, &pairs, None, STYLE, 0..5, |_, _| Some(1));
        let taken = lines.taken(&[0, 1, 2, 3, 4]);
        let mut rows: Vec<_> = taken
            .iter()
            .map(|(row, t)| (*row, t.columns.len()))
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, [(0, 0), (1, 1), (2, 1)]);
    }
}
