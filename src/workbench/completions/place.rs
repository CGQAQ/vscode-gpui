//! The line around the cursor, which decides when suggestions come and go.
use crate::workbench::auto_indent::Rules;
use std::ops::Range;

/// Columns count UTF-16 units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub line: usize,
    pub column: usize,
    /// The line up to the cursor.
    pub leading: String,
    /// What was typed of the word at the cursor, which can be nothing.
    pub word: Range<usize>,
    /// The whole word that the cursor touches.
    whole: Option<Range<usize>>,
    number: bool,
}

/// The byte of a column, or the end of a shorter text.
pub(super) fn byte(text: &str, column: usize) -> usize {
    if text.is_ascii() {
        return column.min(text.len());
    }
    let mut units = 0;
    let at = text.char_indices().find(|(_, c)| {
        let here = units;
        units += c.len_utf16();
        here >= column
    });
    at.map_or(text.len(), |(at, _)| at)
}

/// Whether JavaScript would read this word as a number.
pub(super) fn is_number(word: &str) -> bool {
    let digits = |radix: u32| move |c: char| c.is_digit(radix);
    let low = word.to_ascii_lowercase();
    for (start, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = low.strip_prefix(start) {
            return !rest.is_empty() && rest.chars().all(digits(radix));
        }
    }
    let plain = low.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        && !low.contains(['i', 'n']);
    word.trim_start_matches(['-', '+']) == "Infinity" || (plain && low.parse::<f64>().is_ok())
}

impl Place {
    pub fn new(line: usize, text: &str, column: usize, rules: &Rules) -> Self {
        let whole = rules.word_at(text, column);
        let start = whole.as_ref().map_or(column, |word| word.start);
        let number = whole
            .as_ref()
            .is_some_and(|word| is_number(&text[byte(text, word.start)..byte(text, word.end)]));
        Self {
            line,
            column,
            leading: text[..byte(text, column)].to_owned(),
            word: start..column,
            whole,
            number,
        }
    }

    pub fn typed(&self) -> &str {
        &self.leading[byte(&self.leading, self.word.start)..]
    }

    /// Whether typing here should show suggestions: at the end of a word, or
    /// after one letter in front of a word.
    pub fn starts(&self) -> bool {
        self.whole
            .as_ref()
            .is_some_and(|word| word.end == self.column || word.start + 1 == self.column)
            && !self.number
    }

    pub fn ends_word(&self) -> bool {
        (self.whole.as_ref()).is_some_and(|word| word.end == self.column)
    }

    pub fn indent(&self) -> &str {
        let rest = self.leading.trim_start_matches([' ', '\t']);
        &self.leading[..self.leading.len() - rest.len()]
    }

    /// The line without the text that nothing fits, and blanks after it.
    pub fn before_text(&self) -> &str {
        let text = self.leading.trim_end();
        let start = text.rfind(char::is_whitespace);
        let width = |at| text[at..].chars().next().map_or(0, char::len_utf8);
        &text[..start.map_or(0, |at| at + width(at))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::auto_indent::Languages;

    fn place(text: &str, column: usize) -> Place {
        Place::new(3, text, column, &Languages::default().get("plaintext"))
    }

    #[test]
    fn suggestions_start_at_the_end_of_a_word_or_right_after_its_first_letter() {
        let starts = |text, column| place(text, column).starts();
        assert!(starts("one", 3) && starts("one", 1));
        assert!(!starts("one", 2) && !starts("one ", 4) && !starts("", 0));
        assert!(!starts("one", 0));
        for number in ["42", "0x1F", "1e5", "-7.5", "0b10"] {
            assert!(!starts(number, number.len()), "{number}");
        }
        for word in ["0x", "infinity", "nan", "a1", "0b12", "1n"] {
            assert!(starts(word, word.len()), "{word}");
        }
    }

    #[test]
    fn a_place_knows_the_typed_part_of_its_word() {
        let at = place("\t 🐈 some.value", 12);
        assert_eq!((at.typed(), at.word.clone()), ("va", 10..12));
        assert_eq!((at.indent(), at.leading.as_str()), ("\t ", "\t 🐈 some.va"));
        let none = place("a. ", 2);
        assert_eq!((none.typed(), none.word.clone()), ("", 2..2));
        assert!(place("one two", 3).ends_word() && !place("one two", 5).ends_word());
    }

    #[test]
    fn the_text_that_nothing_fits_is_the_last_one_on_the_line() {
        let before = |text: &str| place(text, text.len()).before_text().to_owned();
        assert_eq!(before("one a.two"), "one ");
        assert_eq!(before("one a.two  "), "one ");
        assert_eq!(before("a.two"), "");
        assert_eq!(before("one\u{3000}a"), "one\u{3000}");
    }
}
