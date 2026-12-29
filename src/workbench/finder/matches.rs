//! Looks for a text or a regular expression in a document. Which matches there
//! are and which one comes next is the same as in Code OSS.
use crate::pattern::Pattern;
use crate::workbench::locale::say;
use serde::{Deserialize, Serialize};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// The find box counts and marks this many. Its commands also reach the rest.
pub const MOST: usize = 19_999;
/// A costly pattern must not hold up the window for longer.
const LONGEST: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub keep_case: bool,
}

/// A match and what its groups hold.
pub type Groups = Vec<Option<Range<usize>>>;

enum Engine {
    Text(String),
    Regex(regex::Regex),
    /// Slower, but it can look around and refer to earlier groups.
    Script(Pattern),
}

/// How the search of a part ended.
#[derive(PartialEq)]
enum End {
    Done,
    /// Nobody wants more matches.
    Enough,
    /// The pattern took too long.
    Slow,
}

pub struct Matcher {
    engine: Engine,
    /// Without a line break in the pattern, `\s` or `[^a]` stay in one line.
    by_line: bool,
    /// The characters between words, if only whole words count.
    separators: Option<String>,
}

impl Matcher {
    /// None if the regular expression is not valid.
    pub fn new(text: &str, options: Options, separators: &str) -> Option<Self> {
        let build = |source: &str| {
            let mut regex = regex::RegexBuilder::new(source);
            regex.case_insensitive(!options.case).multi_line(true);
            regex.size_limit(64 << 20).build().ok()
        };
        let engine = if options.regex {
            let script = || {
                let flags = if options.case { "mu" } else { "imu" };
                Pattern::new(text, flags).map(Engine::Script)
            };
            let regex = translated(text).and_then(|source| build(&source));
            regex.map(Engine::Regex).or_else(script)?
        } else if options.case {
            Engine::Text(text.to_owned())
        } else {
            Engine::Regex(build(&regex::escape(text))?)
        };
        Some(Self {
            engine,
            by_line: options.regex && !spans_lines(text),
            separators: options.word.then(|| separators.to_owned()),
        })
    }

    fn accepts(&self, part: &str, hit: &Range<usize>) -> bool {
        let Some(separators) = &self.separators else {
            return true;
        };
        let separates = |c: char| matches!(c, ' ' | '\t') || separators.contains(c);
        let found = &part[hit.clone()];
        // A line break is only the end of a word if it is next to the match.
        let ends = |outer: Option<char>, inner: Option<char>| {
            outer.is_none_or(|c| matches!(c, '\n' | '\r') || separates(c))
                || inner.is_some_and(separates)
        };
        let (before, after) = (&part[..hit.start], &part[hit.end..]);
        ends(before.chars().next_back(), found.chars().next())
            && ends(after.chars().next(), found.chars().next_back())
    }

    /// Go through the matches of one part of a text.
    fn scan(
        &self,
        part: &str,
        with_groups: bool,
        started: Instant,
        visit: &mut dyn FnMut(Groups) -> bool,
    ) -> End {
        let script = match &self.engine {
            Engine::Script(pattern) => Some(pattern.matches(part)),
            _ => None,
        };
        let find = |from: usize| match &self.engine {
            Engine::Text(text) => {
                let start = from + part[from..].find(text)?;
                Some(vec![Some(start..start + text.len())])
            }
            Engine::Regex(regex) if with_groups => {
                let found = regex.captures_at(part, from)?;
                let groups = found.iter().map(|group| group.map(|group| group.range()));
                Some(groups.collect())
            }
            Engine::Regex(regex) => Some(vec![Some(regex.find_at(part, from)?.range())]),
            Engine::Script(_) => script.as_ref()?.at(from),
        };
        let mut from = 0;
        let mut last: Option<Range<usize>> = None;
        while last.as_ref().is_none_or(|last| last.end < part.len())
            && let Some(groups) = find(from)
            && let Some(hit) = groups[0].clone()
        {
            from = hit.end;
            if last.as_ref() == Some(&hit) {
                if !hit.is_empty() {
                    break;
                }
                // An empty match would be found again and again.
                let Some(next) = part[from..].chars().next() else {
                    break;
                };
                from += next.len_utf8();
                continue;
            }
            if self.accepts(part, &hit) && !visit(groups) {
                return End::Enough;
            }
            if script.is_some() && started.elapsed() > LONGEST {
                return End::Slow;
            }
            last = Some(hit);
        }
        match script {
            Some(script) if script.gave_up() => End::Slow,
            _ => End::Done,
        }
    }

    fn parts<'t>(&self, text: &'t str, scope: Range<usize>) -> Parts<'t> {
        Parts {
            text,
            rest: Some(scope),
            by_line: self.by_line,
        }
    }

    /// Returns whether nothing was left out because it took too long.
    fn visit(
        &self,
        text: &str,
        scopes: &[Range<usize>],
        with_groups: bool,
        mut visit: impl FnMut(Groups) -> bool,
    ) -> bool {
        let started = Instant::now();
        let mut is_whole = true;
        for scope in scopes {
            for (index, part) in self.parts(text, scope.clone()).enumerate() {
                let start = part.start;
                let mut found = |groups: Groups| {
                    let place = |range: Range<usize>| range.start + start..range.end + start;
                    visit(groups.into_iter().map(|group| group.map(place)).collect())
                };
                match self.scan(&text[part], with_groups, started, &mut found) {
                    End::Done => {}
                    End::Enough => return is_whole,
                    End::Slow => is_whole = false,
                }
                if index % 16 == 0 && started.elapsed() > LONGEST {
                    return false;
                }
            }
        }
        is_whole
    }

    /// Up to so many matches, in the order of the text.
    pub fn find(&self, text: &str, scopes: &[Range<usize>], most: usize) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        self.visit(text, scopes, false, |groups| {
            found.extend(groups.into_iter().next().flatten());
            found.len() < most
        });
        found
    }

    /// Every match with its groups. None if that takes too long.
    pub fn groups(&self, text: &str, scopes: &[Range<usize>]) -> Option<Vec<Groups>> {
        let mut found = Vec::new();
        let is_whole = self.visit(text, scopes, true, |groups| {
            found.push(groups);
            true
        });
        is_whole.then_some(found)
    }

    /// The groups of a match that is known already.
    pub fn groups_of(
        &self,
        text: &str,
        scopes: &[Range<usize>],
        hit: &Range<usize>,
    ) -> Option<Groups> {
        let holds = |part: &Range<usize>| part.start <= hit.start && hit.end <= part.end;
        let scope = scopes.iter().find(|scope| holds(scope))?;
        let line = match self.by_line {
            true => line(text, hit.start),
            false => scope.clone(),
        };
        let part = scope.start.max(line.start)..scope.end.min(line.end);
        let mut found = None;
        self.visit(text, &[part], true, |groups| {
            if groups[0].as_ref() == Some(hit) {
                found = Some(groups);
            }
            found.is_none()
        });
        found
    }
}

/// The lines of a part of a text, or that part in one piece.
struct Parts<'t> {
    text: &'t str,
    rest: Option<Range<usize>>,
    by_line: bool,
}

impl Iterator for Parts<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self.rest.take()?;
        if !self.by_line {
            return Some(rest);
        }
        let Some(length) = self.text[rest.clone()].find('\n') else {
            return Some(rest);
        };
        self.rest = Some(rest.start + length + 1..rest.end);
        Some(rest.start..rest.start + length)
    }
}

fn spans_lines(pattern: &str) -> bool {
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\\' && matches!(chars.next(), Some('n' | 'r' | 'W')) {
            return true;
        }
    }
    false
}

/// Write a JavaScript pattern for the faster matcher, or nothing if that one
/// lacks something or reads it in another way.
fn translated(pattern: &str) -> Option<String> {
    let mut result = String::with_capacity(pattern.len() + 16);
    let mut rest = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(c) = rest.next() {
        match c {
            '\\' => match rest.next()? {
                'd' => result.push_str("[0-9]"),
                'D' => result.push_str("[^0-9]"),
                'w' => result.push_str("[0-9A-Za-z_]"),
                'W' => result.push_str("[^0-9A-Za-z_]"),
                'b' if !in_class => result.push_str(r"(?-u:\b)"),
                'x' if rest.peek() == Some(&'{') => return None,
                c @ ('s' | 'S' | 'n' | 'r' | 't' | 'v' | 'f' | 'x' | 'u' | 'p' | 'P') => {
                    result.extend(['\\', c]);
                }
                c if c.is_ascii_punctuation() && !matches!(c, '<' | '>') => {
                    result.extend(['\\', c]);
                }
                _ => return None,
            },
            '(' if !in_class && rest.peek() == Some(&'?') => {
                rest.next();
                result.push_str("(?");
                match rest.next()? {
                    ':' => result.push(':'),
                    '<' if !matches!(rest.peek(), Some('=' | '!')) => result.push('<'),
                    _ => return None,
                }
            }
            '[' if in_class => result.push_str(r"\["),
            '[' => {
                in_class = true;
                result.push('[');
                if rest.next_if_eq(&'^').is_some() {
                    result.push('^');
                }
                if rest.peek() == Some(&']') {
                    return None;
                }
            }
            ']' if in_class => {
                in_class = false;
                result.push(']');
            }
            '&' | '~' if in_class => result.extend(['\\', c]),
            '-' if in_class && rest.peek() == Some(&'-') => return None,
            '+' | '*' | '?' | '}' if !in_class && matches!(rest.peek(), Some('+' | '*')) => {
                return None;
            }
            c => result.push(c),
        }
    }
    Some(result)
}

/// The line around a place, without its line break.
fn line(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |at| at + 1);
    let end = text[at..]
        .find('\n')
        .map_or(text.len(), |length| at + length);
    start..end
}

/// Selections to search in. One that ends in front of a line leaves it out.
pub fn scopes(text: &str, selections: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let trim = |range: Range<usize>| {
        let is_long = text[range.clone()].contains('\n');
        range.start..range.end - usize::from(is_long && text[..range.end].ends_with('\n'))
    };
    let mut scopes: Vec<_> = selections
        .map(trim)
        .filter(|range| !range.is_empty())
        .collect();
    scopes.sort_unstable_by_key(|range| range.start);
    scopes
}

/// A search in several lines covers all of each line.
pub fn widened(text: &str, scopes: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut wide: Vec<Range<usize>> = Vec::with_capacity(scopes.len());
    for scope in scopes {
        let scope = match text[scope.clone()].contains('\n') {
            false => scope.clone(),
            true => {
                let ends_above = usize::from(text[..scope.end].ends_with('\n'));
                line(text, scope.start).start..line(text, scope.end - ends_above).end
            }
        };
        match wide.last_mut() {
            Some(last) if last.end > scope.start => last.end = last.end.max(scope.end),
            _ => wide.push(scope),
        }
    }
    wide
}

/// The number of the match at the selection or of the last one before it, and
/// 0 in front of the first one.
pub fn number(found: &[Range<usize>], selection: &Range<usize>) -> usize {
    let at = found.partition_point(|hit| hit.end < selection.start);
    match found.get(at) {
        Some(hit) if hit.start <= selection.end => at + 1,
        _ => found.partition_point(|hit| hit.start < selection.start),
    }
}

/// How to go from one match to another.
#[derive(Clone, Copy)]
pub struct Steps<'a> {
    pub text: &'a str,
    pub found: &'a [Range<usize>],
    /// The number of the match that the widget shows.
    pub number: usize,
    /// The pattern asks for the start or the end of a line.
    pub by_line: bool,
    pub loops: bool,
}

/// The first match from a place on, or else the first one.
pub fn after(found: &[Range<usize>], at: usize) -> Option<&Range<usize>> {
    let next = found.partition_point(|hit| hit.start < at);
    found.get(next).or(found.first())
}

impl Steps<'_> {
    fn after(&self, at: usize) -> Option<&Range<usize>> {
        after(self.found, at)
    }

    fn before(&self, at: usize) -> Option<&Range<usize>> {
        let count = self.found.partition_point(|hit| hit.end <= at);
        let last = count.checked_sub(1).and_then(|at| self.found.get(at));
        last.or(self.found.last())
    }

    pub fn next(&self, at: usize) -> Option<Range<usize>> {
        if !self.loops && self.number >= self.found.len() {
            return self.before(at).cloned();
        }
        let hit = self.after(at)?;
        if !hit.is_empty() || hit.start != at {
            return Some(hit.clone());
        }
        // Do not stay at an empty match.
        let end = line(self.text, at).end;
        let next = match self.text[at..].chars().next() {
            Some(c) if at < end && !self.by_line => at + c.len_utf8(),
            _ if end < self.text.len() => end + 1,
            _ => 0,
        };
        self.after(next).cloned()
    }

    pub fn previous(&self, at: usize) -> Option<Range<usize>> {
        if !self.loops && self.number == 1 {
            return self.after(at).cloned();
        }
        let hit = self.before(at)?;
        if !hit.is_empty() || hit.start != at {
            return Some(hit.clone());
        }
        let start = line(self.text, at).start;
        let previous = match self.text[..at].chars().next_back() {
            Some(c) if at > start && !self.by_line => at - c.len_utf8(),
            _ if start > 0 => start - 1,
            _ => self.text.len(),
        };
        self.before(previous).cloned()
    }
}

/// How many matches there are, and which one is current.
pub fn label(number: usize, count: usize) -> String {
    let more = if count >= MOST { "+" } else { "" };
    match (number, count) {
        (_, 0) => say("No results").to_owned(),
        (0, _) => format!("? of {count}{more}"),
        _ => format!("{number} of {count}{more}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEPARATORS: &str = "`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?";
    const EXACT: Options = Options {
        case: true,
        word: false,
        regex: false,
        keep_case: false,
    };
    const ANY: Options = Options {
        case: false,
        ..EXACT
    };
    const WORD: Options = Options {
        word: true,
        ..EXACT
    };
    const REGEX: Options = Options {
        regex: true,
        ..EXACT
    };

    fn only(range: Range<usize>) -> Vec<Range<usize>> {
        std::iter::once(range).collect()
    }

    fn matcher(pattern: &str, options: Options) -> Matcher {
        Matcher::new(pattern, options, SEPARATORS).expect(pattern)
    }

    fn find(text: &str, pattern: &str, options: Options) -> Vec<Range<usize>> {
        matcher(pattern, options).find(text, &only(0..text.len()), usize::MAX)
    }

    fn texts<'t>(text: &'t str, pattern: &str, options: Options) -> Vec<&'t str> {
        let found = find(text, pattern, options).into_iter();
        found.map(|range| &text[range]).collect()
    }

    #[test]
    fn plain_text_is_found_by_case_and_word() {
        let text = "old Old bold old_ (old) É é a.b acb";
        assert_eq!(texts(text, "old", EXACT).len(), 4);
        assert_eq!(texts(text, "OLD", ANY).len(), 5);
        assert_eq!(find(text, "old", WORD), [0..3, 19..22]);
        assert_eq!(texts(text, "é", ANY), ["É", "é"]);
        assert_eq!(texts(text, "a.b", EXACT), ["a.b"]);
        assert_eq!(texts(text, "a.b", ANY), ["a.b"]);
        // A match that starts with a separator needs no edge there.
        assert_eq!(find("a(b) (b", "(b", WORD), [1..3, 5..7]);
        assert_eq!(find("äb b", "b", WORD), only(4..5));
        assert_eq!(find("aaa", "aa", EXACT), only(0..2));
        assert_eq!(find("a\nb a\nb", "a\nb", EXACT), [0..3, 4..7]);
    }

    #[test]
    fn regular_expressions_read_like_javascript() {
        assert_eq!(texts("a1 b22", r"\d+", REGEX), ["1", "22"]);
        // Letters and digits are those of ASCII.
        assert_eq!(texts("é1٣", r"\w", REGEX), ["1"]);
        assert_eq!(texts("éa", r"\ba", REGEX), ["a"]);
        assert_eq!(texts("a[b&&c", r"[[&]+", REGEX), ["[", "&&"]);
        assert_eq!(texts("foobar foobaz", r"foo(?=baz)", REGEX), ["foo"]);
        assert_eq!(texts("abab ab", r"(ab)\1", REGEX), ["abab"]);
        assert_eq!(texts("xy", r"(?<!x)y|x", REGEX), ["x"]);
        assert_eq!(texts("éx y", r"(?<=é)x|y", REGEX), ["x", "y"]);
        let any = Options {
            case: false,
            ..REGEX
        };
        assert_eq!(texts("Ab aB", "ab", any), ["Ab", "aB"]);
        for pattern in ["(", "[", "a**", r"\"] {
            assert!(
                Matcher::new(pattern, REGEX, SEPARATORS).is_none(),
                "{pattern}"
            );
        }
    }

    #[test]
    fn a_pattern_stays_in_one_line_unless_it_names_a_line_break() {
        let text = "a \n b\n\nc";
        assert_eq!(texts(text, r"\s+", REGEX), [" ", " "]);
        assert_eq!(texts(text, r"a\s\n\s", REGEX), ["a \n "]);
        assert_eq!(texts(text, r"[^x]+", REGEX), ["a ", " b", "c"]);
        assert_eq!(find(text, "^", REGEX), [0..0, 3..3, 6..6, 7..7]);
        assert_eq!(find(text, "$", REGEX), [2..2, 5..5, 6..6, 8..8]);
        assert_eq!(find("baa", "a*", REGEX), [0..0, 1..3]);
        assert_eq!(find("aé", "", REGEX), [0..0, 1..1, 3..3]);
        assert_eq!(texts("a\nb\nc", r"^b$\n", REGEX), ["b\n"]);
    }

    #[test]
    fn a_long_text_is_searched_to_its_end() {
        let options = Options {
            regex: true,
            ..Options::default()
        };
        let text = "some words;\n".repeat(4000);
        assert_eq!(find(&text, r"(?<=;)\n", options).len(), 4000);
        // There can be more to replace than the box counts.
        let many = "x ".repeat(MOST + 9);
        let plain = matcher("x", Options::default());
        let all = only(0..many.len());
        assert_eq!(plain.find(&many, &all, MOST).len(), MOST);
        assert_eq!(plain.groups(&many, &all).unwrap().len(), MOST + 9);
        // Replacing only the matches found in time would leave a mess.
        let slow = matcher("(?=a)(a+)+b", options);
        let text = "a".repeat(60);
        assert_eq!(slow.groups(&text, &only(0..text.len())), None);
    }

    #[test]
    fn a_search_in_selections_covers_whole_lines_or_a_part_of_one() {
        let text = "one one\ntwo one\none\n";
        let one = matcher("one", EXACT);
        let within = |selections: &[Range<usize>]| {
            let scopes = scopes(text, selections.iter().cloned());
            one.find(text, &widened(text, &scopes), usize::MAX)
        };
        // A part of a line stays as it is.
        assert_eq!(within(&only(2..7)), only(4..7));
        assert_eq!(within(&only(5..9)), [0..3, 4..7, 12..15]);
        // The line after the selection is not a part of it.
        assert_eq!(within(&only(0..8)), [0..3, 4..7]);
        assert_eq!(within(&[16..19, 3..3, 0..4]), [0..3, 16..19]);
        assert!(within(&only(4..4)).is_empty());
        let start = matcher("^o", REGEX);
        assert_eq!(start.find(text, &only(4..7), 9), only(4..5));
        assert_eq!(one.find(text, &widened(text, &only(0..19)), 2).len(), 2);
    }

    #[test]
    fn groups_belong_to_one_match() {
        let text = "a=1\nbé=22";
        let all = only(0..text.len());
        let groups = |pattern: &str, hit| {
            let groups = matcher(pattern, REGEX).groups_of(text, &all, &hit)?;
            let texts = groups.into_iter().map(|group| Some(&text[group?]));
            Some(texts.collect::<Vec<_>>())
        };
        let second = Some(vec![Some("bé=22"), Some("bé"), None, Some("22")]);
        assert_eq!(groups(r"(\S+)=(x)?(\d+)", 4..10), second);
        assert_eq!(groups(r"([^=]+)=(x)?(?!1)(\d+)", 4..10), second);
        assert_eq!(groups(r"(\S+)=(x)?(\d+)", 5..10), None);
        assert_eq!(
            matcher(r"(\w)=", REGEX).groups(text, &all).unwrap().len(),
            1
        );
    }

    #[test]
    fn the_number_is_that_of_the_match_at_or_before_the_cursor() {
        let found = [2..4, 6..8, 10..12];
        for (selection, expected) in [
            (0..0, 0),
            (2..2, 1),
            (4..4, 1),
            (5..5, 1),
            (6..8, 2),
            (9..9, 2),
            (3..11, 1),
            (20..20, 3),
        ] {
            assert_eq!(number(&found, &selection), expected, "{selection:?}");
        }
        assert_eq!(number(&[], &(3..3)), 0);
        assert_eq!(label(2, 3), "2 of 3");
        assert_eq!(label(0, 3), "? of 3");
        assert_eq!(label(0, 0), "No results");
        assert_eq!(label(1, MOST), "1 of 19999+");
    }

    #[test]
    fn steps_go_around_unless_they_must_not() {
        let text = "ab ab ab";
        let found = [0..2, 3..5, 6..8];
        let steps = |number, loops| Steps {
            text,
            found: &found,
            number,
            by_line: false,
            loops,
        };
        assert_eq!(steps(1, true).next(2), Some(3..5));
        assert_eq!(steps(3, true).next(8), Some(0..2));
        assert_eq!(steps(1, true).previous(0), Some(6..8));
        assert_eq!(steps(3, false).next(8), Some(6..8));
        assert_eq!(steps(1, false).previous(0), Some(0..2));
        assert_eq!(steps(2, false).previous(3), Some(0..2));
        assert_eq!(steps(2, false).next(5), Some(6..8));
        let none = Steps {
            found: &[],
            ..steps(0, true)
        };
        assert_eq!((none.next(0), none.previous(3)), (None, None));
    }

    #[test]
    fn empty_matches_do_not_hold_the_cursor() {
        let text = "ab\ncd\n";
        let found = find(text, "^", REGEX);
        assert_eq!(found, [0..0, 3..3, 6..6]);
        let steps = Steps {
            text,
            found: &found,
            number: 1,
            by_line: true,
            loops: true,
        };
        assert_eq!(steps.next(0), Some(3..3));
        assert_eq!(steps.next(6), Some(0..0));
        assert_eq!(steps.previous(3), Some(0..0));
        assert_eq!(steps.previous(0), Some(6..6));
        let found = find("xay", "a*", REGEX);
        assert_eq!(found, [0..0, 1..2, 2..2, 3..3]);
        let steps = Steps {
            text: "xay",
            found: &found,
            by_line: false,
            ..steps
        };
        assert_eq!(steps.next(0), Some(1..2));
        assert_eq!(steps.next(2), Some(3..3));
        assert_eq!(steps.next(3), Some(0..0));
    }
}
