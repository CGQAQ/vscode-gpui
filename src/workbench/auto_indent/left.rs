//! What Backspace takes from a letter or emoji that has several parts, such as
//! a Thai vowel or a skin color. After getLeftDeleteOffset in strings.ts of
//! Code - OSS, Copyright (c) Microsoft Corporation, MIT License.
use crate::workbench::{completions::score::is_emoji, editor_commands::edits};
use std::ops::Range;

/// Where the last part of this text starts.
fn last_part(text: &str) -> usize {
    let mut chars = text.char_indices().rev();
    let Some((last, mut c)) = chars.next() else {
        return 0;
    };
    let mut at = last;
    while matches!(c, '\u{1f3fb}'..='\u{1f3ff}' | '\u{fe0f}' | '\u{20e3}') {
        match chars.next() {
            Some(next) => (at, c) = next,
            None => return last,
        }
    }
    if !is_emoji(c) {
        return last;
    }
    // What joins it with the emoji before goes, too.
    match chars.next() {
        Some((joiner, '\u{200d}')) => joiner,
        _ => at,
    }
}

/// What Backspace deletes at a cursor or a selection.
pub(super) fn part(text: &str, range: &Range<usize>) -> Range<usize> {
    let before = &text[..range.start];
    let start = match range.is_empty() {
        false => range.start,
        // One step also for "\r\n".
        true if before.ends_with(|c: char| c.is_ascii()) => edits::previous(text, range.start),
        true => last_part(before),
    };
    start..range.end
}

/// What to delete at cursors, if the editor would take more than one part.
pub(super) fn parts(text: &str, ranges: &super::Ranges) -> Option<Vec<Range<usize>>> {
    let parts: Vec<_> = ranges.iter().map(|(range, _)| part(text, range)).collect();
    let usual = |range: &Range<usize>| match range.is_empty() {
        true => edits::previous(text, range.start),
        false => range.start,
    };
    let mut both = ranges.iter().zip(&parts);
    let is_other = both.any(|((range, _), part)| part.start != usual(range));
    is_other.then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_emoji_lose_their_last_part() {
        let steps = |text: &str| {
            let mut ends = vec![];
            let mut text = text;
            while !text.is_empty() {
                text = &text[..last_part(text)];
                ends.push(text.to_owned());
            }
            ends
        };
        assert_eq!(steps("ab"), ["a", ""]);
        assert_eq!(steps("สดี"), ["สด", "ส", ""]);
        assert_eq!(steps("e\u{301}"), ["e", ""]);
        // A color and a variant go with their emoji.
        assert_eq!(steps("a👶🏾"), ["a", ""]);
        assert_eq!(steps("❤\u{fe0f}"), [""]);
        assert_eq!(steps("👨‍👩🏽‍👧"), ["👨‍👩🏽", "👨", ""]);
        assert_eq!(steps("\u{1f3fb}"), [""]);
        assert_eq!(steps("a\u{20e3}"), ["a", ""]);
    }

    #[test]
    fn only_letters_with_several_parts_need_help() {
        let at = |at| (at..at, false);
        assert_eq!(parts("abc", &vec![at(2)]), None);
        assert_eq!(parts("é", &vec![at(2)]), None);
        let text = "a\nด\u{e35}";
        let end = text.len();
        let one = parts(text, &vec![at(end)]).unwrap();
        assert_eq!((one.len(), &one[0]), (1, &(end - 3..end)));
        // The others do what they would do without it.
        let some = vec![at(end), at(2), (0..1, true)];
        assert_eq!(parts(text, &some), Some(vec![end - 3..end, 1..2, 0..1]));
        assert_eq!(parts(text, &vec![at(0)]), None);
    }
}
