//! VS Code's "true inline view": in one column, a line in which only words
//! changed has one row. The words of the original are struck through in front
//! of the new ones.
use super::model::{Change, Layout, Model, Row};
use std::ops::Range;

/// Texts of the original in a displayed line of the modified text, with the
/// places that they are in front of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Lost(Vec<(usize, String)>);

impl Lost {
    pub fn len(&self) -> usize {
        self.0.iter().map(|(_, text)| text.len()).sum()
    }

    /// The line with these texts in it, and where they are then.
    pub fn join(&self, line: &str) -> (String, Vec<Range<usize>>) {
        let mut joined = String::with_capacity(line.len() + self.len());
        let mut places = Vec::new();
        let mut last = 0;
        for (at, text) in &self.0 {
            joined.push_str(&line[last..*at]);
            places.push(joined.len()..joined.len() + text.len());
            joined.push_str(text);
            last = *at;
        }
        joined.push_str(&line[last..]);
        (joined, places)
    }

    /// A place of the line in the joined one. It is behind a lost text there.
    pub fn joined(&self, at: usize) -> usize {
        let before = self.0.iter().take_while(|(place, _)| *place <= at);
        at + before.map(|(_, text)| text.len()).sum::<usize>()
    }

    /// The same for a range, which has no lost text at its ends.
    pub fn range(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.joined(range.start);
        let before = self.0.iter().take_while(|(place, _)| *place < range.end);
        let end = range.end + before.map(|(_, text)| text.len()).sum::<usize>();
        start..end.max(start)
    }

    /// The place of the line for one of the joined line.
    pub fn split(&self, at: usize) -> usize {
        let mut before = 0;
        for (place, text) in &self.0 {
            if at < place + before + text.len() {
                return (at - before).min(*place);
            }
            before += text.len();
        }
        at - before
    }
}

impl Change {
    /// Whether the rows for a layout have both texts beside each other.
    pub(super) fn pairs(&self, layout: Layout) -> bool {
        layout == Layout::Split || self.inline
    }
}

impl Model {
    /// Find the changes whose words fit into the lines of the modified text.
    pub(super) fn join_words(&mut self) {
        let mut marks = self.marks.iter().flatten().peekable();
        let (mut row, mut line) = (0, 0);
        for change in &mut self.changes {
            let mut fits = !change.old.is_empty() && change.old.len() == change.new.len();
            while let Some(mark) = marks.next_if(|mark| mark.new.start.line < change.new.end) {
                fits &= mark.old.start.line == mark.old.end.line;
                fits &= mark.new.start.line == mark.new.end.line;
                // Both lines are in the same row.
                fits &= mark.old.start.line.checked_sub(change.old.start)
                    == mark.new.start.line.checked_sub(change.new.start);
            }
            let mut lines = change.old.clone().zip(change.new.clone());
            fits = fits && lines.all(|(old, new)| self.old.line(old).1 == self.new.line(new).1);
            change.inline = fits;
            change.unified = row + change.old.start - line;
            row = change.end(Layout::Unified);
            line = change.old.end;
        }
        let inline = self.changes.iter().filter(|change| change.inline);
        let lines = inline.flat_map(|change| change.new.clone());
        self.lost_columns = lines.map(|line| self.lost(line).len()).max().unwrap_or(0);
    }

    /// Whether one column has both texts of this row in one line.
    pub(super) fn is_inline(&self, row: &Row) -> bool {
        let index = |line| self.changes.partition_point(|h| h.new.end <= line);
        let change = row.new.filter(|_| row.changed).map(index);
        let change = change.and_then(|index| self.changes.get(index));
        change.is_some_and(|change| change.inline)
    }

    /// What a line of an inline change had in the original.
    pub(super) fn lost(&self, line: usize) -> Lost {
        let index = self.changes.partition_point(|h| h.new.end <= line);
        let change = self.changes.get(index).filter(|change| change.inline);
        let Some(change) = change.filter(|change| change.new.start <= line) else {
            return Lost::default();
        };
        let old = change.old.start + line - change.new.start;
        let text = self.old.display(old, false);
        let marks = self.marks.as_deref().unwrap_or_default();
        let first = marks.partition_point(|mark| mark.new.start.line < line);
        let marks = marks[first..].iter();
        let mine = marks.take_while(|mark| mark.new.start.line == line);
        let shown = |spot: usize| self.old.display_offset(old, spot);
        let parts = mine.filter_map(|mark| {
            let lost = &text[shown(mark.old.start.column)..shown(mark.old.end.column)];
            let at = self.new.display_offset(line, mark.new.start.column);
            (!lost.is_empty()).then(|| (at, lost.to_owned()))
        });
        Lost(parts.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Rules, model::Source};
    use super::*;
    use std::sync::Arc;

    fn model(old: &str, new: &str) -> Model {
        let rules = Rules {
            advanced: true,
            inline: true,
            time: 5000,
            ..Rules::EXACT
        };
        let source = |text: &str| Arc::new(Source::new(text.into()));
        Model::with(source(old), source(new), rules)
    }

    #[test]
    fn places_go_to_the_joined_line_and_back() {
        let lost = Lost(vec![(2, "xyz".into()), (4, "!".into())]);
        let (joined, places) = lost.join("abcdef");
        assert_eq!(joined, "abxyzcd!ef");
        assert_eq!(places, [2..5, 7..8]);
        assert_eq!(
            [0, 1, 2, 3, 4, 6].map(|at| lost.joined(at)),
            [0, 1, 5, 6, 8, 10]
        );
        assert_eq!(lost.range(&(0..2)), 0..2);
        assert_eq!(lost.range(&(2..4)), 5..7);
        assert_eq!(lost.range(&(0..6)), 0..10);
        for at in 0..=6 {
            assert_eq!(lost.split(lost.joined(at)), at);
        }
        // Inside of a lost text.
        assert_eq!([2, 3, 4].map(|at| lost.split(at)), [2, 2, 2]);
    }

    #[test]
    fn changed_words_have_one_row() {
        let old = "same\nlet count = one;\nsame\nlast\n";
        let new = "same\nlet total = one + two;\nsame\nlast\n";
        let model = model(old, new);
        assert_eq!(model.rows(Layout::Unified), 4);
        assert_eq!(model.modified_row(1, Layout::Unified), Some(1));
        assert_eq!(model.original_row(1, Layout::Unified), Some(1));
        assert_eq!(model.original_row(3, Layout::Unified), Some(3));
        let row = model.row(1, Layout::Unified);
        assert_eq!((row.old, row.new), (Some(1), Some(1)));
        assert!(row.changed && row.insertion);
        let lost = model.lost(1);
        let line = model.new.display(1, true);
        let (joined, places) = lost.join(&line);
        let words: Vec<_> = places.into_iter().map(|at| &joined[at]).collect();
        assert_eq!(words, ["count"]);
        assert_eq!(joined, "let counttotal = one + two;");
        assert_eq!(model.lost(0), Lost::default());
        assert_eq!(model.lost_columns, 5);
        let range = model.modified_range(1..2, Layout::Unified).unwrap();
        assert_eq!((range.start.line, range.end.line), (1, 1));
    }

    #[test]
    fn whole_lines_keep_their_rows() {
        for (old, new) in [
            ("a\nb\n", "a\nx\nb\n"),
            ("a\nb\nc\n", "a\nc\n"),
            // The line at the end has no line feed on one side.
            ("a\nbee", "a\nbeer\n"),
        ] {
            let model = model(old, new);
            let change = &model.changes[0];
            assert!(!change.inline, "{old:?}");
            let (old, new) = change.ranges();
            assert_eq!(
                change.end(Layout::Unified) - change.start(Layout::Unified),
                old.len() + new.len()
            );
        }
    }

    #[test]
    fn rows_after_an_inline_change_stay_in_line() {
        let old = "one two\nsame\nb\nsame too\nlast\n";
        let new = "one three\nsame\nsame too\nmore\nlast\n";
        let model = model(old, new);
        for layout in [Layout::Split, Layout::Unified] {
            for line in 0..5 {
                let row = model.modified_row(line, layout).unwrap();
                assert_eq!(model.row(row, layout).new, Some(line), "{layout:?}");
                let row = model.original_row(line, layout).unwrap();
                assert_eq!(model.row(row, layout).old, Some(line), "{layout:?}");
            }
            for row in 0..model.rows(layout) {
                let other = match layout {
                    Layout::Split => Layout::Unified,
                    Layout::Unified => Layout::Split,
                };
                let there = model.translate(row, layout, other);
                assert!(there < model.rows(other), "{row} {layout:?}");
            }
        }
        assert_eq!(model.rows(Layout::Unified), 6);
    }
}
