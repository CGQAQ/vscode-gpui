//! The same columns in several lines of a text in a comparison, from the mouse
//! or the keyboard.
use super::*;
use crate::workbench::cursor_motion::column_select::{self, Step};

/// Most lines that a box can have.
const MOST: usize = 10_000;

/// Where a box begins and ends, as lines and visible columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Corners {
    from: (usize, usize),
    to: (usize, usize),
}

/// The last box. Keys change it as long as it is what is selected.
pub(super) struct Last {
    side: Side,
    ranges: Ranges,
    corners: Corners,
}

fn line(text: &Rope, row: usize) -> String {
    text.slice_line(row).to_string()
}

impl Corners {
    pub fn between(text: &Rope, from: usize, to: usize, tab: usize) -> Self {
        let place = |at: usize| {
            let row = text.offset_to_point(at).row;
            let before = text.slice(text.line_start_offset(row)..at).to_string();
            (row, columns::visible(&before, tab))
        };
        Self {
            from: place(from),
            to: place(to),
        }
    }

    /// The lines from the first corner to the other one.
    fn rows(self) -> impl Iterator<Item = usize> {
        let (first, last) = (self.from.0, self.to.0);
        let count = first.abs_diff(last) + 1;
        (0..count).map(move |by| match first <= last {
            true => first + by,
            false => first - by,
        })
    }

    /// What is selected in each line that shows.
    pub fn ranges(self, text: &Rope, tab: usize, shows: impl Fn(usize) -> bool) -> Ranges {
        let rows: Vec<_> = self.rows().filter(|&row| shows(row)).take(MOST).collect();
        let lines: Vec<_> = rows.iter().map(|&row| line(text, row)).collect();
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        let picked = column_select::select(&lines, self.from.1, self.to.1, tab);
        let picked = rows.into_iter().zip(picked).filter_map(|(row, columns)| {
            let (start, end) = columns?;
            let line = text.line_start_offset(row);
            let (start, end) = (line + start, line + end);
            Some(joined(&(start..start), &(end..end)))
        });
        picked.collect()
    }

    /// Move the second corner. `next` is the line below or above another one.
    fn step(
        &mut self,
        step: Step,
        (text, tab, page): (&Rope, usize, usize),
        next: impl Fn(usize, bool) -> Option<usize>,
    ) {
        let (row, column) = &mut self.to;
        match step {
            Step::Left => *column = column.saturating_sub(1),
            Step::Right => {
                let wide = |row| columns::visible(&line(text, row), tab);
                let widest = self.rows().take(MOST).map(wide).max();
                if self.to.1 < widest.unwrap_or(0) {
                    self.to.1 += 1;
                }
            }
            Step::Up(pages) | Step::Down(pages) => {
                let down = matches!(step, Step::Down(_));
                for _ in 0..if pages { page } else { 1 } {
                    let Some(there) = next(*row, down) else { break };
                    *row = there;
                }
            }
            Step::Stay | Step::Join | Step::Place { .. } => {}
        }
    }
}

impl State {
    /// Whether a line is not in a part that is folded away.
    fn shows(&self, side: Side, line: usize) -> bool {
        [true, false].map(|down| self.past_hidden(side, line, down)) == [line; 2]
    }

    /// The next line that shows.
    fn beside(&self, side: Side, line: usize, down: bool) -> Option<usize> {
        let next = match down {
            true => Some(line + 1).filter(|&line| line < self.source(side).len()),
            false => line.checked_sub(1),
        };
        let next = self.past_hidden(side, next?, down);
        self.shows(side, next).then_some(next)
    }
}

impl DiffEditor {
    /// Select a box and remember it.
    pub(super) fn select_box(&self, side: Side, corners: Corners, ranges: Ranges, cx: &mut App) {
        self.select(side, ranges, cx);
        self.state.select.columns.replace(Some(Last {
            side,
            ranges: self.selections(side, cx),
            corners,
        }));
    }

    /// Make a box from what is selected, or change it. Returns the place that
    /// has to be in sight.
    pub(super) fn step_columns(&self, side: Side, step: Step, cx: &mut App) -> Option<Pos> {
        let state = &self.state;
        let text = self.text(side)?.editor.read(cx).text().clone();
        let tab = state.options.get().tab;
        let selected = self.selections(side, cx);
        let goes_on = |last: &&Last| last.side == side && last.ranges == selected;
        let last = state.select.columns.borrow();
        let known = last.as_ref().filter(goes_on).map(|last| last.corners);
        drop(last);
        let mut corners = match known {
            Some(corners) => corners,
            None => {
                let (from, to) = ends(selected.first()?);
                Corners::between(&text, from, to, tab)
            }
        };
        corners.step(step, (&text, tab, self.page()), |line, down| {
            state.beside(side, line, down)
        });
        let ranges = corners.ranges(&text, tab, |line| state.shows(side, line));
        let far = ranges.last().map(|range| Pos::at(&text, ends(range).1));
        self.select_box(side, corners, ranges, cx);
        self.note_cursor(side, cx);
        far
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(corners: Corners, text: &Rope) -> Vec<(usize, usize)> {
        let ranges = corners.ranges(text, 4, |line| line != 2);
        let ranges = ranges.into_iter();
        ranges.map(|(range, _)| (range.start, range.end)).collect()
    }

    #[test]
    fn a_box_grows_by_lines_that_show_and_by_columns() {
        let text = Rope::from("abcdef\na\tx\nhidden\nab\nabcd");
        let next = |line: usize, down: bool| match (line, down) {
            (1, true) => Some(3),
            (3, false) => Some(1),
            (4, true) | (0, false) => None,
            (line, true) => Some(line + 1),
            (line, false) => Some(line - 1),
        };
        let mut corners = Corners::between(&text, 1, 1, 4);
        let mut go = |step| {
            corners.step(step, (&text, 4, 2), next);
            picked(corners, &text)
        };
        // A cursor in a tab is at one of its ends.
        assert_eq!(go(Step::Down(false)), [(1, 1), (8, 8)]);
        assert_eq!(go(Step::Down(false)), [(1, 1), (8, 8), (19, 19)]);
        assert_eq!(go(Step::Right), [(1, 2), (8, 8), (19, 20)]);
        assert_eq!(go(Step::Down(true)), [(1, 2), (8, 8), (19, 20), (22, 23)]);
        assert_eq!(go(Step::Up(true)), [(1, 2), (8, 8)]);
        assert_eq!(go(Step::Up(true)), [(1, 2)]);
        for _ in 0..9 {
            go(Step::Right);
        }
        // No further than the longest line.
        assert_eq!(corners.to, (0, 6));
        corners.step(Step::Left, (&text, 4, 2), next);
        assert_eq!(picked(corners, &text), [(1, 5)]);
    }

    #[test]
    fn a_box_can_go_up_and_to_the_left() {
        let text = Rope::from("abcdef\nabcdef");
        let corners = Corners::between(&text, 11, 2, 4);
        let ranges = corners.ranges(&text, 4, |_| true);
        assert_eq!(ranges, [(9..11, true), (2..4, true)]);
    }
}
