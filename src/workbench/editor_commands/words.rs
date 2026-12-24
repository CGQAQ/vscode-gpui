//! Word deletion works on whole runs of one character class on the caret's
//! line, unlike word movement, which also joins some punctuation to a word.
use crate::workbench::cursor_motion::{
    locale_words::Rules,
    words::{Kind, classify},
};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Deletion {
    // Prefer deleting two or more adjacent spaces over the word beyond them.
    Left { start: bool, blanks: bool },
    Right { start: bool, blanks: bool },
    Inside { only_word: bool },
    Part { right: bool },
}

impl Deletion {
    pub(super) fn parse(id: &str) -> Option<Self> {
        let left = |start, blanks| Self::Left { start, blanks };
        let right = |start, blanks| Self::Right { start, blanks };
        Some(match id {
            "deleteWordLeft" => left(true, true),
            "deleteWordStartLeft" => left(true, false),
            "deleteWordEndLeft" => left(false, false),
            "deleteWordRight" => right(false, true),
            "deleteWordStartRight" => right(true, false),
            "deleteWordEndRight" => right(false, false),
            "deleteInsideWord" => Self::Inside { only_word: false },
            "deleteWordPartLeft" => Self::Part { right: false },
            "deleteWordPartRight" => Self::Part { right: true },
            _ => return None,
        })
    }

    /// Whether this also takes the other half of a pair, as Backspace does.
    pub(super) fn is_word_left(self) -> bool {
        matches!(self, Self::Left { .. })
    }

    /// The text an empty caret at `at` deletes. May be empty at either end
    /// of the document.
    pub(super) fn range(self, text: &str, at: usize, rules: Rules) -> Range<usize> {
        let line = Line::new(text, at, rules);
        match self {
            Self::Left { start, blanks } => line.left(start, blanks),
            Self::Right { start, blanks } => line.right(start, blanks),
            Self::Inside { only_word } => line.inside(only_word),
            Self::Part { right } => {
                use crate::workbench::cursor_motion::words::Word;
                let word = if right {
                    Word::PartRight
                } else {
                    Word::PartLeft
                };
                let to = word.among(text, at, rules, false);
                at.min(to)..at.max(to)
            }
        }
    }
}

struct Line<'a> {
    text: &'a str,
    span: Range<usize>,
    at: usize,
    rules: Rules<'a>,
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

impl<'a> Line<'a> {
    fn new(text: &'a str, at: usize, rules: Rules<'a>) -> Self {
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        Self {
            text,
            span: start..end,
            at,
            rules,
        }
    }

    fn same(&self, kind: Kind) -> impl Fn(char) -> bool + '_ {
        move |c| classify(c, self.rules.separators) == kind
    }

    /// The run that ends before `at` or contains it.
    fn before(&self, at: usize) -> Option<Range<usize>> {
        if let Some(line) = self.rules.line(self.text, at) {
            return line.before(at).map(|word| word.range);
        }
        let head = self.text[self.span.start..at].trim_end_matches(blank);
        let kind = classify(head.chars().next_back()?, self.rules.separators);
        let start = self.span.start + head.trim_end_matches(self.same(kind)).len();
        let end = self.span.start + head.len();
        let rest = &self.text[end..self.span.end];
        Some(start..self.span.end - rest.trim_start_matches(self.same(kind)).len())
    }

    /// The run that starts after `at` or contains it.
    fn after(&self, at: usize) -> Option<Range<usize>> {
        if let Some(line) = self.rules.line(self.text, at) {
            return line.after(at).map(|word| word.range);
        }
        let tail = self.text[at..self.span.end].trim_start_matches(blank);
        let kind = classify(tail.chars().next()?, self.rules.separators);
        let start = self.span.end - tail.len();
        let end = self.span.end - tail.trim_start_matches(self.same(kind)).len();
        let head = &self.text[self.span.start..start];
        Some(self.span.start + head.trim_end_matches(self.same(kind)).len()..end)
    }

    fn left(&self, start: bool, blanks: bool) -> Range<usize> {
        let at = self.at;
        let head = &self.text[self.span.start..at];
        let spaces = head.len() - head.trim_end_matches(blank).len();
        if blanks && spaces > 1 {
            return at - spaces..at;
        }
        let mut word = self.before(at);
        if !start && let Some(run) = &word {
            // Column of the caret at or inside the run's end.
            if at <= run.end {
                word = self.before(run.start);
            }
        }
        let to = match word {
            Some(run) if start => run.start,
            Some(run) => run.end,
            None if at > self.span.start => self.span.start,
            None => at.saturating_sub(1),
        };
        to.min(at)..to.max(at)
    }

    fn right(&self, start: bool, blanks: bool) -> Range<usize> {
        let at = self.at;
        let tail = &self.text[at..self.span.end];
        let spaces = tail.len() - tail.trim_start_matches(blank).len();
        if blanks && spaces > 0 {
            return at..at + spaces;
        }
        let mut word = self.after(at);
        if start
            && let Some(run) = &word
            && at >= run.start
        {
            word = self.after(run.end);
        }
        let to = match word {
            Some(run) if start => run.start,
            Some(run) => run.end,
            None if at < self.span.end || at == self.text.len() => self.span.end,
            None => {
                let next = Line::new(self.text, at + 1, self.rules);
                next.after(at + 1).map_or(next.span.end, |run| run.start)
            }
        };
        at.min(to)..at.max(to)
    }

    fn inside(&self, only_word: bool) -> Range<usize> {
        let (at, span) = (self.at, self.span.clone());
        let line = &self.text[span.clone()];
        if line.is_empty() {
            return if span.start > 0 {
                span.start - 1..span.start
            } else {
                0..1.min(self.text.len())
            };
        }
        // Between two spaces, delete the whole gap. At either end of the line
        // the nearest character stands in for the missing neighbour.
        let left = self.text[span.start..at].chars().next_back();
        let right = self.text[at..span.end].chars().next();
        if left.or(line.chars().next()).is_some_and(blank)
            && right.or(line.chars().next_back()).is_some_and(blank)
        {
            let head = self.text[span.start..at].trim_end_matches(blank).len();
            let tail = self.text[at..span.end].trim_start_matches(blank).len();
            return span.start + head..span.end - tail;
        }
        let touches = |run: &Range<usize>| run.start <= at && at <= run.end;
        let word = |run: Range<usize>| {
            if only_word {
                return run;
            }
            let tail = &self.text[run.end..span.end];
            let after = tail.len() - tail.trim_start_matches(blank).len();
            if after > 0 {
                return run.start..run.end + after;
            }
            let head = self.text[span.start..run.start].trim_end_matches(blank);
            span.start + head.len()..run.end
        };
        let (before, after) = (self.before(at), self.after(at));
        let range = match (before, after) {
            (Some(run), _) if touches(&run) => word(run),
            (_, Some(run)) if touches(&run) => word(run),
            (Some(left), Some(right)) => left.end..right.start,
            (Some(run), None) | (None, Some(run)) => run,
            (None, None) => span,
        };
        range.start.min(at)..range.end.max(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::cursor_motion::words::DEFAULT_SEPARATORS;

    const USUAL: Rules = Rules {
        separators: DEFAULT_SEPARATORS,
        segments: None,
    };

    // `|` marks the caret and `[ ]` in the expectation marks the deletion.
    #[track_caller]
    fn check(id: &str, marked: &str, expected: &str) {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let range = Deletion::parse(id).unwrap().range(&text, at, USUAL);
        let shown = format!(
            "{}[{}]{}",
            &text[..range.start],
            &text[range.clone()],
            &text[range.end..]
        );
        assert_eq!(shown, expected, "{id}");
    }

    #[test]
    fn left_deletion_follows_word_starts_ends_and_wide_gaps() {
        check("deleteWordLeft", "one two|", "one [two]");
        check("deleteWordLeft", "one t|wo", "one [t]wo");
        check("deleteWordLeft", "one |two", "[one ]two");
        check("deleteWordLeft", "one   |two", "one[   ]two");
        check("deleteWordLeft", "  |two", "[  ]two");
        check("deleteWordStartLeft", "one   |two", "[one   ]two");
        check("deleteWordEndLeft", "one   |two", "one[   ]two");
        check("deleteWordEndLeft", "one two|", "one[ two]");
        check("deleteWordEndLeft", "one|", "[one]");
        check("deleteWordLeft", "a.b++|", "a.b[++]");
        check("deleteWordLeft", "one\n|two", "one[\n]two");
        check("deleteWordLeft", "one\n  |two", "one\n[  ]two");
        check("deleteWordLeft", "|one", "[]one");
        check("deleteWordLeft", "變數😀|", "[變數😀]");
    }

    #[test]
    fn right_deletion_joins_lines_up_to_the_next_word() {
        check("deleteWordRight", "|one two", "[one] two");
        check("deleteWordRight", "o|ne two", "o[ne] two");
        check("deleteWordRight", "one| two", "one[ ]two");
        check("deleteWordStartRight", "one| two", "one[ ]two");
        check("deleteWordStartRight", "|one two", "[one ]two");
        check("deleteWordEndRight", "one| two", "one[ two]");
        check("deleteWordRight", "one|\n  two", "one[\n  ]two");
        check("deleteWordStartRight", "one|\n  two", "one[\n  ]two");
        check("deleteWordRight", "one|\n  \ntwo", "one[\n  ]\ntwo");
        check("deleteWordStartRight", "a|b  ", "a[b  ]");
        check("deleteWordRight", "one|", "one[]");
        check("deleteWordEndRight", "x|++ y", "x[++] y");
    }

    #[test]
    fn inside_word_takes_one_adjacent_gap() {
        check("deleteInsideWord", "one t|wo six", "one [two ]six");
        check("deleteInsideWord", "one two|", "one[ two]");
        check("deleteInsideWord", "one  |  two", "one[    ]two");
        check("deleteInsideWord", "one| (two)", "[one ](two)");
        check("deleteInsideWord", "one  |", "one[  ]");
        check("deleteInsideWord", "one\n|\ntwo", "one[\n]\ntwo");
        check("deleteInsideWord", "|\ntwo", "[\n]two");
        check("deleteInsideWord", "|", "[]");
        let only = Deletion::Inside { only_word: true };
        assert_eq!(only.range("one two six", 5, USUAL), 4..7);
    }

    // Expected stops from Code OSS 1.150 wordOperations.test.ts and
    // wordPartOperations.test.ts. Repeat until one side is gone.
    #[track_caller]
    fn stops(id: &str, right: bool, expected: &str) {
        let full = expected.replace('|', "");
        let mut text = full.clone();
        let mut marks = vec![];
        for _ in 0..200 {
            let at = if right { 0 } else { text.len() };
            let range = Deletion::parse(id).unwrap().range(&text, at, USUAL);
            text.replace_range(range, "");
            marks.push(if right {
                full.len() - text.len()
            } else {
                text.len()
            });
            if text.is_empty() {
                break;
            }
        }
        marks.sort_unstable();
        marks.dedup();
        let mut actual = full;
        for at in marks.into_iter().rev() {
            actual.insert(at, '|');
        }
        assert_eq!(actual, expected, "{id}");
    }

    #[test]
    fn repeated_deletions_match_code_oss() {
        stops(
            "deleteWordLeft",
            false,
            "|   |/* |Just |some |text |a|+= |3 |+|5 |*/|  ",
        );
        stops(
            "deleteWordStartLeft",
            false,
            "|   |/* |Just |some |text |a|+= |3 |+|5 |*/  ",
        );
        stops(
            "deleteWordEndLeft",
            false,
            "|   /*| Just| some| text| a|+=| 3| +|5| */|  ",
        );
        stops(
            "deleteWordRight",
            true,
            "   |/*| |Just| |some| |text| |a|+=| |3| |+|5|-|3| |*/|  |",
        );
        stops(
            "deleteWordStartRight",
            true,
            "   |/* |Just |some |text |a|+= |3 |+|5|-|3 |*/  |",
        );
        stops(
            "deleteWordEndRight",
            true,
            "   /*| Just| some| text| a|+=| 3| +|5|-|3| */|  |",
        );
        stops(
            "deleteWordPartLeft",
            false,
            "|   |/*| |Just| |some| |text| |a|+=| |3| |+|5|-|3| |*/|  |this|Is|A|Camel|Case|Var|  |this_|is_|a_|snake_|case_|var| |THIS_|IS_|CAPS_|SNAKE| |this_|IS|Mixed|Use",
        );
        stops(
            "deleteWordPartRight",
            true,
            "   |/*| |Just| |some| |text| |a|+=| |3| |+|5|-|3| |*/|  |this|Is|A|Camel|Case|Var|  |this|_is|_a|_snake|_case|_var| |THIS|_IS|_CAPS|_SNAKE| |this|_IS|Mixed|Use|",
        );
        for (id, only, start, steps) in [
            (5, false, "Just  some text.", vec!["Justsome text."]),
            (
                5,
                false,
                "Just     \"some text.",
                vec![
                    "Just\"some text.",
                    "\"some text.",
                    "some text.",
                    "text.",
                    ".",
                    "",
                    "",
                ],
            ),
            (
                6,
                false,
                "x=3+4+5+6",
                vec!["x=3+45+6", "x=3++6", "x=36", "x=", "x", "", ""],
            ),
            (
                6,
                false,
                "This is interesting",
                vec!["This interesting", "This", "", ""],
            ),
            (
                6,
                false,
                "This  is  interesting",
                vec!["This  interesting", "This", "", ""],
            ),
            (8, true, "hello world", vec!["hello "]),
            (6, true, "This is interesting", vec!["This  interesting"]),
        ] {
            let (mut at, mut text) = (id, start.to_owned());
            for step in steps {
                let range = Deletion::Inside { only_word: only }.range(&text, at, USUAL);
                at = range.start;
                text.replace_range(range, "");
                assert_eq!(text, step, "{start}");
            }
        }
    }

    #[test]
    fn word_parts_stop_at_case_changes_and_joiners() {
        check("deleteWordPartLeft", "camelCase|", "camel[Case]");
        check("deleteWordPartRight", "|camelCase", "[camel]Case");
        check("deleteWordPartRight", "snake|_case", "snake[_case]");
        check("deleteWordPartLeft", "one\n|two", "one[\n]two");
    }
}
