//! Word commands operate on logical text, independent of soft wraps.
//! All offsets here are UTF-8 byte offsets in the entire buffer.

use super::locale_words::{self, Rules};

pub(in crate::workbench) const DEFAULT_SEPARATORS: &str = r#"`~!@#$%^&*()-=+[{]}\|;:'",.<>/?"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::workbench) enum Word {
    Left,
    StartLeft,
    EndLeft,
    EndRight,
    StartRight,
    AccessibilityLeft,
    AccessibilityRight,
    PartLeft,
    PartRight,
}

impl Word {
    /// Like `at`, with the words of a language if they are known.
    pub(in crate::workbench) fn among(
        self,
        text: &str,
        head: usize,
        rules: Rules,
        multicursor: bool,
    ) -> usize {
        let head = text.floor_char_boundary(head);
        locale_words::go(self, text, head, rules, multicursor)
            .unwrap_or_else(|| self.at(text, head, rules.separators, multicursor))
    }

    pub(in crate::workbench) fn parse(id: &str) -> Option<Self> {
        let name = id.strip_prefix("cursorWord")?;
        Some(match name.strip_suffix("Select").unwrap_or(name) {
            "Left" => Self::Left,
            "StartLeft" => Self::StartLeft,
            "EndLeft" => Self::EndLeft,
            "Right" | "EndRight" => Self::EndRight,
            "StartRight" => Self::StartRight,
            "AccessibilityLeft" => Self::AccessibilityLeft,
            "AccessibilityRight" => Self::AccessibilityRight,
            "PartLeft" | "PartStartLeft" => Self::PartLeft,
            "PartRight" => Self::PartRight,
            _ => return None,
        })
    }

    pub(super) fn right(self) -> bool {
        matches!(
            self,
            Self::EndRight | Self::StartRight | Self::AccessibilityRight | Self::PartRight
        )
    }

    pub(in crate::workbench) fn at(
        self,
        text: &str,
        head: usize,
        separators: &str,
        multicursor: bool,
    ) -> usize {
        use Word::*;
        let accessible = matches!(self, AccessibilityLeft | AccessibilityRight);
        let mut scan = Scan {
            text,
            at: text.floor_char_boundary(head),
            right: self.right(),
            separators: if accessible {
                DEFAULT_SEPARATORS
            } else {
                separators
            },
        };
        let crossed = scan.cross_eol();
        match self {
            PartLeft | PartRight => {
                // The nearest word start or end is the edge of the current
                // run. A part boundary or a newline can stop us sooner.
                if !crossed {
                    let start = scan.at;
                    scan.run();
                    return part(text, start, scan.at);
                }
            }
            StartRight | AccessibilityRight | EndLeft => {
                // Move past this word to the near edge of the next one.
                // On a new line the first word's start is itself a stop.
                if !crossed || self == EndLeft {
                    scan.run();
                }
                scan.skip_gaps(accessible);
            }
            StartLeft | Left | EndRight | AccessibilityLeft => {
                scan.skip_gaps(accessible);
                // Fast word movement joins a single separator to the word
                // beyond it. Left with multiple carets always stops instead.
                let fast = self == EndRight || (self == Left && !multicursor);
                let start = scan.at;
                let starts_run = fast && scan.kind(!scan.right) != Kind::Separator;
                if scan.run() == Kind::Separator
                    && starts_run
                    && text[start.min(scan.at)..start.max(scan.at)]
                        .encode_utf16()
                        .nth(1)
                        .is_none()
                    && scan.kind(scan.right) == Kind::Regular
                {
                    scan.run();
                }
            }
        }
        scan.at
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::workbench) enum Kind {
    Edge,
    Space,
    Separator,
    Regular,
}

pub(in crate::workbench) fn classify(c: char, separators: &str) -> Kind {
    match c {
        '\r' | '\n' => Kind::Edge,
        ' ' | '\t' => Kind::Space,
        _ if separators.contains(c) => Kind::Separator,
        _ => Kind::Regular,
    }
}

struct Scan<'a> {
    text: &'a str,
    at: usize,
    right: bool,
    separators: &'a str,
}

impl Scan<'_> {
    fn cross_eol(&mut self) -> bool {
        let before = &self.text[..self.at];
        let after = &self.text[self.at..];
        if self.right {
            if !after.starts_with(['\r', '\n']) {
                return false;
            }
            self.at += 1 + usize::from(after.starts_with("\r\n"));
        } else {
            if !before.ends_with(['\r', '\n']) {
                return false;
            }
            self.at -= 1 + usize::from(before.ends_with("\r\n"));
        }
        true
    }

    fn classify(&self, c: char) -> Kind {
        classify(c, self.separators)
    }

    fn kind(&self, right: bool) -> Kind {
        let c = if right {
            self.text[self.at..].chars().next()
        } else {
            self.text[..self.at].chars().next_back()
        };
        c.map_or(Kind::Edge, |c| self.classify(c))
    }

    fn run(&mut self) -> Kind {
        let kind = self.kind(self.right);
        if kind != Kind::Edge {
            let same = |c| self.classify(c) == kind;
            self.at = if self.right {
                self.text.len() - self.text[self.at..].trim_start_matches(same).len()
            } else {
                self.text[..self.at].trim_end_matches(same).len()
            };
        }
        kind
    }

    fn skip_gaps(&mut self, accessible: bool) {
        loop {
            match self.kind(self.right) {
                Kind::Space => (),
                Kind::Separator if accessible => (),
                _ => break,
            }
            self.run();
        }
    }
}

pub(super) fn part(text: &str, start: usize, end: usize) -> usize {
    let right = start < end;
    let bytes = text.as_bytes();
    let boundary = |&at: &usize| {
        let (a, b) = (bytes[at - 1], bytes[at]);
        let joiner = if right { b } else { a };
        if matches!(joiner, b'_' | b'-') && a != b {
            return true;
        }
        // Lowercase/digit → uppercase or the last capital of an acronym
        // followed by a lowercase letter or digit, as in "HTTPServer".
        let lower = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
        b.is_ascii_uppercase()
            && (lower(a)
                || (a.is_ascii_uppercase() && bytes.get(at + 1).is_some_and(|&c| lower(c))))
    };
    let mut positions = start.min(end) + 1..start.max(end);
    if right {
        positions.find(boundary)
    } else {
        positions.rfind(boundary)
    }
    .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_SEPARATORS,
        Word::{self, *},
    };

    // Mark every stop, excluding the initial caret. Check each command can
    // advance from the previous stop and stays still at the buffer edge.
    fn stops(word: Word, marked: &str, separators: &str) {
        let mut text = String::new();
        let mut expected = Vec::new();
        for c in marked.chars() {
            if c == '|' {
                expected.push(text.len());
            } else {
                text.push(c);
            }
        }
        if !word.right() {
            expected.reverse();
        }
        let mut at = if word.right() { 0 } else { text.len() };
        for next in expected {
            assert_eq!(
                word.at(&text, at, separators, false),
                next,
                "{word:?} at {at} in {marked:?}"
            );
            at = next;
        }
        assert_eq!(at, if word.right() { text.len() } else { 0 });
        assert_eq!(word.at(&text, at, separators, false), at);
    }

    #[test]
    fn accepts_only_pinned_ids_and_selection_variants() {
        for (name, word) in [
            ("Left", Left),
            ("Right", EndRight),
            ("StartLeft", StartLeft),
            ("EndLeft", EndLeft),
            ("StartRight", StartRight),
            ("EndRight", EndRight),
            ("AccessibilityLeft", AccessibilityLeft),
            ("AccessibilityRight", AccessibilityRight),
            ("PartLeft", PartLeft),
            ("PartStartLeft", PartLeft),
            ("PartRight", PartRight),
        ] {
            for suffix in ["", "Select"] {
                assert_eq!(
                    Word::parse(&format!("cursorWord{name}{suffix}")),
                    Some(word)
                );
            }
            assert_eq!(word.at("", 0, "", false), 0);
        }
        for id in [
            "cursorLeft",
            "cursorWordPartStartRight",
            "cursorWordRightSelectSelect",
            "deleteWordLeft",
        ] {
            assert_eq!(Word::parse(id), None);
        }
    }

    #[test]
    fn start_end_and_fast_commands_differ_on_adjacent_punctuation() {
        stops(Left, "|deep.|object.|property", DEFAULT_SEPARATORS);
        stops(StartLeft, "|deep|.|object|.|property", DEFAULT_SEPARATORS);
        stops(EndRight, "console|.log|(err|)|", DEFAULT_SEPARATORS);
        stops(StartRight, "console|.|log|(|err|)|", DEFAULT_SEPARATORS);
        stops(EndLeft, "|   fn|(|arg|)|   ", DEFAULT_SEPARATORS);
        stops(
            EndRight,
            "   /*| text| a|+=| 3| +5|-3| +| 7| */|  |",
            DEFAULT_SEPARATORS,
        );
        stops(
            Left,
            "|   |/* |text |a|+= |3 |+|5-|3 |+ |7 |*/  ",
            DEFAULT_SEPARATORS,
        );
        // From inside a run the remaining single separator isn't a full word.
        assert_eq!(Left.at("a::b", 2, ":", false), 1);
        assert_eq!(EndRight.at("a::b", 2, ":", false), 3);
    }

    #[test]
    fn multiple_carets_disable_fast_left_only() {
        assert_eq!(Left.at("a.b", 2, ".", false), 0);
        assert_eq!(Left.at("a.b", 2, ".", true), 1);
        assert_eq!(EndRight.at("a.b", 1, ".", true), 3);
        assert_eq!(StartLeft.at("a.b", 2, ".", false), 1);
    }

    #[test]
    fn crosses_only_one_line_break_and_keeps_first_word_start() {
        stops(
            StartRight,
            "Hello |World|\r\n|Hei |mailman|\n|\r\n  |last|",
            DEFAULT_SEPARATORS,
        );
        stops(EndRight, "\tMy| Line🐶|  |\r\n|\nnext|", DEFAULT_SEPARATORS);
        stops(Left, "|\t|My |Line🐶  \r\n|\n|next", DEFAULT_SEPARATORS);
        stops(EndLeft, "|A| B\r\n|C", DEFAULT_SEPARATORS);
        stops(EndLeft, "|A| B|  \n|C", DEFAULT_SEPARATORS);
        stops(EndRight, "a|\rb|\r|", DEFAULT_SEPARATORS);
    }

    #[test]
    fn accessibility_uses_default_separators_and_skips_symbol_runs() {
        stops(
            AccessibilityRight,
            "   /* |Just |text |a+= |3 +|5-|3 + |7 */  |\n|a_b|",
            "_",
        );
        stops(
            AccessibilityLeft,
            "|   /* |Just |text |a+= |3 +|5-|3 + |7 */  \n|a_b",
            "_",
        );
    }

    #[test]
    fn custom_separators_and_unicode() {
        stops(StartRight, "a|_|b.c|", "_");
        stops(EndRight, "a.b|\tx+y|", "");
        stops(EndRight, "A|·文字| 🐶e\u{301}\u{a0}y|", "· \t");
        stops(Left, "|A·|文字 |🐶e\u{301}\u{a0}y", "· \t");
        stops(EndRight, "one|🐶|two|", "🐶");
        assert_eq!(Left.at("水滴", usize::MAX, "", false), 0);
        assert_eq!(EndRight.at("水滴", 1, "", false), "水滴".len());
    }

    #[test]
    fn part_navigation_honors_case_acronyms_digits_and_directional_joiners() {
        stops(
            PartLeft,
            "|this|Is|A|Camel|Case|  |foo___|bar| |HTTP|Server2|Id",
            DEFAULT_SEPARATORS,
        );
        stops(
            PartRight,
            "this|Is|A|Camel|Case|  |foo|___bar| |HTTP|Server2|Id|",
            DEFAULT_SEPARATORS,
        );
        stops(PartLeft, "|var-|XYZ|Example| |f--|bar| |猫_|水", "");
        stops(PartRight, "var|-XYZ|Example| |f|--bar| |猫|_水|", "");
        stops(PartRight, "a|-|b| |+=|  |C|\r\n|D|", DEFAULT_SEPARATORS);
        stops(PartLeft, "|a|-|b| |+=|  |C|\r\n|D", DEFAULT_SEPARATORS);
    }
}
