//! Small text edits around each cursor, as pure functions of the text and the
//! selections. Byte offsets throughout; the first selection is the active one.
use super::Ranges;
use std::{ops::Range, sync::LazyLock};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Debug, Default, PartialEq)]
pub(in crate::workbench) struct Change {
    /// Sorted, disjoint replacements in the original text.
    pub edits: Vec<(Range<usize>, String)>,
    pub ranges: Ranges,
}

impl Change {
    pub(in crate::workbench) fn apply(self, text: &str) -> (String, Ranges) {
        let mut next = text.to_owned();
        for (range, text) in self.edits.iter().rev() {
            next.replace_range(range.clone(), text);
        }
        (next, self.ranges)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edit {
    MoveLeft,
    MoveRight,
    Transpose,
    FinalNewline,
    PreviousValue,
    NextValue,
    // The model edit of a cut. The clipboard belongs to the caller.
    Cut,
}

impl Edit {
    pub(super) fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "editor.action.moveCarretLeftAction" => Self::MoveLeft,
            "editor.action.moveCarretRightAction" => Self::MoveRight,
            "editor.action.transposeLetters" => Self::Transpose,
            "editor.action.insertFinalNewLine" => Self::FinalNewline,
            "editor.action.inPlaceReplace.up" => Self::PreviousValue,
            "editor.action.inPlaceReplace.down" => Self::NextValue,
            "cut" => Self::Cut,
            _ => return None,
        })
    }

    pub(super) fn apply(self, text: &str, ranges: &Ranges) -> Change {
        match self {
            Self::MoveLeft | Self::MoveRight => shift(text, ranges, self == Self::MoveRight),
            Self::Transpose => transpose(text, ranges),
            Self::FinalNewline => {
                let last = &text[text.rfind('\n').map_or(0, |i| i + 1)..];
                let mut edits = Vec::new();
                if !last.trim().is_empty() {
                    edits.push((text.len()..text.len(), "\n".to_owned()));
                }
                Change {
                    edits,
                    ranges: ranges.clone(),
                }
            }
            Self::PreviousValue | Self::NextValue => {
                step_value(text, ranges, self == Self::NextValue)
            }
            Self::Cut => {
                let cut = |(range, _): &(Range<usize>, bool)| {
                    if !range.is_empty() {
                        return range.clone();
                    }
                    let line = line(text, range.start);
                    if line.end < text.len() {
                        line.start..line.end + 1
                    } else {
                        line.start.saturating_sub(1)..line.end
                    }
                };
                delete(ranges.iter().map(cut).collect())
            }
        }
    }
}

/// The line around an offset, without its line break.
pub(super) fn line(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    start..end
}

fn previous(text: &str, at: usize) -> usize {
    GraphemeCursor::new(at, text.len(), true)
        .prev_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(0)
}

fn next(text: &str, at: usize) -> usize {
    GraphemeCursor::new(at, text.len(), true)
        .next_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(text.len())
}

/// Delete one span per cursor. Overlapping spans become one.
pub(super) fn delete(spans: Vec<Range<usize>>) -> Change {
    let mut sorted = spans.clone();
    sorted.sort_by_key(|r| (r.start, r.end));
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for span in sorted.into_iter().filter(|r| !r.is_empty()) {
        match edits.last_mut() {
            Some((last, _)) if last.end >= span.start => last.end = last.end.max(span.end),
            _ => edits.push((span, String::new())),
        }
    }
    let ranges = spans
        .iter()
        .map(|span| {
            let removed = edits
                .iter()
                .map(|(r, _)| r.end.min(span.start).saturating_sub(r.start))
                .sum::<usize>();
            let at = span.start - removed;
            (at..at, false)
        })
        .collect();
    Change { edits, ranges }
}

/// Replace each cursor's span with its own text. The caret goes after the
/// new text, or stays in front of it.
pub(super) fn insert(spans: Vec<(Range<usize>, String)>, after: bool) -> Change {
    let mut order = (0..spans.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| (spans[i].0.start, spans[i].0.end));
    let mut ranges = vec![(0..0, false); spans.len()];
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let (mut shift, mut caret) = (0isize, 0);
    for i in order {
        let (span, text) = &spans[i];
        // GPUI merges overlapping selections, so only identical carets meet.
        let taken = edits
            .last()
            .is_some_and(|(r, _)| r == span || r.end > span.start);
        if !taken {
            let start = span.start.strict_add_signed(shift);
            caret = if after { start + text.len() } else { start };
            shift += text.len() as isize - span.len() as isize;
            edits.push((span.clone(), text.clone()));
        }
        ranges[i] = (caret..caret, false);
    }
    Change { edits, ranges }
}

/// Let new text replace what follows it on the line, one character for each
/// new one. A selection counts as the first of them.
pub(in crate::workbench) fn overtype(text: &str, spans: &mut [(Range<usize>, String)]) {
    let mut starts = spans.iter().map(|(r, _)| r.start).collect::<Vec<_>>();
    starts.sort_unstable();
    for (range, typed) in spans {
        let count = typed.graphemes(true).count();
        let count = count.saturating_sub(usize::from(range.start < range.end));
        let rest = &text[range.end..line(text, range.end).end];
        let rest = rest.strip_suffix('\r').unwrap_or(rest);
        let end = rest
            .grapheme_indices(true)
            .nth(count)
            .map_or(rest.len(), |(at, _)| at);
        // The next cursor on the line keeps its own place.
        let next = starts.iter().find(|&&at| at > range.start);
        let limit = next.map_or(text.len(), |&at| at.max(range.end));
        range.end = (range.end + end).min(limit);
    }
}

/// Insert text at every cursor. Text copied from as many places goes back one
/// piece per cursor, and a copied whole line goes above the caret's line.
pub(super) fn paste(
    text: &str,
    ranges: &Ranges,
    paste: &str,
    each: &[String],
    whole_line: bool,
    over: bool,
) -> Change {
    let whole_line = whole_line && paste.find('\n') == Some(paste.len().wrapping_sub(1));
    let mut order = (0..ranges.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| ranges[i].0.start);
    let lines = paste
        .strip_suffix('\n')
        .unwrap_or(paste)
        .split('\n')
        .collect::<Vec<_>>();
    let count = ranges.len();
    let mut spans = vec![(0..0, String::new()); count];
    let mut inside = vec![0; count];
    for (place, i) in order.into_iter().enumerate() {
        let range = &ranges[i].0;
        spans[i] = if whole_line {
            let start = line(text, range.start).start;
            if range.is_empty() {
                inside[i] = range.start - start;
                (start..start, paste.to_owned())
            } else {
                (range.clone(), paste.to_owned())
            }
        } else if count > 1 && each.len() == count {
            (range.clone(), each[place].clone())
        } else if count > 1 && lines.len() == count {
            (range.clone(), lines[place].to_owned())
        } else {
            (range.clone(), paste.to_owned())
        };
    }
    if over && !whole_line {
        overtype(text, &mut spans);
    }
    let mut change = insert(spans, true);
    for ((range, _), inside) in change.ranges.iter_mut().zip(inside) {
        *range = range.start + inside..range.end + inside;
    }
    change
}

/// Move the selected text past its neighbouring character on the same line.
fn shift(text: &str, ranges: &Ranges, right: bool) -> Change {
    let mut order = (0..ranges.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| ranges[i].0.start);
    let mut change = Change {
        ranges: ranges.clone(),
        ..Default::default()
    };
    let mut free = 0;
    let mut lost = Vec::new();
    for i in order {
        let (range, reversed) = &ranges[i];
        let line = line(text, range.start);
        // An adjacent selection was already pushed aside by the last one.
        if range.start < free {
            lost.push(i);
            continue;
        }
        if range.is_empty() || range.end > line.end {
            continue;
        }
        let (span, moved) = if right {
            let end = next(text, range.end);
            if range.end == line.end {
                continue;
            }
            let moved = format!("{}{}", &text[range.end..end], &text[range.clone()]);
            (range.start..end, moved)
        } else {
            if range.start == line.start {
                continue;
            }
            let start = previous(text, range.start);
            let moved = format!("{}{}", &text[range.clone()], &text[start..range.start]);
            (start..range.end, moved)
        };
        if span.start < free {
            lost.push(i);
            continue;
        }
        free = span.end;
        let start = if right {
            span.end - range.len()
        } else {
            span.start
        };
        change.ranges[i] = (start..start + range.len(), *reversed);
        change.edits.push((span, moved));
    }
    let mut i = 0;
    change.ranges.retain(|_| {
        i += 1;
        !lost.contains(&(i - 1))
    });
    change
}

fn transpose(text: &str, ranges: &Ranges) -> Change {
    let mut change = Change {
        ranges: ranges.clone(),
        ..Default::default()
    };
    let mut spans = Vec::new();
    for (i, (range, _)) in ranges.iter().enumerate() {
        let at = range.start;
        let line = line(text, at);
        let first = text[line.clone()].chars().next().map_or(0, char::len_utf8);
        if !range.is_empty() || line.start == 0 && (at == 0 || at == line.end && at == first) {
            continue;
        }
        let end = if at == line.end { at } else { next(text, at) };
        let middle = previous(text, end);
        let start = previous(text, middle);
        if start < middle && middle < end {
            spans.push((start, middle, end, i));
        }
    }
    spans.sort_unstable();
    let mut free = 0;
    for (start, middle, end, i) in spans {
        if start < free {
            continue;
        }
        free = end;
        let swapped = format!("{}{}", &text[middle..end], &text[start..middle]);
        change.edits.push((start..end, swapped));
        change.ranges[i] = (end..end, false);
    }
    change
}

const VALUES: [&[&str]; 4] = [
    &["true", "false"],
    &["True", "False"],
    &[
        "Private",
        "Public",
        "Friend",
        "ReadOnly",
        "Partial",
        "Protected",
        "WriteOnly",
    ],
    &["public", "protected", "private"],
];

fn number(value: &str, up: bool) -> Option<String> {
    static NUMBER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$").unwrap()
    });
    if !NUMBER.is_match(value) {
        return None;
    }
    // Code OSS never steps down from zero, so that a sign is not added.
    if let Ok(whole) = value.parse::<i128>() {
        return match whole {
            0 if !up => None,
            n => n
                .checked_add(if up { 1 } else { -1 })
                .map(|n| n.to_string()),
        };
    }
    let current = value.parse::<f64>().ok()?;
    if current == 0. && !up {
        return None;
    }
    let decimals = value.len() - value.rfind('.').map_or(0, |i| i + 1);
    let precision = 10f64.powi(decimals.min(300) as i32);
    let next = (current * precision).floor() + if up { precision } else { -precision };
    let next = next / precision;
    (next.is_finite() && next.abs() < 1e21).then(|| next.to_string())
}

fn value(text: &str, up: bool) -> Option<String> {
    number(text, up).or_else(|| {
        VALUES.iter().find_map(|set| {
            let at = set.iter().position(|v| *v == text)?;
            let step = if up { 1 } else { set.len() - 1 };
            Some(set[(at + step) % set.len()].to_owned())
        })
    })
}

/// The default word pattern in Code OSS, which keeps a decimal number whole.
fn word(text: &str, at: usize) -> Option<Range<usize>> {
    static WORD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"-?[0-9]*\.[0-9]\w*|[^`~!@#$%^&*()\-=+\[{\]}\\|;:'",.<>/?\s]+"#)
            .unwrap()
    });
    let line = line(text, at);
    WORD.find_iter(&text[line.clone()])
        .map(|m| line.start + m.start()..line.start + m.end())
        .find(|r| r.start <= at && at <= r.end)
}

/// Step the number or known word at the active cursor.
fn step_value(text: &str, ranges: &Ranges, up: bool) -> Change {
    let mut change = Change {
        ranges: ranges.clone(),
        ..Default::default()
    };
    let Some((selected, _)) = ranges.first() else {
        return change;
    };
    let line = line(text, selected.start);
    if selected.end > line.end {
        return change;
    }
    let near = if selected.is_empty() {
        selected.start..next(text, selected.start).min(line.end)
    } else {
        selected.clone()
    };
    let Some(around) = word(text, selected.start) else {
        return change;
    };
    let Some((span, new)) = [near, around]
        .into_iter()
        .find_map(|r| value(&text[r.clone()], up).map(|new| (r, new)))
    else {
        return change;
    };
    let end = span.start + new.len();
    // A longer value stays selected, so repeating the command replaces it.
    change.ranges[0] = if !selected.is_empty() || new.chars().count() > 1 {
        (span.start..end, false)
    } else {
        let at = selected.end.min(end);
        (at..at, false)
    };
    let shift = new.len() as isize - span.len() as isize;
    for (range, _) in &mut change.ranges[1..] {
        if range.start >= span.end {
            *range = range.start.strict_add_signed(shift)..range.end.strict_add_signed(shift);
        } else if range.end > span.start {
            *range = span.start..span.start;
        }
    }
    change.edits.push((span, new));
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overtyping_covers_one_character_for_each_new_one() {
        let over = |text: &str, ranges: &[(usize, usize)], typed: &str| {
            let mut spans = ranges
                .iter()
                .map(|&(start, end)| (start..end, typed.to_owned()))
                .collect::<Vec<_>>();
            overtype(text, &mut spans);
            spans
                .into_iter()
                .map(|(range, _)| (range.start, range.end))
                .collect::<Vec<_>>()
        };
        let text = "one\ntwo\r\n👨‍👩‍👧x";
        assert_eq!(over(text, &[(0, 0)], "a"), [(0, 1)]);
        assert_eq!(over(text, &[(1, 1)], "日本"), [(1, 3)]);
        // The end of the line stays, with either ending.
        assert_eq!(over(text, &[(2, 2)], "abc"), [(2, 3)]);
        assert_eq!(over(text, &[(3, 3)], "a"), [(3, 3)]);
        assert_eq!(over(text, &[(6, 6)], "a\nb"), [(6, 7)]);
        // A selection counts as one character.
        assert_eq!(over(text, &[(0, 2)], "a"), [(0, 2)]);
        assert_eq!(over(text, &[(0, 2)], "ab"), [(0, 3)]);
        assert_eq!(over(text, &[(1, 5)], "abc"), [(1, 7)]);
        // An emoji is one character, and cursors do not cover each other.
        assert_eq!(over(text, &[(9, 9)], "a"), [(9, text.len() - 1)]);
        assert_eq!(over(text, &[(1, 1), (0, 0)], "ab"), [(1, 3), (0, 1)]);
        assert_eq!(over(text, &[(0, 0)], ""), [(0, 0)]);
    }

    // `|` is a caret; `[` and `]` surround a selection. The first is active.
    fn parse(marked: &str) -> (String, Ranges) {
        let (mut text, mut ranges, mut open) = (String::new(), Ranges::new(), None);
        for c in marked.chars() {
            match c {
                '|' => ranges.push((text.len()..text.len(), false)),
                '[' => open = Some(text.len()),
                ']' => ranges.push((open.take().unwrap()..text.len(), false)),
                _ => text.push(c),
            }
        }
        (text, ranges)
    }

    fn show(text: &str, ranges: &Ranges) -> String {
        let mut marks = ranges
            .iter()
            .flat_map(|(r, _)| {
                if r.is_empty() {
                    vec![(r.start, '|')]
                } else {
                    vec![(r.start, '['), (r.end, ']')]
                }
            })
            .collect::<Vec<_>>();
        marks.sort_by_key(|(at, _)| *at);
        marks.dedup();
        let mut out = text.to_owned();
        for (at, c) in marks.into_iter().rev() {
            out.insert(at, c);
        }
        out
    }

    fn write(text: &str, change: &Change) -> String {
        let mut out = text.to_owned();
        for (range, new) in change.edits.iter().rev() {
            out.replace_range(range.clone(), new);
        }
        out
    }

    #[track_caller]
    fn check(id: &str, before: &str, after: &str) {
        let (text, ranges) = parse(before);
        let change = Edit::parse(id).unwrap().apply(&text, &ranges);
        assert_eq!(show(&write(&text, &change), &change.ranges), after, "{id}");
    }

    #[test]
    fn selected_text_moves_within_its_line() {
        let (left, right) = (
            "editor.action.moveCarretLeftAction",
            "editor.action.moveCarretRightAction",
        );
        check(left, "01[234]56", "0[234]156");
        check(right, "01[234]56", "015[234]6");
        check(left, "[01]2", "[01]2");
        check(right, "0[12]", "0[12]");
        check(right, "0[1]\n2", "0[1]\n2");
        check(right, "a|b", "a|b");
        check(left, "😀[ab]c", "[ab]😀c");
        check(right, "[a]b[c]d", "b[a]d[c]");
        check(right, "[a][b]c", "b[a]c");
        check(left, "x[a\nb]", "x[a\nb]");
    }

    #[test]
    fn letters_swap_around_the_caret_and_across_a_line_start() {
        let id = "editor.action.transposeLetters";
        check(id, "|abc", "|abc");
        check(id, "a|", "a|");
        check(id, "a|bc", "ba|c");
        check(id, "abc|", "acb|");
        check(id, "ab\n|cd", "abc\n|d");
        check(id, "ab\n|", "a\nb|");
        check(id, "a|😀c", "😀a|c");
        check(id, "a|b c|d", "ba| dc|");
        check(id, "[ab]", "[ab]");
    }

    #[test]
    fn cutting_and_the_final_line_break_keep_the_caret() {
        check("editor.action.insertFinalNewLine", "a|b", "a|b\n");
        check("editor.action.insertFinalNewLine", "ab|", "ab|\n");
        check("editor.action.insertFinalNewLine", "ab\n  |", "ab\n  |");
        check("cut", "a\nb|c\nd", "a\n|d");
        check("cut", "a\nbc|", "a|");
        check("cut", "a[b]c|\nd", "|d");
        check("cut", "a[b]c", "a|c");
    }

    #[test]
    fn values_step_through_numbers_and_known_words() {
        let (up, down) = (
            "editor.action.inPlaceReplace.up",
            "editor.action.inPlaceReplace.down",
        );
        check(down, "x = 12|", "x = [13]");
        check(down, "x = 9|", "x = [10]");
        check(down, "x = |9", "x = [10]");
        check(down, "x = 1|2", "x = 1|3");
        check(up, "x = 0|", "x = 0|");
        check(up, "x = [10]", "x = [9]");
        check(up, "1.2|5", "1.2|4");
        check(up, "1.25|", "[0.25]");
        check(down, "tr|ue, |x", "[false], |x");
        check(up, "pub|lic", "[private]");
        check(down, "WriteOnly|", "[Private]");
        check(down, "wo|rd", "wo|rd");
        check(down, "|", "|");
        check(down, "99999999999999999999|", "[100000000000000000000]");
        check(down, "[1\n2]", "[1\n2]");
        assert_eq!(number("0x10", true), None);
        assert_eq!(number("-1", true).as_deref(), Some("0"));
        assert_eq!(number("1e3", true).as_deref(), Some("1001"));
    }

    #[test]
    fn pastes_spread_over_cursors_and_whole_lines_go_above() {
        let run = |marked: &str, new: &str, each: &[&str], line| {
            let (text, ranges) = parse(marked);
            let each = each.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            let change = paste(&text, &ranges, new, &each, line, false);
            show(&write(&text, &change), &change.ranges)
        };
        assert_eq!(run("a|b", "x\ny", &[], false), "ax\ny|b");
        assert_eq!(run("a|b|", "x\ny\n", &[], false), "ax|by|");
        assert_eq!(run("a|b|", "x\ny", &["1", "2"], false), "a1|b2|");
        assert_eq!(run("a|b|", "xy", &[], false), "axy|bxy|");
        assert_eq!(run("a\nb|c", "x\n", &[], true), "a\nx\nb|c");
        assert_eq!(run("a[b]c", "x\n", &[], true), "ax\n|c");
        assert_eq!(run("a|", "x\ny\n", &[], true), "ax\ny\n|");
    }

    #[test]
    fn deletions_merge_and_insertions_track_every_caret() {
        let change = delete(vec![4..6, 0..2, 5..8]);
        assert_eq!(change.edits.len(), 2);
        assert_eq!(write("ab cdefgh", &change), " ch");
        assert_eq!(change.ranges, [(2..2, false), (0..0, false), (2..2, false)]);
        let change = insert(vec![(4..4, "XY".into()), (1..2, "Z".into())], true);
        assert_eq!(write("abcde", &change), "aZcdXYe");
        assert_eq!(show("aZcdXYe", &change.ranges), "aZ|cdXY|e");
        let change = insert(vec![(2..3, "Y".into()), (1..2, "".into())], true);
        assert_eq!(write("abcde", &change), "aYde");
        assert_eq!(change.ranges, [(2..2, false), (1..1, false)]);
    }
}
