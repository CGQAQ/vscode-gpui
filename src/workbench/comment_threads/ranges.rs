//! Commands that go through the lines of a file that can have comments, and
//! through those that have some.
use super::*;

pub(in crate::workbench) const NEXT_RANGE: &str = "editor.action.nextCommentingRange";
pub(in crate::workbench) const PREVIOUS_RANGE: &str = "editor.action.previousCommentingRange";
pub(in crate::workbench) const NEXT_COMMENTED: &str = "editor.action.nextCommentedRangeAction";
pub(in crate::workbench) const PREVIOUS_COMMENTED: &str =
    "editor.action.previousCommentedRangeAction";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        NEXT_RANGE | PREVIOUS_RANGE | NEXT_COMMENTED | PREVIOUS_COMMENTED
    )
}

/// Ranges on lines that touch are one.
fn joined(ranges: impl Iterator<Item = Range>) -> Vec<Range> {
    let mut ranges: Vec<_> = ranges.collect();
    ranges.sort_unstable();
    let mut all: Vec<Range> = vec![];
    for range in ranges {
        match all.last_mut() {
            Some(last) if range[0] <= last[2] + 1 => {
                if (range[2], range[3]) > (last[2], last[3]) {
                    (last[2], last[3]) = (range[2], range[3]);
                }
            }
            _ => all.push(range),
        }
    }
    all
}

/// The range after or before the one with this line. The first one comes
/// after the last one.
fn beside(ranges: &[Range], line: usize, back: bool) -> Option<Range> {
    let found = match back {
        true => ranges.iter().rfind(|range| range[2] < line),
        false => ranges.iter().find(|range| range[0] > line),
    };
    let around = if back { ranges.last() } else { ranges.first() };
    found.or(around).copied()
}

impl Workbench {
    /// Select a part of the text that has the comments.
    fn select_reviewed(&self, from: Pos, to: Pos, cx: &mut Context<Self>) {
        let editor = self.review_editor();
        match (&self.tabs[self.active], editor) {
            (Tab::Diff(diff, _), Some(editor)) => diff.select_in(editor, (from, to), cx),
            _ => self.set_selection(self.active, from, to, cx),
        }
    }

    pub(in crate::workbench) fn go_to_comment_range(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selection) = self.comment_selection(cx) else {
            return;
        };
        if self.comment_resource().is_none() || !self.commenting() {
            return;
        }
        let back = matches!(id, PREVIOUS_RANGE | PREVIOUS_COMMENTED);
        let at = |line, character| Pos { line, character };
        if matches!(id, NEXT_RANGE | PREVIOUS_RANGE) {
            let controllers = self.commenting_here().iter();
            let ranges = joined(controllers.flat_map(|c| c.ranges.iter().copied()));
            let Some(range) = beside(&ranges, selection[2], back) else {
                return;
            };
            let to = match back {
                true => at(range[2], range[3]),
                false => at(range[0], range[1]),
            };
            self.select_reviewed(to, to, cx);
            if self.reader_optimized() {
                let (first, last) = (range[0] + 1, range[2] + 1);
                let text = match first == last {
                    true => format!("Line {first}"),
                    false => format!("Lines {first} to {last}"),
                };
                self.announce(text, cx);
            }
        } else {
            let threads = self.comments.data.threads.iter();
            let mut threads: Vec<_> = threads
                .filter(|t| self.current_thread(t))
                .filter_map(|t| Some((t.range?, t.key(), t.revision)))
                .collect();
            threads.sort_unstable();
            let found = match back {
                true => (threads.iter()).rfind(|(r, ..)| r[..2] < selection[..2]),
                false => (threads.iter()).find(|(r, ..)| r[..2] > selection[2..]),
            };
            let Some(&(range, key, revision)) = found else {
                return;
            };
            let (from, to) = (at(range[0], range[1]), at(range[2], range[3]));
            self.select_reviewed(from, to, cx);
            self.focus_editor(w, cx);
            self.review_action(key, revision, None, Action::Collapse(true), w, cx);
            return;
        }
        self.focus_editor(w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_that_touch_are_one_and_the_last_leads_to_the_first() {
        let ranges = joined([[9, 0, 9, 4], [2, 0, 3, 5], [4, 0, 5, 1], [3, 0, 3, 2]].into_iter());
        assert_eq!(ranges, [[2, 0, 5, 1], [9, 0, 9, 4]]);
        assert_eq!(beside(&ranges, 0, false), Some([2, 0, 5, 1]));
        assert_eq!(beside(&ranges, 3, false), Some([9, 0, 9, 4]));
        assert_eq!(beside(&ranges, 9, false), Some([2, 0, 5, 1]));
        assert_eq!(beside(&ranges, 9, true), Some([2, 0, 5, 1]));
        assert_eq!(beside(&ranges, 3, true), Some([9, 0, 9, 4]));
        assert_eq!(beside(&[], 3, true), None);
    }
}
