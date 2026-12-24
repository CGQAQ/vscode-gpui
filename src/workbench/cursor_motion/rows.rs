//! Translate between logical lines and the laid-out rows GPUI actually draws.
//! Folded lines disappear from the display map. CodeLens spacer rows are
//! present for layout but never consume a cursor movement.
use super::*;
use std::cell::OnceCell;

pub(super) struct Rows<'a> {
    state: &'a EditorState,
    pub(super) text: &'a str,
    tab_size: usize,
    mapped: bool,
    viewport: OnceCell<Range<usize>>,
    /// Left and Right stop only where a tab would end.
    stops: bool,
    /// Something else is in place of the first line.
    covered: bool,
}

impl<'a> Rows<'a> {
    pub(super) fn new(state: &'a EditorState, text: &'a str, tab_size: usize) -> Self {
        let map = state.display_map();
        Self {
            state,
            text,
            tab_size,
            mapped: map.wrap_row_count() > 0 && map.text().len() == text.len(),
            viewport: OnceCell::new(),
            stops: false,
            covered: false,
        }
    }

    pub(super) fn below(self, covered: bool) -> Self {
        Self { covered, ..self }
    }

    pub(super) fn stopping(self, stops: bool) -> Self {
        Self { stops, ..self }
    }

    /// The tab stop beside a cursor in an indentation.
    pub(super) fn stop(&self, at: usize, right: bool) -> Option<usize> {
        let line = self.stops.then(|| self.line(at))?;
        let toward = match right {
            true => stops::Toward::Right,
            false => stops::Toward::Left,
        };
        let text = &self.text[line.clone()];
        stops::stop(text, at - line.start, self.tab_size, toward).map(|at| line.start + at)
    }

    /// Use display rows that will be shown instead of those laid out now.
    pub(super) fn showing(self, rows: Option<Range<usize>>) -> Self {
        if let Some(rows) = rows {
            let start = self.fragment(rows.start).start;
            let end = self.fragment(rows.end.max(rows.start + 1) - 1).end;
            let _ = self.viewport.set(start..end);
        }
        self
    }

    fn logical(&self, line: usize) -> Range<usize> {
        let rope = self.state.text();
        rope.line_start_offset(line)..rope.line_end_offset(line)
    }

    pub(super) fn line(&self, at: usize) -> Range<usize> {
        self.logical(self.state.text().offset_to_point(at).row)
    }

    pub(super) fn first(&self, row: &Range<usize>) -> usize {
        let s = &self.text[row.clone()];
        row.start + s.find(|c| c != ' ' && c != '\t').unwrap_or_default()
    }

    pub(super) fn row(&self, at: usize, trailing: bool) -> usize {
        if self.mapped {
            self.state.display_map().offset_to_display_row(at, trailing)
        } else {
            self.state.text().offset_to_point(at).row
        }
    }

    pub(super) fn fragment(&self, row: usize) -> Range<usize> {
        if !self.mapped {
            return self.logical(row);
        }
        let map = self.state.display_map();
        map.display_row_column_to_offset(row, 0)
            ..map.display_row_column_to_offset(row, self.text.len())
    }

    pub(super) fn wrap(&self, at: usize, trailing: bool) -> Range<usize> {
        let range = self.fragment(self.row(at, trailing));
        if at < range.start || at > range.end {
            self.line(at)
        } else {
            range
        }
    }

    pub(super) fn step(&self, row: usize, down: bool) -> Option<usize> {
        let map = self.state.display_map();
        let count = if self.mapped {
            map.display_row_count()
        } else {
            self.state.text().lines_len()
        };
        let mut next = row;
        loop {
            next = if down { next + 1 } else { next.checked_sub(1)? };
            let is_covered = self.covered && !down && self.mapped;
            if next >= count || is_covered && map.display_row_to_buffer_line(next) == 0 {
                return None;
            }
            if !self.mapped || !map.is_spacer_row(next) {
                return Some(next);
            }
        }
    }

    pub(super) fn horizontal(
        &self,
        wrap: Range<usize>,
        head: usize,
        right: bool,
        count: usize,
        half: bool,
    ) -> usize {
        let near = columns::near(self.text, wrap, head, right, count, half);
        let at = self
            .stop(near, right)
            .unwrap_or_else(|| columns::beside(self.text, near, right));
        let line = self.state.text().offset_to_point(at).row;
        if self.mapped && self.state.display_map().is_buffer_line_hidden(line) {
            let row = self.row(head, !right);
            return self.step(row, right).map_or(head, |target| {
                let row = self.fragment(target);
                if right { row.start } else { row.end }
            });
        }
        at
    }

    pub(super) fn blank(&self, head: usize, trailing: bool, down: bool, wrapped: bool) -> usize {
        let mut row = if wrapped {
            self.row(head, trailing)
        } else {
            self.state.text().offset_to_point(head).row
        };
        let mut skip_blanks = true;
        loop {
            let range = if wrapped {
                self.fragment(row)
            } else {
                self.logical(row)
            };
            let blank = self.text[range.clone()]
                .trim_matches([' ', '\t'])
                .is_empty();
            if !skip_blanks && blank {
                return range.start;
            }
            skip_blanks &= blank;
            let next = if wrapped {
                self.step(row, down)
            } else if down {
                (row + 1 < self.state.text().lines_len()).then_some(row + 1)
            } else {
                row.checked_sub(1)
            };
            let Some(next) = next else { return range.start };
            row = next;
        }
    }

    fn destination(
        &self,
        at: usize,
        trailing: bool,
        down: bool,
        count: usize,
        unit: &Unit,
    ) -> Option<Range<usize>> {
        let rope = self.state.text();
        let map = self.state.display_map();
        if *unit == Unit::Wrapped && self.mapped {
            if count >= map.display_row_count() {
                return None;
            }
            let mut row = self.row(at, trailing);
            for _ in 0..count {
                row = self.step(row, down)?;
            }
            return Some(self.fragment(row));
        }
        let line = rope.offset_to_point(at).row;
        if *unit == Unit::Folded {
            if !self.mapped || map.folded_ranges().is_empty() {
                let target = if down {
                    line.saturating_add(count).min(rope.lines_len() - 1)
                } else {
                    line.saturating_sub(count)
                };
                return Some(self.logical(target));
            }
            let mut target = line;
            for _ in 0..count {
                let span = map.buffer_line_to_display_row_range(target)?;
                let row = if down { span.end - 1 } else { span.start };
                let Some(next) = self.step(row, down) else {
                    break;
                };
                target = map.display_row_to_buffer_line(next);
            }
            return Some(self.logical(target));
        }
        let target = if down {
            line.checked_add(count)?
        } else {
            line.checked_sub(count)?
        };
        (target < rope.lines_len()).then(|| self.logical(target))
    }

    /// The start of the first line in sight.
    fn top(&self) -> usize {
        let map = self.state.display_map();
        let last = map
            .buffer_line_to_display_row_range(0)
            .filter(|_| self.mapped);
        let next = last.and_then(|rows| self.step(rows.end - 1, true));
        next.map_or(0, |row| self.fragment(row).start)
    }

    fn align(&self, target: Range<usize>, column: usize, goal: &mut Goal) -> usize {
        let (byte, actual) = columns::offset(&self.text[target.clone()], column, self.tab_size);
        let offset = target.start + byte;
        goal.remember(column, actual);
        goal.trailing = offset == target.end && !target.is_empty();
        offset
    }

    pub(super) fn vertical(
        &self,
        head: usize,
        old: Goal,
        down: bool,
        count: usize,
        unit: &Unit,
        goal: &mut Goal,
    ) -> Option<usize> {
        let row = |at, trailing| {
            if *unit == Unit::Wrapped {
                self.wrap(at, trailing)
            } else {
                self.line(at)
            }
        };
        let origin = row(head, old.trailing);
        let column = old.target(columns::visible(
            &self.text[origin.start..head],
            self.tab_size,
        ));
        if let Some(target) = self.destination(head, old.trailing, down, count, unit) {
            if *unit == Unit::Folded && target == origin {
                return None;
            }
            return Some(self.align(target, column, goal));
        }
        // Overshooting moves to the document boundary. Hitting that same
        // boundary again discards any preferred column.
        let edge = match down {
            true => self.text.len(),
            false if self.covered => self.top(),
            false => 0,
        };
        if head != edge {
            let actual = columns::visible(&self.text[row(edge, down).start..edge], self.tab_size);
            goal.remember(column, actual);
        }
        Some(edge)
    }

    fn viewport(&self) -> &Range<usize> {
        self.viewport.get_or_init(|| {
            let spans = view::viewport::visible_bytes(self.state);
            match (spans.first(), spans.last()) {
                (Some(first), Some(last)) => first.start..last.end,
                _ => 0..self.text.len(),
            }
        })
    }

    pub(super) fn view_line(&self, to: &Destination, count: usize) -> usize {
        let rope = self.state.text();
        let viewport = self.viewport();
        let start = rope.offset_to_point(viewport.start);
        let end = rope.offset_to_point(viewport.end).row;
        let first = (start.row + usize::from(start.column > 0)).min(end);
        let line = match to {
            Destination::ViewTop => first.saturating_add(count - 1).min(end),
            Destination::ViewBottom => end.saturating_sub(count - 1).max(first),
            _ => (start.row + end).div_ceil(2),
        };
        self.first(&self.logical(line))
    }

    pub(super) fn clamp_to_view(&self, head: usize, old: Goal, goal: &mut Goal) -> Option<usize> {
        let viewport = self.viewport();
        let first = self.row(viewport.start, false);
        let end = self.row(viewport.end, true);
        let last = self.step(end, false).unwrap_or(first).max(first);
        let row = self.row(head, old.trailing);
        if (first..=last).contains(&row) {
            return None;
        }
        let column = old.target(columns::visible(
            &self.text[self.wrap(head, old.trailing).start..head],
            self.tab_size,
        ));
        Some(self.align(self.fragment(row.clamp(first, last)), column, goal))
    }
}
