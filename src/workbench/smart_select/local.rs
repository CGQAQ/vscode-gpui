//! What a selection grows to if no extension knows the text: parts of words,
//! words, brackets and lines. After wordSelections.ts and smartSelect.ts of
//! Code - OSS, Copyright (c) Microsoft Corporation, MIT License.
use std::{cmp::Reverse, ops::Range};

pub(super) struct Rules {
    /// Start with "foo" in "fooBar".
    pub parts: bool,
    /// Take lines without and with the spaces around them.
    pub spaces: bool,
}

/// The part of a word like "fooBar" or "foo_bar" that a place is in.
fn part(word: &str, at: usize) -> Option<Range<usize>> {
    let letter = |i| word.as_bytes().get(i).copied().unwrap_or(0);
    let mut last = 0_u8;
    let start = (0..=at).rev().find(|&i| {
        let c = letter(i);
        let next = std::mem::replace(&mut last, c);
        i != at && matches!(c, b'_' | b'-') || c.is_ascii_lowercase() && next.is_ascii_uppercase()
    });
    let start = start.map_or(0, |i| i + 1);
    last = letter(start);
    let end = (at..word.len()).find(|&i| {
        let c = letter(i);
        let before = std::mem::replace(&mut last, c);
        c.is_ascii_uppercase() && before.is_ascii_lowercase() || matches!(c, b'_' | b'-')
    });
    let end = end.unwrap_or(word.len());
    (start < end).then_some(start..end)
}

fn contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn line(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    start..text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// The lines of a range, if a larger one goes on in others: first without the
/// spaces around them, then whole.
fn lines(text: &str, range: &Range<usize>, next: &Range<usize>) -> Vec<Range<usize>> {
    let (first, last) = (line(text, range.start), line(text, range.end));
    if line(text, next.start) == first && line(text, next.end) == last {
        return vec![];
    }
    let blank = [' ', '\t'];
    let from = first.end - text[first.clone()].trim_start_matches(blank).len();
    let to = last.start + text[last.clone()].trim_end_matches(blank).len();
    let trimmed = (from < first.end && last.start < to).then_some(from..to);
    let mut list = Vec::from_iter(trimmed);
    list.push(first.start..last.end);
    list.dedup();
    list.retain(|lines| {
        let fits = contains(lines, range) && contains(next, lines);
        fits && lines != range && lines != next
    });
    list
}

/// From the inside out. The brackets are those around the caret.
pub(super) fn ranges(
    text: &str,
    caret: usize,
    word: Option<Range<usize>>,
    brackets: Vec<Range<usize>>,
    rules: &Rules,
) -> Vec<Range<usize>> {
    let mut all = brackets;
    if let Some(word) = word {
        let part = part(&text[word.clone()], caret - word.start).filter(|_| rules.parts);
        all.extend(part.map(|part| word.start + part.start..word.start + part.end));
        all.push(word);
    }
    let own = line(text, caret);
    if !own.is_empty() && text[own.clone()].trim_matches([' ', '\t']).is_empty() {
        all.push(own);
    }
    all.push(0..text.len());
    all.sort_by_key(|range| (Reverse(range.start), range.end));
    let mut grown: Vec<Range<usize>> = vec![];
    for range in all {
        let Some(last) = grown.last().cloned() else {
            grown.push(range);
            continue;
        };
        if !contains(&range, &last) || range == last {
            continue;
        }
        if rules.spaces {
            grown.extend(lines(text, &last, &range));
        }
        grown.push(range);
    }
    grown.retain(|range| !range.is_empty());
    grown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_word_ends_at_another_case_or_a_line() {
        let find = |marked: &str| {
            let at = marked.find('|').unwrap();
            let word = marked.replace('|', "");
            part(&word, at).map(|part| word[part].to_owned())
        };
        let found = |marked| find(marked).unwrap_or_default();
        assert_eq!(found("f|ooBar"), "foo");
        assert_eq!(found("foo|Bar"), "Bar");
        assert_eq!(found("fooBar|"), "Bar");
        assert_eq!(found("foo|_bar"), "foo");
        assert_eq!(found("foo_|bar"), "bar");
        assert_eq!(found("äB|c"), "äBc");
        assert_eq!(found("ä|_b"), "ä");
        assert_eq!(found("HTTPSer|ver"), "HTTPServer");
        assert_eq!(find("|_a"), None);
    }

    #[test]
    fn a_selection_grows_from_the_inside_out() {
        let text = "a {\n\tfooBar \n}";
        let grow = |parts, spaces| {
            let rules = Rules { parts, spaces };
            let found = ranges(text, 6, Some(5..11), vec![3..13, 2..14], &rules);
            let found = found.into_iter().map(|range| &text[range]);
            found.collect::<Vec<_>>()
        };
        let block = "\n\tfooBar \n";
        let whole = "{\n\tfooBar \n}";
        assert_eq!(grow(false, false), ["fooBar", block, whole, text]);
        let all = ["foo", "fooBar", "\tfooBar ", block, whole, text];
        assert_eq!(grow(true, true), all);
        let rules = Rules {
            parts: true,
            spaces: true,
        };
        // Without a word there is nothing smaller than the whole text.
        let without = |text, caret| ranges(text, caret, None, vec![], &rules);
        assert_eq!(without("a = b;\nc", 2).last(), Some(&(0..8)));
        assert_eq!(without("a = b;\nc", 2).len(), 1);
        assert_eq!(without("a\n  \nb", 3), [2..4, 0..6]);
        assert!(without("", 0).is_empty());
    }
}
