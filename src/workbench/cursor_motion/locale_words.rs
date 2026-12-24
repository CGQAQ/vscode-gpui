//! Word commands in lines whose words a segmenter found, for languages that
//! write without spaces. The text between two such words has the usual ones.
//! All offsets are bytes, those of `Segments` from the start of their line.
use super::words::{Kind, Word, classify, part};
use std::{collections::HashMap, ops::Range, rc::Rc};

/// The known lines with their words.
#[derive(Default)]
pub(in crate::workbench) struct Segments(pub HashMap<String, Rc<[Range<usize>]>>);

/// What separates words: some letters, and the words of a language.
#[derive(Clone, Copy, Default)]
pub(in crate::workbench) struct Rules<'a> {
    pub separators: &'a str,
    pub segments: Option<&'a Segments>,
}

impl<'a> Rules<'a> {
    pub(in crate::workbench) fn line(self, text: &'a str, at: usize) -> Option<Line<'a>> {
        let span = span(text, at);
        let words = self.segments?.0.get(&text[span.clone()]);
        Some(Line {
            text: &text[span.clone()],
            start: span.start,
            words: words.map_or(&[], |words| words),
            separators: self.separators,
        })
    }
}

/// The line around an offset, without its end.
pub(in crate::workbench) fn span(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    start..end - usize::from(end > at && text[..end].ends_with('\r'))
}

pub(in crate::workbench) struct Line<'a> {
    text: &'a str,
    start: usize,
    words: &'a [Range<usize>],
    separators: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Found {
    pub range: Range<usize>,
    separator: bool,
    /// What comes after it in the direction of the search.
    next: Kind,
}

impl Line<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn found(&self, range: Range<usize>, kind: Kind, next: Kind) -> Option<Found> {
        Some(Found {
            range: self.start + range.start..self.start + range.end,
            separator: kind == Kind::Separator,
            next,
        })
    }

    /// Whether a letter ends a run of another kind.
    fn ends(run: Kind, letter: Kind) -> bool {
        letter == Kind::Space || letter != run
    }

    fn end_of(&self, run: Kind, from: usize) -> usize {
        let word = self.words.iter().find(|word| word.start >= from);
        let mut letters = self.text[from..].char_indices();
        let end = letters.find(|(ix, c)| {
            word.is_some_and(|word| word.end == from + ix)
                || Self::ends(run, classify(*c, self.separators))
        });
        end.map_or(self.text.len(), |(ix, _)| from + ix)
    }

    fn start_of(&self, run: Kind, to: usize) -> usize {
        let word = self.words.iter().rfind(|word| word.start < to);
        for (ix, c) in self.text[..to].char_indices().rev() {
            if word.is_some_and(|word| word.start == ix) {
                return ix;
            }
            if Self::ends(run, classify(c, self.separators)) {
                return ix + c.len_utf8();
            }
        }
        0
    }

    /// The word that starts before an offset of the text.
    pub(in crate::workbench) fn before(&self, at: usize) -> Option<Found> {
        let at = at - self.start;
        let word = self.words.iter().rfind(|word| word.start < at);
        let mut run = None;
        for (ix, c) in self.text[..at].char_indices().rev() {
            let kind = classify(c, self.separators);
            if let Some(word) = word.filter(|word| word.start == ix) {
                return self.found(word.clone(), Kind::Regular, kind);
            }
            match run {
                Some(run) if Self::ends(run, kind) => {
                    let start = ix + c.len_utf8();
                    return self.found(start..self.end_of(run, start), run, kind);
                }
                None if kind == Kind::Space => {}
                _ => run = Some(kind),
            }
        }
        let run = run?;
        self.found(0..self.end_of(run, 0), run, Kind::Space)
    }

    /// The word that ends after an offset of the text.
    pub(in crate::workbench) fn after(&self, at: usize) -> Option<Found> {
        let at = at - self.start;
        let word = self.words.iter().find(|word| word.start >= at);
        let mut run = None;
        for (ix, c) in self.text[at..].char_indices() {
            let (ix, kind) = (at + ix, classify(c, self.separators));
            if let Some(word) = word.filter(|word| word.start == ix) {
                return self.found(word.clone(), Kind::Regular, kind);
            }
            match run {
                Some(run) if Self::ends(run, kind) => {
                    return self.found(self.start_of(run, ix)..ix, run, kind);
                }
                None if kind == Kind::Space => {}
                _ => run = Some(kind),
            }
        }
        let (run, end) = (run?, self.text.len());
        self.found(self.start_of(run, end)..end, run, Kind::Space)
    }
}

fn left(word: Word, text: &str, at: usize, rules: Rules, several: bool) -> Option<usize> {
    let mut line = rules.line(text, at)?;
    let mut at = at;
    if at == line.start && at > 0 {
        at = span(text, at - 1).end;
        line = rules.line(text, at)?;
    }
    let mut found = line.before(at);
    Some(match word {
        Word::EndLeft => {
            if let Some(word) = found.as_ref().filter(|word| at <= word.range.end) {
                found = line.before(word.range.start);
            }
            found.map_or(line.start, |word| word.range.end)
        }
        Word::AccessibilityLeft => {
            while let Some(word) = found.as_ref().filter(|word| word.separator) {
                found = line.before(word.range.start);
            }
            found.map_or(line.start, |word| word.range.start)
        }
        _ => {
            let single = found.as_ref().filter(|word| {
                let letters = &text[word.range.clone()];
                word.separator && word.next == Kind::Regular && letters.encode_utf16().count() == 1
            });
            if let Some(word) = single.filter(|_| word == Word::Left && !several) {
                found = line.before(word.range.start);
            }
            found.map_or(line.start, |word| word.range.start)
        }
    })
}

fn right(word: Word, text: &str, at: usize, rules: Rules) -> Option<usize> {
    let mut line = rules.line(text, at)?;
    let mut at = at;
    let crossed = at == line.end() && at < text.len();
    if crossed {
        at += 1 + usize::from(text[at..].starts_with("\r\n"));
        line = rules.line(text, at)?;
    }
    let mut found = line.after(at);
    Some(match word {
        Word::EndRight => {
            let single = found.as_ref().filter(|word| {
                let letters = &text[word.range.clone()];
                word.separator && word.next == Kind::Regular && letters.encode_utf16().count() == 1
            });
            if let Some(word) = single {
                found = line.after(word.range.end);
            }
            found.map_or(line.end(), |word| word.range.end)
        }
        Word::AccessibilityRight => {
            let passed = |word: &&Found| word.separator || !crossed && word.range.start <= at;
            while let Some(word) = found.as_ref().filter(passed) {
                found = line.after(word.range.end);
            }
            found.map_or(line.end(), |word| word.range.start)
        }
        _ => {
            let inside = |word: &&Found| !crossed && word.range.start <= at;
            if let Some(word) = found.as_ref().filter(inside) {
                found = line.after(word.range.end);
            }
            found.map_or(line.end(), |word| word.range.start)
        }
    })
}

/// Where a word command goes. None without known words.
pub(super) fn go(word: Word, text: &str, at: usize, rules: Rules, several: bool) -> Option<usize> {
    let line = span(text, at);
    Some(match word {
        Word::PartLeft => {
            let near = if at == line.start {
                at.checked_sub(1).map_or(0, |at| span(text, at).end)
            } else {
                part(text, at, line.start)
            };
            let start = left(Word::StartLeft, text, at, rules, several)?;
            near.max(start)
                .max(left(Word::EndLeft, text, at, rules, several)?)
        }
        Word::PartRight => {
            let near = if at == line.end {
                (at + 1 + usize::from(text[at..].starts_with("\r\n"))).min(text.len())
            } else {
                part(text, at, line.end)
            };
            let start = right(Word::StartRight, text, at, rules)?;
            near.min(start).min(right(Word::EndRight, text, at, rules)?)
        }
        word if word.right() => right(word, text, at, rules)?,
        word => left(word, text, at, rules, several)?,
    })
}

#[cfg(test)]
mod tests {
    use super::{super::words::DEFAULT_SEPARATORS, *};

    /// Marks every stop. A dot in `words` is where one word ends and the
    /// next begins, as the segmenter says.
    fn stops(word: Word, marked: &str, lines: &[&str]) {
        let mut segments = Segments::default();
        for line in lines {
            let mut words = Vec::new();
            let mut at = 0;
            for word in line.split('·') {
                let end = at + word.len();
                if word.chars().any(char::is_alphanumeric) {
                    words.push(at..end);
                }
                at = end;
            }
            segments.0.insert(line.replace('·', ""), words.into());
        }
        let rules = Rules {
            separators: DEFAULT_SEPARATORS,
            segments: Some(&segments),
        };
        let text = marked.replace('|', "");
        let mut expected: Vec<usize> = (marked.match_indices('|').enumerate())
            .map(|(before, (at, _))| at - before)
            .collect();
        if !word.right() {
            expected.reverse();
        }
        let mut at = if word.right() { 0 } else { text.len() };
        for next in expected {
            assert_eq!(
                go(word, &text, at, rules, false),
                Some(next),
                "{word:?} at {at}: {marked}"
            );
            at = next;
        }
        assert_eq!(
            go(word, &text, at, rules, false),
            Some(at),
            "{word:?}: {marked}"
        );
    }

    // All of these are what the code of VS Code answers.
    #[test]
    fn words_without_spaces_have_stops() {
        let line = "/·*· ·これ·は·テスト·です· ·/·*";
        stops(Word::Left, "|/* |これ|は|テスト|です |/*", &[line]);
        let line = "/·*· ·これ·は·テスト·です·/·*";
        stops(Word::EndRight, "/*| これ|は|テスト|です|/*|", &[line]);
        let lines = ["私·は·行き·たい·です", "はい"];
        stops(Word::StartRight, "私|は|行き|たい|です|\n|はい|", &lines);
        let lines = ["私·は·行き·たい·です·。", "はい"];
        stops(Word::EndLeft, "|私|は|行き|たい|です|。\n|はい", &lines);
        stops(
            Word::AccessibilityRight,
            "私|は|行き|たい|です。|\n|はい|",
            &lines,
        );
        stops(Word::PartLeft, "|私|は|行き|たい|です|。|\n|はい", &lines);
    }

    #[test]
    fn other_text_has_the_usual_words() {
        let lines = ["foo· · ·(·bar·)", "x_1"];
        stops(Word::EndRight, "foo|  (bar|)|\nx_1|", &lines);
        stops(Word::StartLeft, "|foo  |(|bar|)\n|x_1", &lines);
        // Separators also divide what is one word for the segmenter.
        stops(Word::Left, "|a.|b |c", &["a.b· ·c"]);
        stops(Word::PartRight, "one|Two|.|x|", &["oneTwo.x"]);
    }
}
