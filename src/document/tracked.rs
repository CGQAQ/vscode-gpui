//! Follow text while something else changes it: extensions, formatters and
//! the other views of a file. The rules are those of VS Code's tracked ranges.
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Selections as the editor returns them: byte ranges, and whether the cursor
/// is at the start.
pub type Ranges = Vec<(Range<usize>, bool)>;

/// One replacement, as the extension host reports it. Offsets count UTF-16
/// units in the earlier text, with line feeds only.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Span {
    start: usize,
    end: usize,
    length: usize,
    /// A cursor inside the replaced text keeps its place where it can.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stays: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub old: Range<usize>,
    pub new: Range<usize>,
    stays: bool,
}

/// How one text became another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tracked(Vec<Edit>);

/// Where a mark at the edge of a replacement goes.
#[derive(Clone, Copy, PartialEq)]
enum Pull {
    /// The mark decides.
    Own,
    Move,
    Stay,
}

fn is_before(at: usize, sticks: bool, edge: usize, pull: Pull) -> bool {
    match at.cmp(&edge) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => match pull {
            Pull::Own => sticks,
            Pull::Move => false,
            Pull::Stay => true,
        },
    }
}

impl Edit {
    /// `sticks` keeps a mark in front of text that is added right there.
    fn follow(&self, at: usize, sticks: bool) -> usize {
        let Range { start, end } = self.old;
        let (removed, added) = (end - start, self.new.len());
        let pull = |stay| match (self.stays, stay) {
            (false, _) => Pull::Move,
            (true, true) => Pull::Stay,
            (true, false) => Pull::Own,
        };
        let common = removed.min(added);
        if is_before(at, sticks, start, pull(removed > 0))
            || common > 0
                && self.stays
                && is_before(at, sticks, start + common, pull(removed > added))
        {
            at
        } else if is_before(at, sticks, end, pull(false)) {
            start + added
        } else {
            at + added - removed
        }
    }
}

impl Tracked {
    pub fn changed(&self) -> bool {
        !self.0.is_empty()
    }

    /// Sorted, disjoint replacements of an earlier text, with the length of
    /// what is new.
    pub fn new(edits: impl IntoIterator<Item = (Range<usize>, usize)>) -> Self {
        let (mut last, mut last_new) = (0, 0);
        let edits = edits.into_iter().map(|(old, length)| {
            let start = last_new + old.start - last;
            (last, last_new) = (old.end, start + length);
            Edit {
                old,
                new: start..last_new,
                stays: true,
            }
        });
        Self(edits.collect())
    }

    /// Replacements that follow one another, each in the text that the one
    /// before has left. Those that touch become one.
    pub fn sequence(edits: impl IntoIterator<Item = (Range<usize>, usize)>) -> Self {
        let mut all = Vec::<Edit>::new();
        for (range, length) in edits {
            let first = all.partition_point(|edit| edit.new.end < range.start);
            let last = all.partition_point(|edit| edit.new.start <= range.end);
            let (mut old, mut new) = (range.clone(), range.clone());
            if first < last {
                let (a, b) = (&all[first], &all[last - 1]);
                new = a.new.start.min(range.start)..b.new.end.max(range.end);
                old = a.old.start - (a.new.start - new.start)..b.old.end + new.end - b.new.end;
            } else if let Some(before) = first.checked_sub(1).map(|i| &all[i]) {
                let back = |at: usize| before.old.end + at - before.new.end;
                old = back(range.start)..back(range.end);
            }
            let shift = |at: usize| at + length - range.len();
            new.end = shift(new.end);
            for later in &mut all[last..] {
                later.new = shift(later.new.start)..shift(later.new.end);
            }
            let stays = true;
            all.splice(first..last, [Edit { old, new, stays }]);
        }
        all.retain(|edit| edit.old != edit.new || !edit.old.is_empty());
        Self(all)
    }

    /// Whether the text outside of the edits is the same.
    pub fn fits(&self, old: &str, new: &str) -> bool {
        let (mut last, mut last_new) = (0, 0);
        self.0.iter().all(|edit| {
            let same = old.get(last..edit.old.start) == new.get(last_new..edit.new.start)
                && old.is_char_boundary(edit.old.start)
                && new.is_char_boundary(edit.new.start);
            (last, last_new) = (edit.old.end, edit.new.end);
            same
        }) && old.get(last..).is_some()
            && old.get(last..) == new.get(last_new..)
    }

    /// The edits an extension reported, if they lead from one text to the
    /// other.
    pub fn from_spans(old: &str, new: &str, spans: &[Span]) -> Option<Self> {
        let (mut from, mut to) = (Units::new(old), Units::new(new));
        let mut edits = Vec::with_capacity(spans.len());
        let (mut last, mut last_new, mut shift) = (0, 0, 0isize);
        for span in spans {
            let start = from.byte(span.start)?;
            let added = to.byte(span.start.checked_add_signed(shift)?)?;
            let end = from.byte(span.end)?;
            shift += span.length as isize - (span.end - span.start) as isize;
            let added_end = to.byte(span.end.checked_add_signed(shift)?)?;
            if old[last..start] != new[last_new..added] {
                return None;
            }
            (last, last_new) = (end, added_end);
            edits.push(Edit {
                old: start..end,
                new: added..added_end,
                stays: span.stays,
            });
        }
        (old[last..] == new[last_new..]).then_some(Self(edits))
    }

    /// The edits to follow if nobody reported them.
    pub fn between(old: &str, new: &str) -> Self {
        let whole = splice(old, new);
        let edits = if old == new {
            Vec::new()
        } else {
            changed_lines(old, new, whole)
        };
        Self(edits)
    }

    /// What to tell extensions about the edits of an earlier text.
    pub fn spans(&self, old: &str, new: &str) -> Vec<Span> {
        let (mut last, mut end) = (0, 0);
        let spans = self.0.iter().map(|edit| {
            let start = end + units(&old[last..edit.old.start]);
            end = start + units(&old[edit.old.clone()]);
            last = edit.old.end;
            Span {
                start,
                end,
                length: units(&new[edit.new.clone()]),
                stays: false,
            }
        });
        spans.collect()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Edit> {
        self.0.iter()
    }

    /// How much longer the text is now.
    pub fn growth(&self) -> isize {
        let growth = |edit: &Edit| edit.new.len() as isize - edit.old.len() as isize;
        self.0.iter().map(growth).sum()
    }

    /// How much text these edits replace and insert.
    pub fn size(&self) -> usize {
        let size = |edit: &Edit| edit.old.len() + edit.new.len();
        self.0.iter().map(size).sum()
    }

    /// Everything between the first and the last edit.
    pub fn cover(&self) -> Option<(Range<usize>, Range<usize>)> {
        let (first, last) = (self.0.first()?, self.0.last()?);
        Some((first.old.start..last.old.end, first.new.start..last.new.end))
    }

    /// Where a mark is now. `sticks` keeps it in front of text that was added
    /// right there.
    pub fn place(&self, mut at: usize, sticks: bool) -> usize {
        let count = self.0.partition_point(|edit| edit.old.start <= at);
        for edit in self.0[..count].iter().rev() {
            if edit.old.end < at {
                return at - edit.old.end + edit.new.end;
            }
            at = edit.follow(at, sticks);
        }
        at
    }

    /// Selections grow with text that was added at their edges.
    pub fn follow(&self, ranges: &Ranges) -> Ranges {
        ranges
            .iter()
            .map(|(range, reversed)| {
                let start = self.place(range.start, !range.is_empty());
                let end = self.place(range.end, false);
                (start.min(end)..end, *reversed)
            })
            .collect()
    }

    /// Marked text does not grow with text that was added at its edges.
    pub fn mark(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.place(range.start, false);
        start..self.place(range.end, true).max(start)
    }
}

/// Long texts are compared in pieces of this size, because the system compares
/// a piece much faster than a loop does.
const PIECE: usize = 1024;

fn same_start(a: &[u8], b: &[u8]) -> usize {
    let (left, right) = (a.as_chunks::<PIECE>().0, b.as_chunks::<PIECE>().0);
    let pieces = left.iter().zip(right);
    let start = pieces.take_while(|(a, b)| a == b).count() * PIECE;
    let rest = a[start..].iter().zip(&b[start..]);
    start + rest.take_while(|(a, b)| a == b).count()
}

fn same_end(a: &[u8], b: &[u8]) -> usize {
    let pieces = a.rchunks_exact(PIECE).zip(b.rchunks_exact(PIECE));
    let size = pieces.take_while(|(a, b)| a == b).count() * PIECE;
    let (a, b) = (&a[..a.len() - size], &b[..b.len() - size]);
    let rest = a.iter().rev().zip(b.iter().rev());
    size + rest.take_while(|(a, b)| a == b).count()
}

// GPUI uses byte offsets. Even where changed scalars share a UTF-8 prefix
// or suffix, never place the splice or a restored caret inside a scalar.
/// The one replacement that leads from one text to another.
pub fn splice(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let start = old.floor_char_boundary(same_start(old.as_bytes(), new.as_bytes()));
    let suffix = same_end(&old.as_bytes()[start..], &new.as_bytes()[start..]);
    let end = old.ceil_char_boundary(old.len() - suffix);
    (start..end, start..new.len() - (old.len() - end))
}

/// How many UTF-16 units a text has. The first byte of a letter counts, and
/// that of a letter with four bytes counts twice.
pub fn units(text: &str) -> usize {
    let count = |byte: &u8| u8::from(byte & 0xc0 != 0x80) + u8::from(*byte >= 0xf0);
    // Small sums let the compiler look at many bytes at once.
    let few = |bytes: &[u8]| bytes.iter().map(count).sum::<u8>();
    let parts = text.as_bytes().chunks(120);
    parts.map(|bytes| usize::from(few(bytes))).sum()
}

/// Find offsets that count UTF-16 units, from the first to the last.
struct Units<'a> {
    text: &'a str,
    byte: usize,
    units: usize,
}

impl<'a> Units<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            byte: 0,
            units: 0,
        }
    }

    fn byte(&mut self, units: usize) -> Option<usize> {
        let missing = units.checked_sub(self.units)?;
        let mut seen = 0;
        for (at, c) in self.text[self.byte..].char_indices() {
            if seen >= missing {
                self.byte += at;
                self.units = units;
                return (seen == missing).then_some(self.byte);
            }
            seen += c.len_utf16();
        }
        self.byte = self.text.len();
        self.units = units;
        (seen == missing).then_some(self.byte)
    }
}

/// Lines to compare before one replacement has to do.
const LINES: usize = 20_000;
const TIME: std::time::Duration = std::time::Duration::from_millis(50);

/// Compare the lines between the first and the last difference.
fn changed_lines(old: &str, new: &str, whole: (Range<usize>, Range<usize>)) -> Vec<Edit> {
    let edit = |old, new| Edit {
        old,
        new,
        stays: true,
    };
    let (mut before, mut after) = whole.clone();
    let line = old[..before.start].rfind('\n').map_or(0, |at| at + 1);
    let rest = old[before.end..]
        .find('\n')
        .map_or(old.len() - before.end, |at| at + 1);
    (before.start, after.start) = (line, line);
    (before.end, after.end) = (before.end + rest, after.end + rest);
    let split = |text: &'_ str| text.split_inclusive('\n').map(str::len).collect::<Vec<_>>();
    let texts = (&old[before.clone()], &new[after.clone()]);
    let lengths = (split(texts.0), split(texts.1));
    if whole.0.is_empty()
        || whole.1.is_empty()
        || lengths.0.len().max(lengths.1.len()) > LINES
        || lengths.0.len().max(lengths.1.len()) < 2
    {
        return vec![edit(whole.0, whole.1)];
    }
    let starts = |lengths: &[usize], first: usize| {
        let mut at = first;
        let mut starts = vec![first];
        starts.extend(lengths.iter().map(|length| {
            at += length;
            at
        }));
        starts
    };
    let (from, to) = (
        starts(&lengths.0, before.start),
        starts(&lengths.1, after.start),
    );
    let lines = |text: &'_ str| {
        text.split_inclusive('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    similar::capture_diff_slices_deadline(
        similar::Algorithm::Myers,
        &lines(texts.0),
        &lines(texts.1),
        Some(std::time::Instant::now() + TIME),
    )
    .into_iter()
    .scan((0, 0), |at, op| {
        // The places in a result can be wrong, the lengths are not.
        let from = *at;
        *at = (from.0 + op.old_range().len(), from.1 + op.new_range().len());
        Some((op.tag(), from.0..at.0, from.1..at.1))
    })
    .filter(|(tag, ..)| *tag != similar::DiffTag::Equal)
    .map(|(_, a, b)| {
        let (a, b) = (from[a.start]..from[a.end], to[b.start]..to[b.end]);
        let (x, y) = splice(&old[a.clone()], &new[b.clone()]);
        edit(
            a.start + x.start..a.start + x.end,
            b.start + y.start..b.start + y.end,
        )
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: Range<usize>, new: Range<usize>, stays: bool) -> Edit {
        Edit { old, new, stays }
    }

    fn cursor(edits: &[Edit], at: usize) -> usize {
        let ranges = Tracked(edits.to_vec()).follow(&vec![(at..at, false)]);
        assert!(ranges[0].0.is_empty());
        ranges[0].0.start
    }

    #[test]
    fn marks_follow_the_rules_of_tracked_ranges() {
        // Added text pushes a cursor away, whoever adds it.
        for stays in [true, false] {
            let added = [edit(4..4, 4..7, stays)];
            assert_eq!([3, 4, 5].map(|at| cursor(&added, at)), [3, 7, 8]);
        }
        // "abcdef" becomes "abXYZef".
        let longer = |stays| [edit(2..4, 2..5, stays)];
        assert_eq!(
            [2, 3, 4, 5].map(|at| cursor(&longer(true), at)),
            [2, 3, 5, 6]
        );
        assert_eq!(
            [1, 2, 3, 4, 5].map(|at| cursor(&longer(false), at)),
            [1, 5, 5, 5, 6]
        );
        // "abcdef" becomes "abXf".
        let shorter = |stays| [edit(2..5, 2..3, stays)];
        assert_eq!(
            [2, 3, 4, 5].map(|at| cursor(&shorter(true), at)),
            [2, 3, 3, 3]
        );
        assert_eq!(
            [2, 3, 4, 5].map(|at| cursor(&shorter(false), at)),
            [3, 3, 3, 3]
        );
        let removed = [edit(2..5, 2..2, false)];
        assert_eq!(
            [1, 2, 3, 5, 6].map(|at| cursor(&removed, at)),
            [1, 2, 2, 2, 3]
        );
    }

    #[test]
    fn edits_in_a_row_become_edits_of_the_first_text() {
        let run =
            |old: &str, edits: &[(Range<usize>, &str)], expected: &[(Range<usize>, usize)]| {
                let mut new = old.to_owned();
                for (range, text) in edits {
                    new.replace_range(range.clone(), text);
                }
                let edits = edits
                    .iter()
                    .map(|(range, text)| (range.clone(), text.len()));
                let tracked = Tracked::sequence(edits);
                assert_eq!(tracked, Tracked::new(expected.to_vec()), "{old} to {new}");
                assert!(tracked.fits(old, &new), "{old} to {new}");
            };
        // From the first to the last, and back.
        run(
            "a(x) b(x)",
            &[(2..3, ""), (6..7, "")],
            &[(2..3, 0), (7..8, 0)],
        );
        run(
            "a(x) b(x)",
            &[(7..8, ""), (2..3, "")],
            &[(2..3, 0), (7..8, 0)],
        );
        // Letters that were typed one by one at two places.
        run(
            "ab",
            &[(2..2, "x"), (1..1, "x"), (4..4, "y"), (2..2, "y")],
            &[(1..1, 2), (2..2, 2)],
        );
        run(
            "axybxy",
            &[(5..6, ""), (2..3, ""), (3..4, ""), (1..2, "")],
            &[(1..3, 0), (4..6, 0)],
        );
        // One that covers those before it, and one that takes them back.
        run(
            "abcdef",
            &[(1..2, "XX"), (4..5, ""), (2..5, "-")],
            &[(1..5, 2)],
        );
        run("abc", &[(1..1, "x"), (1..2, "")], &[]);
        run("abc", &[], &[]);
    }

    #[test]
    fn selections_grow_with_text_at_their_edges_and_keep_their_direction() {
        let follow = |edits: &[Edit], range| {
            Tracked(edits.to_vec())
                .follow(&vec![(range, true)])
                .remove(0)
        };
        let both = [edit(2..2, 2..3, true), edit(4..4, 5..6, true)];
        assert_eq!(follow(&both, 2..4), (2..6, true));
        let both = [edit(2..2, 2..3, false), edit(4..4, 5..6, false)];
        assert_eq!(follow(&both, 2..4), (3..6, true));
        assert_eq!(follow(&[edit(1..6, 1..2, false)], 2..4), (2..2, true));
    }

    #[test]
    fn compared_lines_have_their_places_in_both_texts() {
        let lines = |all: &str| all.split(' ').map(|line| format!("{line}\n")).collect();
        for (old, new) in [
            ("a b", "b b c"),
            ("a b a a a b a a b", "b a b b a x"),
            ("a b c a", "c b c b d"),
            ("a b c d", "x b c y"),
        ] {
            let (old, new): (String, String) = (lines(old), lines(new));
            let tracked = Tracked::between(&old, &new);
            assert!(tracked.fits(&old, &new), "{old} {new} {tracked:?}");
        }
        let tracked = Tracked::between("a\nb\n", "b\nb\nc\n");
        assert_eq!(tracked.place(2, false), 0);
    }

    #[test]
    fn reported_edits_count_utf16_and_must_lead_to_the_new_text() {
        let span = |start, end, length| Span {
            start,
            end,
            length,
            stays: false,
        };
        let (old, new) = ("a😀b\nc😀d", "😀_b\nc😀!!d");
        let spans = [span(0, 1, 0), span(3, 3, 1), span(8, 8, 2)];
        let tracked = Tracked::from_spans(old, new, &spans).unwrap();
        assert_eq!(
            tracked.0,
            [
                edit(0..1, 0..0, false),
                edit(5..5, 4..5, false),
                edit(12..12, 12..14, false)
            ]
        );
        assert!(tracked.fits(old, new));
        assert!(!tracked.fits(new, old));
        assert_eq!(tracked.spans(old, new), spans);
        assert_eq!(tracked.cover(), Some((0..12, 0..14)));
        for wrong in [
            vec![],
            vec![span(0, 1, 0)],
            vec![span(2, 2, 1)],
            vec![span(3, 1, 0)],
            vec![span(0, 1, 0), span(3, 3, 1), span(99, 99, 2)],
        ] {
            assert_eq!(Tracked::from_spans(old, new, &wrong), None);
        }
    }

    #[test]
    fn every_edit_in_front_of_a_mark_moves_it() {
        let edits = Tracked::new([(0..0, 2), (4..6, 0), (6..8, 4), (10..11, 1)]);
        let new = edits.0.iter().map(|edit| edit.new.clone());
        assert_eq!(new.collect::<Vec<_>>(), [0..2, 6..6, 6..10, 12..13]);
        for at in 0..14 {
            for sticks in [true, false] {
                let mut slow = at;
                for edit in edits.0.iter().rev() {
                    slow = edit.follow(slow, sticks);
                }
                assert_eq!(edits.place(at, sticks), slow, "{at} {sticks}");
            }
        }
        assert_eq!(edits.mark(&(0..12)), 2..14);
        assert_eq!(Tracked::new([(2..2, 3)]).mark(&(0..2)), 0..2);
        assert_eq!(Tracked::new([(2..2, 3)]).mark(&(2..4)), 5..7);
        assert_eq!(Tracked::new([(2..2, 3)]).mark(&(2..2)), 5..5);
    }

    #[test]
    fn units_are_those_of_utf_16() {
        let many = "😀".repeat(500);
        for text in ["", "ab\n", "éß", "漢字", "a😀é\u{2028}", &many] {
            assert_eq!(units(text), text.encode_utf16().count(), "{text}");
        }
    }

    #[test]
    fn splices_never_cut_a_letter() {
        assert_eq!(splice("a😀z", "a😃bc😀z"), (1..1, 1..7));
        assert_eq!(splice("a😀z", "a😃z"), (1..5, 1..5));
        assert_eq!(splice("a😀z", "a🠀z"), (1..5, 1..5));
        let long = "é".repeat(PIECE * 2);
        let half = 2 * PIECE;
        for at in [0, 2, half - 2, half, half + 2, long.len()] {
            let new = [&long[..at], "x", &long[at..]].concat();
            assert_eq!(splice(&long, &new), (at..at, at..at + 1));
            assert_eq!(splice(&new, &long), (at..at + 1, at..at));
        }
        assert_eq!(
            splice(&long, &long[2..]),
            (long.len() - 2..long.len(), long.len() - 2..long.len() - 2)
        );
        let cursors = vec![(4..8, true), (9..12, false), (0..3, false)];
        let (first, second) = ("red 🐱 foo", "red 🐶🐱 foo");
        let moved = Tracked::between(first, second).follow(&cursors);
        // The added animal belongs to the selection that starts there.
        assert_eq!(moved, [(4..12, true), (13..16, false), (0..3, false)]);
        let moved = Tracked::between(second, first).follow(&moved);
        assert_eq!(moved, [(4..8, true), (9..12, false), (0..3, false)]);
    }

    #[test]
    fn changes_nobody_reported_are_found_line_by_line() {
        let old = "one\ntwo\nthree\nfour\nfive\n";
        let new = "ONE\ntwo\nthree\nextra\nfour\nfi\n";
        let tracked = Tracked::between(old, new);
        assert_eq!(tracked.0.len(), 3);
        assert!(tracked.fits(old, new));
        // In front of "three" and of "four".
        assert_eq!(cursor(&tracked.0, 8), 8);
        assert_eq!(cursor(&tracked.0, 15), 21);
        assert_eq!(Tracked::between(old, old), Tracked::default());
        for (old, new) in [("", "a"), ("a", ""), ("a\nb", "a\nc"), ("ä\nö", "ü\nö\n")] {
            assert!(Tracked::between(old, new).fits(old, new));
        }
    }
}
