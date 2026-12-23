//! The two versions of a file as one text: removed lines stand in front of the
//! lines that replace them.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Side {
    Both,
    Removed,
    Added,
}

/// A line of the text, with its numbers in the two versions, from one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub side: Side,
    /// Nothing has replaced the line, or it replaces nothing.
    pub whole: bool,
    pub old: Option<usize>,
    pub new: Option<usize>,
}

#[derive(Debug, Default)]
pub(in crate::workbench) struct Inline {
    pub text: String,
    pub rows: Vec<Row>,
    /// The rows of each change, and how many of them were removed.
    pub changes: Vec<(Range<usize>, usize)>,
    /// What differs within changed lines, as bytes of the text.
    pub parts: Vec<(Range<usize>, Side)>,
    /// How many digits the longest line number has.
    pub digits: usize,
}

/// The parts of two texts between what they have in common at both ends.
fn differing(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let same = |(a, b): &(char, char)| a == b;
    let count = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
        pairs.take_while(same).map(|(a, _)| a.len_utf8()).sum()
    };
    let start = count(&mut old.chars().zip(new.chars()));
    let (a, b) = (&old[start..], &new[start..]);
    let end = count(&mut a.chars().rev().zip(b.chars().rev()));
    (start..old.len() - end, start..new.len() - end)
}

/// The lines of a file, as Code - OSS counts them.
pub(in crate::workbench) fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

impl Inline {
    /// The changes are ranges of lines in both versions, in order.
    pub fn new(before: &str, after: &str, changes: &[(Range<usize>, Range<usize>)]) -> Self {
        let (before, after) = (lines(before), lines(after));
        let mut all = Self {
            digits: before.len().max(after.len()).ilog10() as usize + 1,
            ..Default::default()
        };
        let (mut old, mut new) = (0, 0);
        for (a, b) in changes {
            // The marks can be about a slightly older text.
            let a = a.start.clamp(old, before.len())..a.end.clamp(old, before.len());
            let b = b.start.clamp(new, after.len())..b.end.clamp(new, after.len());
            all.same(&after, new..b.start, a.start);
            all.change(&before, &after, a.clone(), b.clone());
            (old, new) = (a.end.max(a.start), b.end.max(b.start));
        }
        all.same(&after, new..after.len(), old + after.len() - new);
        // Lines end with a break, but the last one does not.
        all.text.pop();
        all
    }

    fn push(&mut self, line: &str, row: Row) {
        self.text.push_str(line);
        self.text.push('\n');
        self.rows.push(row);
    }

    /// Lines that both versions have. The original ones end before a line.
    fn same(&mut self, after: &[&str], range: Range<usize>, old_end: usize) {
        let count = range.len();
        for (ix, new) in range.enumerate() {
            let row = Row {
                side: Side::Both,
                whole: false,
                old: (old_end + ix + 1).checked_sub(count),
                new: Some(new + 1),
            };
            self.push(after[new], row);
        }
    }

    fn change(&mut self, before: &[&str], after: &[&str], a: Range<usize>, b: Range<usize>) {
        let first = self.rows.len();
        let whole = a.is_empty() || b.is_empty();
        let from = self.text.len();
        for old in a.clone() {
            let row = Row {
                side: Side::Removed,
                whole,
                old: Some(old + 1),
                new: None,
            };
            self.push(before[old], row);
        }
        let middle = self.text.len();
        for new in b.clone() {
            let row = Row {
                side: Side::Added,
                whole,
                old: None,
                new: Some(new + 1),
            };
            self.push(after[new], row);
        }
        self.changes.push((first..self.rows.len(), a.len()));
        if whole {
            return;
        }
        // Lines belong together one by one, if there are as many.
        let mut pairs = vec![];
        if a.len() == b.len() {
            let (mut x, mut y) = (from, middle);
            for (old, new) in a.zip(b) {
                let (old, new) = (before[old].len(), after[new].len());
                pairs.push((x..x + old, y..y + new));
                (x, y) = (x + old + 1, y + new + 1);
            }
        } else {
            pairs.push((from..middle - 1, middle..self.text.len() - 1));
        }
        for (a, b) in pairs {
            let (old, new) = differing(&self.text[a.clone()], &self.text[b.clone()]);
            for (start, part, side) in [(a.start, old, Side::Removed), (b.start, new, Side::Added)]
            {
                if !part.is_empty() {
                    let part = start + part.start..start + part.end;
                    self.parts.push((part, side));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(all: &Inline) -> Vec<(Side, Option<usize>, Option<usize>)> {
        let rows = all.rows.iter();
        rows.map(|row| (row.side, row.old, row.new)).collect()
    }

    #[test]
    fn removed_lines_stand_in_front_of_added_ones() {
        let all = Inline::new(
            "one\r\ntwo\r\nthree\r\ngone\r\nend",
            "new\none\ntoo\nthree\nend",
            &[(0..0, 0..1), (1..2, 2..3), (3..4, 4..4)],
        );
        assert_eq!(all.text, "new\none\ntwo\ntoo\nthree\ngone\nend");
        use Side::*;
        assert_eq!(
            numbers(&all),
            [
                (Added, None, Some(1)),
                (Both, Some(1), Some(2)),
                (Removed, Some(2), None),
                (Added, None, Some(3)),
                (Both, Some(3), Some(4)),
                (Removed, Some(4), None),
                (Both, Some(5), Some(5)),
            ]
        );
        assert_eq!(all.changes, [(0..1, 0), (2..4, 1), (5..6, 1)]);
        let whole = all.rows.iter().map(|row| row.whole).collect::<Vec<_>>();
        assert_eq!(whole, [true, false, false, false, false, true, false]);
        let parts = all.parts.iter();
        let parts = parts.map(|(part, side)| (&all.text[part.clone()], *side));
        assert_eq!(parts.collect::<Vec<_>>(), [("w", Removed), ("o", Added)]);
    }

    #[test]
    fn a_change_at_the_end_keeps_the_last_line_breaks() {
        let all = Inline::new("a\n", "a", &[(1..2, 1..1)]);
        assert_eq!((all.text.as_str(), all.rows.len()), ("a\n", 2));
        let all = Inline::new("a", "a\nb\n", &[(1..1, 1..3)]);
        assert_eq!((all.text.as_str(), all.rows.len()), ("a\nb\n", 3));
        let all = Inline::new("", "", &[]);
        assert_eq!((all.text.as_str(), all.rows.len()), ("", 1));
    }

    #[test]
    fn blocks_of_different_lengths_are_compared_as_a_whole() {
        let all = Inline::new("f(a, b)", "f(a,\n  b)", &[(0..1, 0..2)]);
        let parts = all.parts.iter().map(|(part, _)| &all.text[part.clone()]);
        assert_eq!(parts.collect::<Vec<_>>(), ["\n "]);
        assert_eq!(differing("é", "è"), (0..2, 0..2));
        assert_eq!(differing("aa", "aaa"), (2..2, 2..3));
        assert_eq!(differing("", "x"), (0..0, 0..1));
    }

    #[test]
    fn marks_of_an_older_text_stay_within_the_new_one() {
        let changes = [(1..2, 1..2), (4..9, 3..9)];
        let all = Inline::new("a\nb\nc", "a\nB", &changes);
        assert_eq!(all.text, "a\nb\nB");
        assert_eq!(all.digits, 1);
    }
}
