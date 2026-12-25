//! Finds unusual characters in a text, with the rules of
//! `unicodeTextModelHighlighter.ts` in Code - OSS.
use super::characters::{Ambiguous, is_invisible};
use regex::Regex;
use std::{collections::BTreeSet, ops::Range, sync::LazyLock};

/// With more of them, a bar above the text replaces the boxes.
pub const MOST: usize = 1000;

/// A number, or anything between the usual separators and spaces.
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    let separators = regex::escape("`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?");
    let spaces = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";
    Regex::new(&format!(
        r"-?[0-9]*\.[0-9][0-9A-Za-z_]*|[^{separators}{spaces}]+"
    ))
    .unwrap()
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// It looks like this other character.
    Ambiguous(char),
    Invisible,
    NotAscii,
}

/// What the settings want to see.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub not_ascii: bool,
    pub ambiguous: bool,
    pub invisible: bool,
    pub allowed: BTreeSet<char>,
    pub languages: Vec<String>,
}

impl Rules {
    pub fn finds_any(&self) -> bool {
        self.not_ascii || self.ambiguous || self.invisible
    }
}

/// The characters beside another one in a word.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Word {
    has_ascii: bool,
    /// Something that looks like itself only, such as `й`.
    has_foreign: bool,
}

pub fn is_plain(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='~')
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub ranges: Vec<Range<usize>>,
    /// There were too many to list them all.
    pub more: bool,
    pub ambiguous: usize,
    pub invisible: usize,
    pub not_ascii: usize,
}

pub struct Scanner {
    rules: Rules,
    ambiguous: Ambiguous,
}

impl Scanner {
    pub fn new(rules: Rules) -> Self {
        let ambiguous = Ambiguous::new(rules.languages.iter().map(String::as_str));
        Self { rules, ambiguous }
    }

    /// Why a character on its own has a box.
    pub fn reason(&self, c: char) -> Option<Reason> {
        self.reason_in(c, None)
    }

    fn reason_in(&self, c: char, word: Option<Word>) -> Option<Reason> {
        if self.rules.allowed.contains(&c) {
            return None;
        }
        if self.rules.not_ascii {
            return Some(Reason::NotAscii);
        }
        // A word of another language is as it should be. One that mixes its
        // letters with those of English is not.
        if word.is_some_and(|word| !word.has_ascii && word.has_foreign) {
            return None;
        }
        if self.rules.invisible && !is_plain(c) && is_invisible(c) {
            return Some(Reason::Invisible);
        }
        let twin = self.ambiguous.twin(c).filter(|_| self.rules.ambiguous)?;
        Some(Reason::Ambiguous(twin))
    }

    fn word(&self, text: &str) -> Word {
        let is_foreign = |c| !is_plain(c) && self.ambiguous.twin(c).is_none() && !is_invisible(c);
        Word {
            has_ascii: text.chars().any(is_plain),
            has_foreign: text.chars().any(is_foreign),
        }
    }

    /// Add what is in a part of a text that starts at `from`.
    pub fn scan(&self, text: &str, from: usize, found: &mut Found) {
        let mut start = from;
        for line in text.split('\n') {
            if !line.bytes().all(|b| is_plain(char::from(b))) {
                self.scan_line(line, start, found);
            }
            if found.more {
                return;
            }
            start += line.len() + 1;
        }
    }

    fn scan_line(&self, line: &str, start: usize, found: &mut Found) {
        let mut words = WORD.find_iter(line).peekable();
        let mut known: Option<(usize, Word)> = None;
        for (at, c) in line.char_indices().filter(|(_, c)| !is_plain(*c)) {
            // Most characters are neither odd nor hidden.
            if self.reason(c).is_none() {
                continue;
            }
            // Right after a number, a character belongs to no word.
            while words.next_if(|word| word.end() < at).is_some() {}
            let word = words.peek().filter(|word| word.range().contains(&at));
            let word = word.map(|word| match known {
                Some((start, read)) if start == word.start() => read,
                _ => {
                    let read = self.word(word.as_str());
                    known = Some((word.start(), read));
                    read
                }
            });
            match self.reason_in(c, word) {
                None => continue,
                Some(Reason::Ambiguous(_)) => found.ambiguous += 1,
                Some(Reason::Invisible) => found.invisible += 1,
                Some(Reason::NotAscii) => found.not_ascii += 1,
            }
            if found.ranges.len() == MOST {
                found.more = true;
                return;
            }
            let at = start + at;
            found.ranges.push(at..at + c.len_utf8());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usual() -> Rules {
        Rules {
            ambiguous: true,
            invisible: true,
            ..Rules::default()
        }
    }

    fn found(rules: Rules, text: &str) -> Vec<&str> {
        let mut found = Found::default();
        Scanner::new(rules).scan(text, 0, &mut found);
        let ranges = found.ranges.into_iter();
        ranges.map(|range| &text[range]).collect()
    }

    #[test]
    fn finds_what_does_not_fit_into_its_word() {
        assert_eq!(found(usual(), "const аbc = 1;\nplain"), ["а"]);
        // The same letters are right in a word of their own language.
        assert!(found(usual(), "// тайна\n\"край\"").is_empty());
        assert_eq!(found(usual(), "// а"), ["а"]);
        assert_eq!(found(usual(), "тайна_a"), ["а", "а"]);
        assert_eq!(found(usual(), "a\u{200b}b\u{a0}c"), ["\u{200b}", "\u{a0}"]);
        assert_eq!(found(usual(), "x ＝ 1；"), ["＝", "；"]);
        assert!(found(usual(), "naïve café 日本語 ❤\u{fe0f}\tab\r").is_empty());
        assert_eq!(found(usual(), "a❤\u{fe0f}"), ["\u{fe0f}"]);
        // A number ends before letters that do not belong to it.
        assert!(found(usual(), "1.5йо").is_empty());
        assert_eq!(found(usual(), "15йо"), ["о"]);
        assert_eq!(found(usual(), "a\u{c}\u{7f}b"), ["\u{c}", "\u{7f}"]);
    }

    #[test]
    fn settings_leave_characters_out() {
        let text = "аb a\u{200b} é";
        assert_eq!(found(usual(), text).len(), 2);
        let only = |change: fn(&mut Rules)| {
            let mut rules = usual();
            change(&mut rules);
            found(rules, text)
        };
        assert_eq!(only(|rules| rules.ambiguous = false), ["\u{200b}"]);
        assert_eq!(only(|rules| rules.invisible = false), ["а"]);
        assert_eq!(only(|rules| rules.not_ascii = true).len(), 3);
        let some = only(|rules| {
            rules.not_ascii = true;
            rules.allowed.insert('é');
        });
        assert_eq!(some.len(), 2);
        assert_eq!(only(|rules| rules.languages.push("ru".into())).len(), 1);
        assert!(!Rules::default().finds_any());
        let scanner = Scanner::new(usual());
        assert_eq!(scanner.reason('а'), Some(Reason::Ambiguous('a')));
        assert_eq!(scanner.reason('\u{200b}'), Some(Reason::Invisible));
        assert_eq!((scanner.reason('é'), scanner.reason('\t')), (None, None));
    }

    #[test]
    fn stops_counting_after_a_thousand() {
        let scanner = Scanner::new(usual());
        let mut found = Found::default();
        scanner.scan(&"аb\n".repeat(MOST), 10, &mut found);
        assert_eq!((found.ranges.len(), found.more), (MOST, false));
        assert_eq!(found.ranges[1], 14..16);
        scanner.scan("\u{200b}а", 9000, &mut found);
        assert_eq!((found.ranges.len(), found.more), (MOST, true));
        assert_eq!((found.ambiguous, found.invisible), (MOST, 1));
    }
}
