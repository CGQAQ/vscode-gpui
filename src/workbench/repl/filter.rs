//! The filter of the console: words with commas between them. One of them has
//! to be in a line, and none that starts with an exclamation mark.
use crate::workspace::search::split_patterns;
use regex::{Regex, RegexBuilder};

#[derive(Clone, Default)]
pub(in crate::workbench) struct Filter {
    pub text: String,
    include: Vec<Regex>,
    exclude: Vec<Regex>,
}

/// A text to look for, without regard to capital letters.
pub(super) fn word(text: &str) -> Option<Regex> {
    pattern(text, false)
}

fn pattern(word: &str, has_wildcards: bool) -> Option<Regex> {
    // A lone exclamation mark must not hide everything.
    if word.is_empty() {
        return None;
    }
    let mut text = regex::escape(word);
    if has_wildcards {
        text = text.replace("\\*", ".*");
    }
    RegexBuilder::new(&text).case_insensitive(true).build().ok()
}

impl Filter {
    pub fn new(text: &str) -> Self {
        let mut filter = Self {
            text: text.to_owned(),
            ..Self::default()
        };
        for word in split_patterns(text) {
            if let Some(word) = word.strip_prefix('!') {
                filter.exclude.extend(pattern(word, true));
            } else {
                // A backslash is for a word that starts with an exclamation mark.
                let word = word.strip_prefix('\\').unwrap_or(word);
                filter.include.extend(pattern(word, true));
            }
        }
        filter
    }

    pub fn shows(&self, line: &str) -> bool {
        let has = |words: &[Regex]| words.iter().any(|word| word.is_match(line));
        !has(&self.exclude) && (self.include.is_empty() || has(&self.include))
    }
}

/// Where a text is in a line.
pub(super) fn places(line: &str, word: &Regex) -> Vec<std::ops::Range<usize>> {
    word.find_iter(line).map(|found| found.range()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_include_and_exclude_lines() {
        let shows = |filter: &str, line: &str| Filter::new(filter).shows(line);
        assert!(shows("", "anything") && shows(" , ", "anything"));
        assert!(shows("ERR, warn", "an error") && shows("ERR, warn", "Warning"));
        assert!(!shows("err, warn", "fine"));
        assert!(!shows("err, !known", "a known error") && shows("!known", "new"));
        assert!(shows("get*200", "GET /cats 200") && !shows("get*200", "GET /cats 404"));
        assert!(shows("\\!bang", "a !bang") && !shows("\\!bang", "a bang"));
        assert!(shows("a.c", "a.c") && !shows("a.c", "abc"));
        assert!(shows("!", "x"));
    }

    #[test]
    fn finds_all_places_of_a_text() {
        let places = |line: &str, text: &str| places(line, &word(text).unwrap());
        assert_eq!(places("Cat 🐈 cat", "cat"), [0..3, 9..12]);
        assert_eq!(
            places("a*b ab", "a*b"),
            [std::ops::Range { start: 0, end: 3 }]
        );
        assert!(word("").is_none());
    }
}
