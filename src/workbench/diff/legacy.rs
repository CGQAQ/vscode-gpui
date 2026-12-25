//! VS Code's older line comparison (`editor/common/diff/legacyLinesDiffComputer`):
//! the fewest changed lines, and in short changes the fewest characters.
use super::advanced::{Clock, Found, Hunk, Mark, Spot};
use lcs::{Change, Side};
use std::{collections::HashMap, mem, ops::Range};

mod lcs;

/// Longer changes are not compared by characters.
const LINES: usize = 20;
/// Fewer equal characters than this do not separate two changes.
const LETTERS: usize = 3;
/// Comparing characters ends after this many milliseconds.
const TIME: u64 = 5000;

type Pair = (Range<usize>, Range<usize>);

fn trimmed(line: &str) -> &str {
    line.trim_matches([' ', '\t'])
}

/// Where the text of a line starts and ends. An empty line has it in front.
fn inner(line: &str) -> Range<usize> {
    let text = trimmed(line);
    let start = line.len() - line.trim_start_matches([' ', '\t']).len();
    if text.is_empty() {
        0..0
    } else {
        start..start + text.len()
    }
}

/// The characters of some lines, with their places.
struct Letters {
    ids: Vec<u32>,
    spots: Vec<Spot>,
}

impl Letters {
    fn new(lines: &[&str], range: &Range<usize>, trim: bool) -> Self {
        let (mut ids, mut spots) = (Vec::new(), Vec::new());
        for line in range.clone() {
            let text = lines[line];
            let part = if trim { inner(text) } else { 0..text.len() };
            let ends = (!trim && line + 1 < range.end).then_some('\n');
            // Only spaces and tabs are in front.
            for (n, ch) in text[part.clone()].chars().chain(ends).enumerate() {
                let column = part.start + n;
                ids.push(ch as u32);
                spots.push(Spot { line, column });
            }
        }
        Self { ids, spots }
    }

    fn after(&self, i: usize) -> Spot {
        let Spot { line, column } = self.spots[i];
        if self.ids[i] == '\n' as u32 {
            let (line, column) = (line + 1, 0);
            Spot { line, column }
        } else {
            let column = column + 1;
            Spot { line, column }
        }
    }

    fn spots(&self, range: &Range<usize>) -> Range<Spot> {
        let start = self.spots.get(range.start).copied();
        let start = start.unwrap_or_else(|| self.after(range.start - 1));
        let end = range
            .end
            .checked_sub(1)
            .map_or(start, |end| self.after(end));
        start.min(end)..start.max(end)
    }

    fn side(&self) -> Side<'_> {
        Side {
            ids: &self.ids,
            lines: None,
        }
    }
}

/// All of these lines, with the line end that belongs to them.
fn whole(lines: &[&str], range: &Range<usize>, last: bool) -> Range<Spot> {
    let end = |line: usize| Spot {
        line,
        column: lines[line].chars().count(),
    };
    let start = |line| {
        if line == lines.len() {
            end(line - 1)
        } else {
            Spot { line, column: 0 }
        }
    };
    match range.start.checked_sub(1) {
        Some(before) if last => end(before)..end(range.end - 1),
        _ => start(range.start)..start(range.end),
    }
}

/// Changed lines, and what changed in them unless it is everything.
struct Part {
    old: Range<usize>,
    new: Range<usize>,
    marks: Option<Vec<Mark>>,
}

struct Search<'a> {
    old: &'a [&'a str],
    new: &'a [&'a str],
    trim: bool,
    clock: Clock,
    parts: Vec<Part>,
}

impl Search<'_> {
    fn letters(&self, old: &Range<usize>, new: &Range<usize>) -> Option<Vec<Mark>> {
        let short = |range: &Range<usize>| (1..LINES).contains(&range.len());
        if !short(old) || !short(new) || !self.clock.valid() {
            return None;
        }
        let a = Letters::new(self.old, old, self.trim);
        let b = Letters::new(self.new, new, self.trim);
        if a.ids.is_empty() || b.ids.is_empty() {
            return None;
        }
        let mut parts: Vec<Pair> = Vec::new();
        let (changes, _) = lcs::compare(a.side(), b.side(), self.clock);
        for (old, new) in changes.into_iter().map(Change::ranges) {
            match parts.last_mut() {
                Some(last) if (old.start - last.0.end).min(new.start - last.1.end) < LETTERS => {
                    *last = (last.0.start..old.end, last.1.start..new.end);
                }
                _ => parts.push((old, new)),
            }
        }
        let mark = |(old, new): &Pair| Mark {
            old: a.spots(old),
            new: b.spots(new),
        };
        Some(parts.iter().map(mark).collect())
    }

    /// Two lines whose words are the same.
    fn spaces(&mut self, old: usize, new: usize) {
        let (a, b) = (self.old[old], self.new[new]);
        if a == b {
            return;
        }
        let (from, to) = (inner(a), inner(b));
        let ends = a[..from.start]
            .bytes()
            .rev()
            .zip(b[..to.start].bytes().rev());
        let same = ends.take_while(|(a, b)| a == b).count();
        self.space([old, new], [0..from.start - same, 0..to.start - same]);
        let ends = a[from.end..].bytes().zip(b[to.end..].bytes());
        let same = ends.take_while(|(a, b)| a == b).count();
        let place = |line: &str, from| {
            let start = line[..from].chars().count();
            start + same..start + line.len() - from
        };
        self.space([old, new], [place(a, from.end), place(b, to.end)]);
    }

    fn space(&mut self, [old, new]: [usize; 2], columns: [Range<usize>; 2]) {
        if columns.iter().all(Range::is_empty) {
            return;
        }
        let [a, b] = columns;
        let spot = |line, column| Spot { line, column };
        let mark = Mark {
            old: spot(old, a.start)..spot(old, a.end),
            new: spot(new, b.start)..spot(new, b.end),
        };
        if let Some(last) = self.parts.last_mut()
            && !last.old.is_empty()
            && !last.new.is_empty()
            && let rows = (old + 1 - last.old.end, new + 1 - last.new.end)
            && matches!(rows, (0, 0) | (1, 1))
        {
            (last.old.end, last.new.end) = (old + 1, new + 1);
            last.marks
                .iter_mut()
                .for_each(|marks| marks.push(mark.clone()));
            return;
        }
        self.parts.push(Part {
            old: old..old + 1,
            new: new..new + 1,
            marks: Some(vec![mark]),
        });
    }

    fn hunk(&self, part: Part) -> Hunk {
        let Part { old, new, marks } = part;
        let marks = marks.unwrap_or_else(|| {
            // Nothing follows whose start could be the end of this.
            let last = old.end == self.old.len() && old.start.min(new.start) > 0;
            vec![Mark {
                old: whole(self.old, &old, last),
                new: whole(self.new, &new, last),
            }]
        });
        Hunk { old, new, marks }
    }

    /// Whether there was time for everything.
    fn run(&mut self, limit: u64) -> bool {
        let (old, new) = (self.old, self.new);
        let end = (old.len(), new.len());
        if old == [""] || new == [""] {
            if old != new {
                let (old, new) = (0..end.0, 0..end.1);
                let marks = None;
                self.parts.push(Part { old, new, marks });
            }
            return true;
        }
        let a = old.iter().map(|line| trimmed(line)).collect::<Vec<_>>();
        let b = new.iter().map(|line| trimmed(line)).collect::<Vec<_>>();
        let mut known = HashMap::new();
        for word in a.iter().chain(&b) {
            let next = known.len() as u32;
            known.entry(*word).or_insert(next);
        }
        let ids = |words: &[&str]| words.iter().map(|word| known[word]).collect::<Vec<_>>();
        let (left, right) = (ids(&a), ids(&b));
        let side = |ids, words, lines| Side {
            ids,
            lines: Some((words, lines)),
        };
        let (changes, complete) = lcs::compare(
            side(&left, &a, old),
            side(&right, &b, new),
            Clock::new(limit),
        );
        let mut at = (0, 0);
        let changes = changes.into_iter().map(Change::ranges).map(Some);
        for change in changes.chain([None]) {
            let start = change.as_ref().map_or(end, |(a, b)| (a.start, b.start));
            if !self.trim {
                let same = (at.0..start.0).zip(at.1..start.1);
                same.for_each(|(i, j)| self.spaces(i, j));
            }
            if let Some((old, new)) = change {
                at = (old.end, new.end);
                let marks = self.letters(&old, &new);
                self.parts.push(Part { old, new, marks });
            }
        }
        complete
    }
}

/// Both texts have at least one line, as an empty text is one empty line.
pub(super) fn compare(old: &[&str], new: &[&str], trim: bool, limit: u64) -> Found {
    let mut search = Search {
        old,
        new,
        trim,
        clock: Clock::new(limit.min(TIME)),
        parts: Vec::new(),
    };
    let timed_out = !search.run(limit);
    let mut parts: Vec<Part> = Vec::new();
    for part in mem::take(&mut search.parts) {
        match parts.last_mut() {
            Some(last) if last.old.end == part.old.start || last.new.end == part.new.start => {
                (last.old.end, last.new.end) = (part.old.end, part.new.end);
                let marks = last.marks.take().zip(part.marks);
                last.marks = marks.map(|(first, second)| [first, second].concat());
            }
            _ => parts.push(part),
        }
    }
    Found {
        hunks: parts.into_iter().map(|part| search.hunk(part)).collect(),
        timed_out,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trimmed(before: &str, after: &str, trim: bool) -> Vec<Hunk> {
        let lines = |text| str::split(text, '\n').collect::<Vec<_>>();
        compare(&lines(before), &lines(after), trim, 0).hunks
    }

    fn found(before: &str, after: &str) -> Vec<Hunk> {
        trimmed(before, after, false)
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
        let advanced = super::super::advanced::compare(&before, &after, false, 0, false);
        assert_eq!(advanced.hunks.len(), 1);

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

    #[test]
    fn whitespace_around_equal_words_is_a_change_unless_it_is_ignored() {
        let hunks = found("a\n  b\nc", "a\n\tb  \nc");
        assert_eq!((&hunks[0].old, hunks.len()), (&(1..2), 1));
        let marks = &hunks[0].marks;
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].old, spot(1, 0)..spot(1, 2));
        assert_eq!(marks[1].new, spot(1, 2)..spot(1, 4));
        assert!(trimmed("a\n  b\nc", "a\n\tb  \nc", true).is_empty());
    }

    #[test]
    fn an_empty_text_is_one_change() {
        for (before, after) in [("", "a\nb"), ("a\nb", "")] {
            let hunks = found(before, after);
            assert_eq!(hunks.len(), 1);
            assert_eq!(hunks[0].old, 0..before.split('\n').count());
            assert_eq!(hunks[0].new, 0..after.split('\n').count());
            let mark = &hunks[0].marks[0];
            assert_eq!(mark.old.end.max(mark.new.end), spot(1, 1));
        }
        assert!(found("", "").is_empty());
    }
}
