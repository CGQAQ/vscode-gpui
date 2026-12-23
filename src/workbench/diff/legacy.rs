//! VS Code's older line comparison (`editor/common/diff/legacyLinesDiffComputer`):
//! the fewest changed lines, and in short changes the fewest characters.
use super::advanced::{Hunk, Mark, Spot};
use similar::{Algorithm, DiffOp, DiffTag, capture_diff_slices};
use std::ops::Range;

/// Longer changes are not compared by characters.
const LINES: usize = 20;
/// Fewer equal characters than this do not separate two changes.
const LETTERS: usize = 3;

type Pair = (Range<usize>, Range<usize>);

fn changes<T: Eq + std::hash::Hash + Ord>(old: &[T], new: &[T]) -> Vec<Pair> {
    let ops = capture_diff_slices(Algorithm::Myers, old, new);
    let changed = ops.iter().filter(|op| op.tag() != DiffTag::Equal);
    changed
        .map(DiffOp::as_tag_tuple)
        .fold(Vec::new(), |mut list: Vec<Pair>, (_, old, new)| {
            match list.last_mut() {
                Some(last) if last.0.end == old.start || last.1.end == new.start => {
                    *last = (last.0.start..old.end, last.1.start..new.end);
                }
                _ => list.push((old, new)),
            }
            list
        })
}

/// The characters of some lines, with their places.
struct Letters {
    chars: Vec<char>,
    spots: Vec<Spot>,
}

impl Letters {
    fn new(lines: &[&str], range: &Range<usize>) -> Self {
        let mut chars = Vec::new();
        let mut spots = Vec::new();
        for line in range.clone() {
            let ends = (line + 1 < range.end).then_some('\n');
            let mut column = 0;
            for ch in lines[line].chars().chain(ends) {
                chars.push(ch);
                spots.push(Spot { line, column });
                column += 1;
            }
            if line + 1 == range.end {
                spots.push(Spot { line, column });
            }
        }
        Self { chars, spots }
    }

    fn spots(&self, range: &Range<usize>) -> Range<Spot> {
        self.spots[range.start]..self.spots[range.end]
    }
}

/// All of these lines, with the line end that belongs to them.
fn whole(lines: &[&str], range: &Range<usize>, last: bool) -> Range<Spot> {
    let end = |line: usize| Spot {
        line,
        column: lines[line].chars().count(),
    };
    let start = |line| Spot { line, column: 0 };
    match range.start.checked_sub(1) {
        Some(before) if last => end(before)..end(range.end - 1),
        _ => start(range.start)..start(range.end),
    }
}

pub(super) fn compare(before: &[&str], after: &[&str]) -> Vec<Hunk> {
    let hunk = |(old, new): Pair| {
        let short = |range: &Range<usize>| (1..LINES).contains(&range.len());
        let marks = if short(&old) && short(&new) {
            let (a, b) = (Letters::new(before, &old), Letters::new(after, &new));
            let mut parts: Vec<Pair> = Vec::new();
            for (old, new) in changes(&a.chars, &b.chars) {
                match parts.last_mut() {
                    Some(last)
                        if (old.start - last.0.end).min(new.start - last.1.end) < LETTERS =>
                    {
                        *last = (last.0.start..old.end, last.1.start..new.end);
                    }
                    _ => parts.push((old, new)),
                }
            }
            let mark = |(old, new): &Pair| Mark {
                old: a.spots(old),
                new: b.spots(new),
            };
            parts.iter().map(mark).collect()
        } else {
            // Nothing follows whose start could be the end of this.
            let last = old.end == before.len() && old.start.min(new.start) > 0;
            vec![Mark {
                old: whole(before, &old, last),
                new: whole(after, &new, last),
            }]
        };
        Hunk { old, new, marks }
    };
    changes(before, after).into_iter().map(hunk).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(before: &str, after: &str) -> Vec<Hunk> {
        let lines = |text| str::split(text, '\n').collect::<Vec<_>>();
        compare(&lines(before), &lines(after))
    }

    fn spot(line: usize, column: usize) -> Spot {
        Spot { line, column }
    }

    #[test]
    fn a_short_equal_line_separates_changes_and_a_few_letters_do_not() {
        let before = "a\nb\nc\nd\ne\nf\n}\ng\nh\ni\nj\nk\nl\n";
        let after = "1\n2\n3\n4\n5\n6\n}\n7\n8\n9\n10\n11\n12\n";
        let hunks = found(before, after);
        assert_eq!(hunks.len(), 2);
        assert_eq!((&hunks[1].old, &hunks[1].new), (&(7..13), &(7..13)));
        // The advanced comparison takes it all as one change.
        let lines = |text: &'static str| text.split('\n').collect::<Vec<_>>();
        let (before, after) = (lines(before), lines(after));
        assert_eq!(super::super::hunks(&before, &after, true).len(), 1);

        let marks = &found("one two three", "one 2wo thr33")[0].marks;
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].old, spot(0, 4)..spot(0, 5));
        assert_eq!(marks[1].new, spot(0, 11)..spot(0, 13));
        let marks = &found("a.b.c", "x.y.z")[0].marks;
        assert_eq!(marks[..], found("abcde", "vwxyz")[0].marks[..]);
    }

    #[test]
    fn added_and_removed_lines_are_marked_with_one_line_end() {
        let marks = |a, b| found(a, b)[0].marks[0].clone();
        let inside = marks("a\nc\n", "a\nbé\nc\n");
        assert_eq!(inside.old, spot(1, 0)..spot(1, 0));
        assert_eq!(inside.new, spot(1, 0)..spot(2, 0));
        let last = marks("a", "a\nbé");
        assert_eq!(last.old, spot(0, 1)..spot(0, 1));
        assert_eq!(last.new, spot(0, 1)..spot(1, 2));
        let first = marks("a\nb", "b");
        assert_eq!(first.old, spot(0, 0)..spot(1, 0));
        assert_eq!(first.new, spot(0, 0)..spot(0, 0));
        assert!(found("a\nb", "a\nb").is_empty());
    }
}
