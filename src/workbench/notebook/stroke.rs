//! What an edit did at each cursor of a text, to do the same at the cursors
//! of other texts.
use crate::document::{Pos, Ranges, Tracked};
use gpui_kit::component::input::Rope;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stroke {
    /// How many characters before and after the selection are replaced too.
    left: usize,
    right: usize,
    text: String,
    /// Where the selection is in the new text.
    after: Range<usize>,
}

fn sorted(ranges: &Ranges) -> Vec<Range<usize>> {
    let mut sorted: Vec<_> = ranges.iter().map(|(range, _)| range.clone()).collect();
    sorted.sort_by_key(|range| range.start);
    sorted
}

/// A range with some more characters on both sides.
fn widen(text: &str, range: &Range<usize>, left: usize, right: usize) -> Range<usize> {
    let before = text[..range.start].chars().rev().take(left);
    let after = text[range.end..].chars().take(right);
    let [before, after] = [
        before.map(char::len_utf8).sum(),
        after.map(char::len_utf8).sum(),
    ];
    let (before, after): (usize, usize) = (before, after);
    range.start - before..range.end + after
}

fn same_start(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count()
}

fn same_end(a: &str, b: &str) -> usize {
    let (a, b) = (a.bytes().rev(), b.bytes().rev());
    a.zip(b).take_while(|(a, b)| a == b).count()
}

impl Stroke {
    /// The one stroke that leads from a text and its cursors to another one.
    /// Nothing if the edit wasn't the same at each cursor.
    pub fn between(old: &str, before: &Ranges, new: &str, after: &Ranges) -> Option<Self> {
        let (before, after) = (sorted(before), sorted(after));
        let (first, last) = (before.first()?, before.last()?);
        let (now, end) = (after.first()?, after.last()?);
        if before.len() != after.len() || old == new {
            return None;
        }
        let (start, tail) = (same_start(old, new), same_end(old, new));
        // Between these two is what changed, or where it can have been.
        let (a, b) = (start, old.len() - tail);
        if a.min(b) > last.end || a.max(b) < first.start {
            return None;
        }
        let start = start.min(first.start).min(now.start);
        let start = new.floor_char_boundary(old.floor_char_boundary(start));
        let most = (old.len() - last.end).min(new.len() - end.end);
        let most = most.min(old.len() - start).min(new.len() - start);
        let tail = tail.min(most);
        let tail = old.len() - old.ceil_char_boundary(old.len() - tail);
        let tail = new.len() - new.ceil_char_boundary(new.len() - tail);
        let (left, right) = (&old[start..first.start], &old[last.end..old.len() - tail]);
        let breaks = left.matches('\n').count() + right.matches('\n').count();
        let [left, right] = [left, right].map(|text| text.chars().count());
        let gone: usize = before
            .iter()
            .map(|range| widen(old, range, left, right).len())
            .sum();
        let added = (new.len() + gone).checked_sub(old.len())?;
        let length = added / before.len();
        // Deleting joins two lines. More than that is something else, like an
        // import that comes with a suggestion.
        if breaks > 1 || breaks == 1 && length > 0 {
            return None;
        }
        let stroke = Self {
            left,
            right,
            text: new.get(start..start + length)?.to_owned(),
            after: now.start - start..now.end - start,
        };
        // Texts repeat themselves, so only trying it out tells for sure.
        let cursors = before.iter().map(|range| (range.clone(), false)).collect();
        let (_, made, ranges) = stroke.apply(old, &cursors);
        (made == new && sorted(&ranges) == after).then_some(stroke)
    }

    /// Do it at the cursors of a text. Returns the edits, the new text and
    /// the cursors in it.
    pub fn apply(&self, text: &str, cursors: &Ranges) -> (Tracked, String, Ranges) {
        let mut order: Vec<_> = (0..cursors.len()).collect();
        order.sort_by_key(|&index| cursors[index].0.start);
        let (mut made, mut from) = (String::new(), 0);
        let mut edits = Vec::new();
        let mut ranges = cursors.clone();
        for index in order {
            let (range, reversed) = &cursors[index];
            let wide = widen(text, range, self.left, self.right);
            // Cursors that are close to each other don't take the same text.
            let start = wide.start.max(from);
            let end = wide.end.max(start);
            made.push_str(&text[from..start]);
            let at = made.len();
            made.push_str(&self.text);
            from = end;
            ranges[index] = (at + self.after.start..at + self.after.end, *reversed);
            if start < end || !self.text.is_empty() {
                edits.push((start..end, self.text.len()));
            }
        }
        made.push_str(&text[from..]);
        (Tracked::new(edits), made, ranges)
    }
}

/// How far a selection has moved, in lines and columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shift {
    start: (isize, isize),
    end: (isize, isize),
    reversed: bool,
}

impl Shift {
    pub fn between(text: &Rope, from: &Range<usize>, to: &(Range<usize>, bool)) -> Self {
        let delta = |from: usize, to: usize| {
            let (from, to) = (Pos::at(text, from), Pos::at(text, to));
            (
                to.line as isize - from.line as isize,
                to.character as isize - from.character as isize,
            )
        };
        Self {
            start: delta(from.start, to.0.start),
            end: delta(from.end, to.0.end),
            reversed: to.1,
        }
    }

    /// Move the selections of another text as far, but not out of it.
    pub fn apply(&self, text: &Rope, cursors: &Ranges) -> Ranges {
        let moved = |at: usize, (lines, columns): (isize, isize)| {
            let at = Pos::at(text, at);
            let Some(line) = at.line.checked_add_signed(lines) else {
                return 0;
            };
            let character = at.character.saturating_add_signed(columns);
            Pos { line, character }.byte(text)
        };
        let moved = |(range, _): &(Range<usize>, bool)| {
            let [a, b] = [moved(range.start, self.start), moved(range.end, self.end)];
            (a.min(b)..a.max(b), self.reversed)
        };
        cursors.iter().map(moved).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts with selections between square brackets, or carets as `|`.
    fn read(marked: &str) -> (String, Ranges) {
        let (mut text, mut ranges, mut start) = (String::new(), Ranges::new(), 0);
        for c in marked.chars() {
            match c {
                '|' => ranges.push((text.len()..text.len(), false)),
                '[' => start = text.len(),
                ']' => ranges.push((start..text.len(), false)),
                c => text.push(c),
            }
        }
        (text, ranges)
    }

    /// Repeat in the last text what led from the first to the second one.
    fn repeat(old: &str, new: &str, other: &str) -> Option<String> {
        let ((old, before), (new, after)) = (read(old), read(new));
        let stroke = Stroke::between(&old, &before, &new, &after)?;
        let (text, cursors) = read(other);
        let (edits, mut made, ranges) = stroke.apply(&text, &cursors);
        assert!(edits.fits(&text, &made));
        for (range, _) in ranges.iter().rev() {
            if range.is_empty() {
                made.insert(range.start, '|');
            } else {
                made.insert(range.end, ']');
                made.insert(range.start, '[');
            }
        }
        Some(made)
    }

    #[test]
    fn other_cursors_do_what_the_first_ones_did() {
        for (old, new, other, wanted) in [
            // Typing over a word, and going on.
            ("[a] = 1", "x| = 1", "b + [a] + [a]", Some("b + x| + x|")),
            ("xx| = 1", "xxx| = 1", "xx| xx|", Some("xxx| xxx|")),
            // Several cursors here.
            ("[a] + [a]", "x| + x|", "[a]", Some("x|")),
            ("a|, a|, a|", "|, |, |", "a|\na|", Some("|\n|")),
            // Back and forward in letters that look the same.
            ("aa|a", "a|a", "ba|", Some("b|")),
            ("a|aa", "a|a", "a|b", Some("a|")),
            ("é|", "|", "aü| ü|", Some("a| |")),
            // The second half of a pair appears after the cursor.
            ("(|", "(|)", "f(| g(|", Some("f(|) g(|)")),
            ("[a]", "([a])", "[a] [a]", Some("([a]) ([a])")),
            // A suggestion replaces what is there already.
            ("fo|", "Foo()|", "fo| fo|", Some("Foo()| Foo()|")),
            // Nothing to take away.
            ("a|", "|", "|b", Some("|b")),
            // A different text at each cursor, or an edit somewhere else.
            ("| |", "a| b|", "|", None),
            ("a| b", "a| c", "a|", None),
            ("x\n\nfo|", "use a\nx\n\nfoo|", "fo|", None),
            ("a\n|b", "a|b", "c\n|d", Some("c|d")),
            ("a|", "a|", "a|", None),
        ] {
            let found = repeat(old, new, other);
            assert_eq!(found.as_deref(), wanted, "{old:?} {new:?} {other:?}");
        }
    }

    #[test]
    fn cursors_side_by_side_share_what_is_between_them() {
        assert_eq!(repeat("ab|", "|", "ab|c|").as_deref(), Some("||"));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn other_cursors_move_as_far() {
        let moved = |old: &str, from, to: (Range<usize>, bool), other: &str| {
            let (text, cursors) = read(other);
            let shift = Shift::between(&Rope::from(old), &from, &to);
            let ranges = shift.apply(&Rope::from(text.as_str()), &cursors);
            ranges
                .into_iter()
                .map(|(range, _)| range)
                .collect::<Vec<_>>()
        };
        // Right, down, and with a selection.
        assert_eq!(moved("ab", 0..0, (1..1, false), "|xy |z"), [1..1, 4..4]);
        assert_eq!(moved("ab\ncd", 1..1, (4..4, false), "x|y\nzw"), [4..4]);
        assert_eq!(moved("ab", 0..1, (0..2, false), "[x]y"), [0..2]);
        // Not over the end of a line or of the text.
        assert_eq!(moved("abcd", 0..0, (4..4, false), "|x\ny"), [1..1]);
        assert_eq!(moved("ab\ncd", 3..3, (0..0, false), "|x"), [0..0]);
        assert_eq!(moved("ab\ncd", 0..0, (3..3, false), "|xy"), [2..2]);
    }
}
