//! The filter of the console: words with commas between them. One of them has
//! to be in a line, and none that starts with an exclamation mark.
use crate::workspace::search::split_patterns;
use regex::{Regex, RegexBuilder};

#[derive(Clone, Default)]
pub(in crate::workbench) struct Filter {
    pub text: String,
    include: Vec<Word>,
    exclude: Vec<Word>,
}

/// It is somewhere in a line, or a line such as `getUserName` begins with
/// names that have its letters, such as `gun`.
#[derive(Clone)]
struct Word {
    pattern: Regex,
    initials: Option<Vec<char>>,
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

/// More of a line is not looked at for initials.
const INITIALS: usize = 60;

impl Word {
    fn new(text: &str) -> Option<Self> {
        let count = |fits: fn(&char) -> bool| text.chars().filter(fits).count();
        let capitals = count(char::is_ascii_uppercase);
        let is_plain = capitals == 0 || count(char::is_ascii_lowercase) == 0;
        let fits = if is_plain && count(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) == 0 {
            text.encode_utf16().count() <= 30
        } else {
            capitals <= 5
        };
        Some(Self {
            pattern: pattern(text, true)?,
            initials: fits.then(|| text.to_lowercase().chars().collect()),
        })
    }

    fn is_in(&self, line: &str) -> bool {
        self.pattern.is_match(line)
            || (self.initials.as_ref()).is_some_and(|word| has_initials(word, line))
    }
}

/// Whether the letters of a word lead through a text from one start of a name
/// to the next, as Code - OSS filters lists.
fn has_initials(word: &[char], text: &str) -> bool {
    let mut text: Vec<char> = text.trim().chars().take(INITIALS).collect();
    let share = |fits: fn(&char) -> bool| {
        text.iter().filter(|c| fits(c)).count() as f32 / text.len().max(1) as f32
    };
    let (upper, lower) = (
        share(char::is_ascii_uppercase),
        share(char::is_ascii_lowercase),
    );
    let numbers = share(char::is_ascii_digit);
    if lower <= 0.2 || upper >= 0.8 || upper + lower + numbers <= 0.6 || numbers >= 0.2 {
        if lower > 0. || upper <= 0.6 {
            return false;
        }
        text.iter_mut().for_each(|c| c.make_ascii_lowercase());
    }
    let starts = |at: usize| {
        text[at].is_ascii_uppercase()
            || text[at].is_ascii_digit()
            || at > 0 && !text[at - 1].is_ascii_alphanumeric()
    };
    // Where the next letter can be. The first one can also begin the text.
    let mut open: Vec<bool> = (0..text.len()).map(|at| at == 0 || starts(at)).collect();
    for (index, letter) in word.iter().enumerate() {
        let fits = |at: &usize| open[*at] && text[*at].to_lowercase().eq([*letter]);
        let Some(first) = (0..text.len()).find(fits) else {
            return false;
        };
        if index + 1 == word.len() {
            return true;
        }
        let follows = |at: usize| at > 0 && fits(&(at - 1)) || at > first && starts(at);
        open = (0..text.len()).map(follows).collect();
    }
    true
}

impl Filter {
    pub fn new(text: &str) -> Self {
        let mut filter = Self {
            text: text.to_owned(),
            ..Self::default()
        };
        for word in split_patterns(text) {
            if let Some(word) = word.strip_prefix('!') {
                filter.exclude.extend(Word::new(word));
            } else {
                // A backslash is for a word that starts with an exclamation mark.
                let word = word.strip_prefix('\\').unwrap_or(word);
                filter.include.extend(Word::new(word));
            }
        }
        filter
    }

    pub fn shows(&self, line: &str) -> bool {
        let has = |words: &[Word]| words.iter().any(|word| word.is_in(line));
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
        assert!(shows("gun", "getUserName") && !shows("gnu", "getUserName"));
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
