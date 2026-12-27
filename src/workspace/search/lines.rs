//! The lines that a Search Editor shows, copied in the worker from exactly
//! the text that was searched.
use super::{MAX_LINES, Match, Results};
use gpui::SharedString;
use std::{collections::BTreeMap, ops::Range};

/// A line keeps this many letters from the start of a match, and a fifth of
/// them before it, as in VS Code.
const WIDTH: usize = 1_000;
const BEFORE: usize = WIDTH / 5;

/// What stands for letters that are left out.
pub const SKIP: [&str; 2] = ["⟪ ", " characters skipped ⟫"];

/// One line of a file. A line with several matches is there once.
#[derive(Debug, Default, PartialEq)]
pub struct SourceLine {
    /// The first match of its file.
    pub file: usize,
    /// The number of its cell in a notebook.
    pub cell: Option<usize>,
    pub number: usize,
    pub text: String,
    /// Where the matches are in this text. A line around them has none.
    pub marks: Vec<Range<usize>>,
}

impl SourceLine {
    pub fn matched(&self) -> bool {
        !self.marks.is_empty()
    }
}

/// Lines that are ready to be shown, by their numbers.
pub(super) type Ready = BTreeMap<usize, Row>;

#[derive(Debug, Default)]
pub(super) struct Row {
    pub text: String,
    /// Which matches of the file are where in the text.
    pub marks: Vec<(usize, Range<usize>)>,
}

/// A place in a line, in bytes and in UTF-16 units. The extension that finds
/// the way back from a shortened line counts units, too.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    byte: usize,
    unit: usize,
}

impl Place {
    fn forward(mut self, line: &str, unit: usize) -> Self {
        for c in line[self.byte..].chars() {
            if self.unit + c.len_utf16() > unit {
                break;
            }
            self.byte += c.len_utf8();
            self.unit += c.len_utf16();
        }
        self
    }

    fn back(mut self, line: &str, unit: usize) -> Self {
        for c in line[..self.byte].chars().rev() {
            if self.unit <= unit {
                break;
            }
            self.byte -= c.len_utf8();
            self.unit -= c.len_utf16();
        }
        self
    }
}

/// Leave out what is far away from the matches of a long line.
fn shorten(line: &str, found: &[Range<Place>]) -> (String, Vec<Range<usize>>) {
    // Twice as long as the remark with a number of five digits.
    const LEAST: usize = 56;
    let mut text = String::new();
    let mut last = Place::default();
    let marks = found.iter().map(|found| {
        let (start, end) = (found.start, found.end);
        let from = start.unit.saturating_sub(BEFORE);
        if from > last.unit + BEFORE + LEAST {
            let from = start.back(line, from);
            let skipped = from.unit - last.unit;
            text.push_str(&format!("{}{skipped}{}", SKIP[0], SKIP[1]));
            last = from;
        }
        let at = text.len() + start.byte - last.byte;
        let to = start.forward(line, start.unit + WIDTH);
        text.push_str(&line[last.byte..to.byte]);
        last = to;
        at..(at + end.byte - start.byte).min(text.len())
    });
    let marks = marks.collect();
    (text, marks)
}

/// What to show of a line, and where its matches are.
fn show(hits: &[Match], number: usize, line: &str) -> (String, Vec<Range<usize>>) {
    let hits = hits.iter().take_while(|hit| hit.start.line <= number);
    let mut at = Place::default();
    let found = hits.clone().map(|hit| {
        if hit.start.line == number {
            at = at.forward(line, hit.start.character);
        }
        let start = at;
        let more = hit.end.line > number;
        at = at.forward(line, if more { usize::MAX } else { hit.end.character });
        start..at
    });
    let found: Vec<_> = found.collect();
    if found.is_empty() || hits.clone().any(|hit| hit.start.line != hit.end.line) {
        let marks = found.iter().map(|found| found.start.byte..found.end.byte);
        return (line.to_owned(), marks.collect());
    }
    shorten(line, &found)
}

pub(super) fn of(text: &str) -> impl Iterator<Item = (usize, &str)> {
    // A line break at the end starts no line.
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .enumerate()
}

/// The same as `collect` for a notebook, whose cells have lines of their own.
/// The texts come with the numbers of their matches.
pub(super) fn by_cell(
    result: &mut Results,
    first: usize,
    texts: &[(usize, SharedString)],
    context: usize,
    budget: &mut usize,
    cancelled: &impl Fn() -> bool,
) {
    let mut rest = result.hits.split_off(first);
    for (count, text) in texts {
        let later = rest.split_off(rest.len().min(*count));
        let mut part = Results {
            hits: std::mem::replace(&mut rest, later),
            files: 1,
            lines: Some(vec![]),
            ..Default::default()
        };
        let cell = part.hits.first().and_then(|hit| hit.cell.as_ref());
        let Some(cell) = cell.map(|cell| cell.index) else {
            break;
        };
        collect(&mut part, 0, of(text), context, budget, cancelled);
        result.hits.append(&mut part.hits);
        if let Some(lines) = &mut result.lines {
            lines.extend(part.lines.into_iter().flatten().map(|line| SourceLine {
                file: first,
                cell: Some(cell),
                ..line
            }));
        }
        if part.truncated {
            result.truncated = true;
            break;
        }
    }
    result.files -= usize::from(result.hits.len() == first);
}

/// Add the lines of the matches from `first` on, with some lines around them.
/// What no longer fits is left out, as after too many matches.
pub(super) fn collect<'t>(
    result: &mut Results,
    first: usize,
    text: impl Iterator<Item = (usize, &'t str)>,
    context: usize,
    budget: &mut usize,
    cancelled: &impl Fn() -> bool,
) {
    if first == result.hits.len() {
        return;
    }
    let Some(lines) = &mut result.lines else {
        return;
    };
    let mut cursor = first;
    let mut is_full = false;
    for (number, line) in text {
        if number.is_multiple_of(1024) && cancelled() {
            return;
        }
        while result.hits.get(cursor).is_some_and(|m| m.end.line < number) {
            cursor += 1;
        }
        let next = result.hits.get(cursor);
        let before =
            cursor > first && result.hits[cursor - 1].end.line.saturating_add(context) >= number;
        if !before && next.is_none() {
            break;
        }
        if !before && next.is_none_or(|m| m.start.line > number.saturating_add(context)) {
            continue;
        }
        let (text, marks) = show(&result.hits[cursor..], number, line);
        let left = budget.checked_sub(text.len() + 24);
        let Some(left) = left.filter(|_| lines.len() < MAX_LINES) else {
            is_full = true;
            break;
        };
        *budget = left;
        lines.push(SourceLine {
            file: first,
            cell: None,
            number,
            text,
            marks,
        });
    }
    complete(result, first, is_full);
}

/// Add lines that somebody else has chosen and shortened, for the matches from
/// `first` on that are still there.
pub(super) fn adopt(
    result: &mut Results,
    first: usize,
    ready: &Ready,
    context: usize,
    budget: &mut usize,
) {
    let (Some(lines), Some(last)) = (&mut result.lines, result.hits.last()) else {
        return;
    };
    let count = result.hits.len() - first;
    let end = last.end.line.saturating_add(context);
    let mut is_full = false;
    for (number, row) in ready.range(..=end) {
        let left = budget.checked_sub(row.text.len() + 24);
        let Some(left) = left.filter(|_| lines.len() < MAX_LINES) else {
            is_full = true;
            break;
        };
        *budget = left;
        let marks = row.marks.iter().filter(|(ix, _)| *ix < count);
        lines.push(SourceLine {
            file: first,
            cell: None,
            number: *number,
            text: row.text.clone(),
            marks: marks.map(|(_, mark)| mark.clone()).collect(),
        });
    }
    complete(result, first, is_full);
}

/// A match with some of its lines is not a result.
fn complete(result: &mut Results, first: usize, is_full: bool) {
    let Some(lines) = &mut result.lines else {
        return;
    };
    let last = lines.last().filter(|line| line.file == first);
    let last = last.map(|line| line.number);
    let has_lines = |hit: &Match| last.is_some_and(|last| hit.end.line <= last);
    let kept = first + result.hits[first..].partition_point(has_lines);
    if !is_full && kept == result.hits.len() {
        return;
    }
    let last = (kept > first).then(|| result.hits[kept - 1].end.line);
    let is_kept =
        |line: &SourceLine| line.file != first || last.is_some_and(|last| line.number <= last);
    while lines.pop_if(|line| !is_kept(line)).is_some() {}
    result.hits.truncate(kept);
    result.files -= usize::from(kept == first);
    result.truncated = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Pos;

    /// The text of a line around its matches, and what is marked there.
    fn shown(line: &str) -> (String, Vec<String>) {
        let at = |byte: usize| Place {
            byte,
            unit: line[..byte].encode_utf16().count(),
        };
        let found = line.match_indices("hit");
        let found: Vec<_> = found.map(|(from, _)| at(from)..at(from + 3)).collect();
        let (text, marks) = shorten(line, &found);
        let marks = marks.iter().map(|mark| text[mark.clone()].to_owned());
        let marks = marks.collect();
        (text, marks)
    }

    #[test]
    fn long_lines_keep_what_is_around_their_matches() {
        let line = format!("{}hit{}hit", "a".repeat(500), "b".repeat(3_000));
        let (text, marks) = shown(&line);
        let first = format!("⟪ 300 characters skipped ⟫{}hit", "a".repeat(200));
        assert!(text.starts_with(&first), "{text}");
        assert!(text.ends_with(&format!(
            "⟪ 1803 characters skipped ⟫{}hit",
            "b".repeat(200)
        )));
        assert_eq!(marks, ["hit", "hit"]);

        // Shorter distances are not worth a remark.
        let line = format!("{}hit{}", "é".repeat(456), "c".repeat(2_000));
        let (text, marks) = shown(&line);
        assert!(text.starts_with("éé") && marks == ["hit"]);
        assert_eq!(text.encode_utf16().count(), 1_456);
    }

    #[test]
    fn a_letter_is_never_cut_in_two() {
        let line = format!("{}hit{}", "😀".repeat(600), "😀".repeat(600));
        let (text, marks) = shown(&line);
        assert!(text.starts_with("⟪ 1000 characters skipped ⟫😀"));
        assert_eq!(marks, ["hit"]);
    }

    #[test]
    fn a_result_has_all_of_its_lines() {
        let at = |line, character| Pos { line, character };
        let hit = |start, end| Match {
            path: Default::default(),
            cell: None,
            start,
            end,
            text: String::new(),
            highlight: 0..0,
            replacement: None,
            replacement_lines: 0,
            there: None,
            bytes: 0..0,
            digest: [0; 32],
            version: None,
            disk: None,
        };
        let mut found = Results {
            hits: vec![
                hit(at(0, 1), at(0, 3)),
                hit(at(1, 2), at(2, 1)),
                hit(at(4, 0), at(4, 1)),
            ],
            files: 1,
            lines: Some(vec![]),
            ..Default::default()
        };
        // The source ends early, as it does for very large files.
        let lines = [(0, "éab"), (1, "one"), (2, "two"), (3, "three")];
        collect(&mut found, 0, lines.into_iter(), 1, &mut 1_000, &|| false);
        assert!(found.truncated && found.hits.len() == 2 && found.files == 1);
        let lines = found.lines.iter().flatten();
        let marks: Vec<_> = lines.map(|line| line.marks.clone()).collect();
        let (first, second, third) = (2..4, 2..3, 0..1);
        assert_eq!(marks, [vec![first], vec![second], vec![third]]);
    }
}
