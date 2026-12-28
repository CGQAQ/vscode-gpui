//! The patterns of a search as one regular expression.
use super::options::{Case, Engine, Options};
use super::pattern::{Matches, Pattern};
use regex::bytes::{Regex, RegexBuilder};
use regex_syntax::hir::{Class, Hir, HirKind, Look};
use std::ops::Range;

/// A match, followed by its groups.
pub type Groups = Vec<Option<Range<usize>>>;

/// Whether matches can go over the ends of lines.
pub fn spans_lines(matcher: &Matcher, options: &Options) -> bool {
    let Matcher::Fast(regex) = matcher else {
        return options.multiline;
    };
    let parsed = regex_syntax::ParserBuilder::new()
        .utf8(false)
        .unicode(!options.no_unicode)
        .crlf(options.crlf)
        .multi_line(true)
        .dot_matches_new_line(options.dot_all)
        .build()
        .parse(regex.as_str());
    options.multiline && parsed.is_ok_and(|parsed| can_match(&parsed, options.end()))
}

fn can_match(pattern: &Hir, end: u8) -> bool {
    match pattern.kind() {
        HirKind::Look(Look::StartLF | Look::EndLF | Look::StartCRLF | Look::EndCRLF) => true,
        HirKind::Empty | HirKind::Look(_) => false,
        HirKind::Literal(literal) => literal.0.contains(&end),
        HirKind::Class(Class::Unicode(class)) => {
            let end = char::from(end);
            class
                .ranges()
                .iter()
                .any(|range| (range.start()..=range.end()).contains(&end))
        }
        HirKind::Class(Class::Bytes(class)) => class
            .ranges()
            .iter()
            .any(|range| (range.start()..=range.end()).contains(&end)),
        HirKind::Repetition(repeated) => can_match(&repeated.sub, end),
        HirKind::Capture(group) => can_match(&group.sub, end),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => {
            parts.iter().any(|part| can_match(part, end))
        }
    }
}

pub enum Matcher {
    Fast(Regex),
    /// With lookaround and references to groups. It takes text only.
    Look(Pattern),
}

/// A text to look for matches in.
pub enum Haystack<'a> {
    Fast(&'a Regex, &'a [u8]),
    Look(Matches<'a>),
}

const NEW_LINE: &str = "the literal \"\\n\" is not allowed in a regex\n\n\
    Consider enabling multiline mode with the --multiline flag (or -U for short).\n\
    When multiline mode is enabled, new line characters can be matched.";

impl Matcher {
    pub fn new(options: &Options) -> Result<Self, String> {
        let mut patterns = options.patterns.clone();
        if options.fixed {
            // Each line is a pattern of its own.
            let lines = patterns.iter().flat_map(|text| text.split('\n'));
            patterns = lines.map(regex::escape).collect();
        } else if !options.multiline && patterns.iter().any(|text| has_new_line(text)) {
            return Err(NEW_LINE.into());
        }
        let ignore_case = match options.case {
            Case::Sensitive => false,
            Case::Insensitive => true,
            Case::Smart => is_lowercase(&options.patterns, options.fixed),
        };
        let look = |error: String| {
            look(&patterns, ignore_case, options)
                .map(Self::Look)
                .ok_or(error)
        };
        match options.engine {
            Engine::Fast => fast(&patterns, ignore_case, options).map(Self::Fast),
            Engine::Look => look(
                "this pattern needs PCRE2, which is not available in this build of ripgrep. \
                 Only lookaround and references to groups work with -P."
                    .into(),
            ),
            Engine::Auto => (fast(&patterns, ignore_case, options).map(Self::Fast)).or_else(look),
        }
    }

    pub fn on<'a>(&'a self, text: &'a [u8]) -> Haystack<'a> {
        match self {
            Self::Fast(regex) => Haystack::Fast(regex, text),
            Self::Look(pattern) => Haystack::Look(match std::str::from_utf8(text) {
                Ok(text) => pattern.matches(text),
                // Each wrong byte becomes one letter, so places stay the same.
                Err(_) => pattern.matches(
                    &(text.utf8_chunks()).fold(String::with_capacity(text.len()), |all, chunk| {
                        all + chunk.valid() + &"\u{1}".repeat(chunk.invalid().len())
                    }),
                ),
            }),
        }
    }

    /// The number of a group.
    fn group(&self, name: &str) -> Option<usize> {
        let by_name = |regex: &Regex| regex.capture_names().position(|own| own == Some(name));
        name.parse().ok().or_else(|| match self {
            Self::Fast(regex) => by_name(regex),
            Self::Look(_) => None,
        })
    }

    /// What `--replace` makes of a match, with `$1` and `${name}`.
    pub fn expand(&self, template: &str, text: &[u8], groups: &Groups, out: &mut Vec<u8>) {
        let mut rest = template;
        while let Some(at) = rest.find('$') {
            out.extend(rest[..at].bytes());
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('$') {
                out.push(b'$');
                rest = after;
                continue;
            }
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let (name, after) = match rest.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
                Some(found) => found,
                None => rest.split_at(rest.find(|c| !word(c)).unwrap_or(rest.len())),
            };
            if name.is_empty() {
                out.push(b'$');
                continue;
            }
            rest = after;
            let group = self
                .group(name)
                .and_then(|index| groups.get(index)?.clone());
            out.extend(group.map_or(&[][..], |range| &text[range]));
        }
        out.extend(rest.bytes());
    }
}

impl Haystack<'_> {
    pub fn find(&self, from: usize) -> Option<Range<usize>> {
        match self {
            Self::Fast(regex, text) => regex.find_at(text, from).map(|found| found.range()),
            Self::Look(matches) => matches.at(from)?.swap_remove(0),
        }
    }

    pub fn groups(&self, from: usize) -> Option<Groups> {
        match self {
            Self::Fast(regex, text) => {
                let found = regex.captures_at(text, from)?;
                Some(found.iter().map(|group| Some(group?.range())).collect())
            }
            Self::Look(matches) => matches.at(from),
        }
    }
}

fn fast(patterns: &[String], ignore_case: bool, options: &Options) -> Result<Regex, String> {
    let build = |source: &str| {
        let mut builder = RegexBuilder::new(source);
        builder
            .multi_line(true)
            .case_insensitive(ignore_case)
            .unicode(!options.no_unicode)
            .crlf(options.crlf)
            .dot_matches_new_line(options.multiline && options.dot_all)
            .size_limit(options.regex_size.map_or(100 << 20, |size| size as usize))
            .dfa_size_limit(options.dfa_size.map_or(1000 << 20, |size| size as usize));
        builder.build().map_err(|error| error.to_string())
    };
    if patterns.is_empty() {
        return build("[a&&b]");
    }
    let joined = alternatives(patterns);
    // A bracket that has no partner must not find one in another pattern.
    if !options.fixed && (patterns.len() > 1 || options.word || options.line) {
        for pattern in patterns {
            build(pattern)?;
        }
    }
    build(&match (options.line, options.word) {
        (true, _) => format!("^(?:{joined})$"),
        (_, true) => format!(r"\b{{start-half}}(?:{joined})\b{{end-half}}"),
        _ => joined,
    })
}

/// JavaScript has almost the same syntax for lookaround as PCRE2.
fn look(patterns: &[String], ignore_case: bool, options: &Options) -> Option<Pattern> {
    let mut flags = String::from("mu");
    flags.extend(ignore_case.then_some('i'));
    flags.extend((options.multiline && options.dot_all).then_some('s'));
    let mut patterns = patterns.to_vec();
    if let [only] = &mut patterns[..]
        && let Some((more, rest)) = only
            .strip_prefix("(?")
            .and_then(|rest| rest.split_once(')'))
        && !more.is_empty()
        && more.chars().all(|flag| "ims".contains(flag))
    {
        flags.extend(more.chars().filter(|flag| *flag != 'm'));
        *only = rest.to_owned();
    }
    let joined = alternatives(&patterns).replace("(?P<", "(?<");
    let source = match (options.line, options.word) {
        (true, _) => format!("^(?:{joined})$"),
        (_, true) => format!(r"(?<!\w)(?:{joined})(?!\w)"),
        _ => joined,
    };
    Pattern::new(&source, &flags)
}

fn alternatives(patterns: &[String]) -> String {
    match patterns {
        [only] => only.clone(),
        all => all
            .iter()
            .map(|text| format!("(?:{text})"))
            .collect::<Vec<_>>()
            .join("|"),
    }
}

/// Whether a pattern names a line break.
fn has_new_line(pattern: &str) -> bool {
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\\' && chars.next() == Some('n') {
            return true;
        }
    }
    false
}

/// Whether patterns have letters and none of them is a capital one.
fn is_lowercase(patterns: &[String], fixed: bool) -> bool {
    let mut has_letter = false;
    for pattern in patterns {
        let mut rest = pattern.as_str();
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            if fixed || !matches!(c, '\\' | '(') {
                if c.is_uppercase() {
                    return false;
                }
                has_letter |= c.is_alphanumeric();
                continue;
            }
            let skipped = if c == '(' {
                // The name of a group, or flags.
                let name = rest.strip_prefix("?P<").or_else(|| rest.strip_prefix("?<"));
                let name = name.filter(|name| !name.starts_with(['=', '!']));
                name.and_then(|name| Some(rest.len() - name.len() + name.find('>')?))
            } else if rest.starts_with(['p', 'P', 'x', 'u', 'U', 'b']) && rest[1..].starts_with('{')
            {
                rest.find('}')
            } else if rest.starts_with(['p', 'P']) {
                Some(1)
            } else {
                Some(0)
            };
            let skipped = skipped.map_or(0, |last| {
                last + rest[last..].chars().next().map_or(0, char::len_utf8)
            });
            rest = &rest[skipped..];
        }
    }
    has_letter
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matcher(args: &[&str]) -> Result<Matcher, String> {
        let args = args.iter().map(std::ffi::OsString::from).collect();
        Matcher::new(&Options::parse(args).unwrap())
    }

    fn first(args: &[&str], text: &[u8]) -> Option<Range<usize>> {
        matcher(args).unwrap().on(text).find(0)
    }

    #[test]
    fn words_lines_and_several_patterns_are_one_expression() {
        assert_eq!(first(&["-w", "foo"], b"food foo-"), Some(5..8));
        assert_eq!(first(&["-w", "-e", "-foo"], b"x-foo"), None);
        assert_eq!(first(&["-w", "-e", "-foo"], b"x -foo"), Some(2..6));
        assert_eq!(first(&["-x", "a|b"], b"ab\nb"), Some(3..4));
        assert_eq!(first(&["-F", "a.b"], b"axb a.b"), Some(4..7));
        assert_eq!(first(&["-e", "x", "-e", "y"], b"ay"), Some(1..2));
        assert!(matcher(&["-e", "a)", "-e", "(b"]).is_err());
        assert_eq!(first(&["--crlf", "o$"], b"foo\r\n"), Some(2..3));
        assert!(matcher(&[r"a\nb"]).is_err_and(|error| error == NEW_LINE));
        assert_eq!(first(&["-U", r"a\nb"], b"xa\nb"), Some(1..4));
        assert_eq!(first(&["-F", "a\nb"], b"b"), Some(0..1));
    }

    #[test]
    fn smart_case_only_reads_letters_that_stand_for_themselves() {
        for (pattern, ignores) in [
            ("foo", true),
            ("Foo", false),
            (r"foo\S\B", true),
            (r"\p{Lu}x", true),
            (r"\pLx", true),
            ("(?P<Name>x)", true),
            ("(?<=X)y", false),
            (r"\w", false),
            ("é", true),
        ] {
            assert_eq!(is_lowercase(&[pattern.into()], false), ignores, "{pattern}");
        }
        assert!(!is_lowercase(&[r"\S".into()], true));
    }

    #[test]
    fn lookaround_and_references_work_with_the_other_engine() {
        assert_eq!(first(&["-P", r"(?<=\$)\d+"], b"1 $23"), Some(3..5));
        assert_eq!(first(&["-P", r"(\w)\1"], b"\xff abb"), Some(3..5));
        assert_eq!(first(&["-P", "(?i)foo(?!d)"], b"food FOO"), Some(5..8));
        assert!(matcher(&["(?=x)"]).is_err());
        assert_eq!(first(&["--engine=auto", "(?=x)"], b"ax"), Some(1..1));
        assert!(matcher(&["-P", "a(?>b)"]).is_err());
    }

    #[test]
    fn replacements_name_groups() {
        let matcher = matcher(&[r"(?P<key>\w+)=(\w+)"]).unwrap();
        let text = b"a=b";
        let groups = matcher.on(text).groups(0).unwrap();
        let expand = |template: &str| {
            let mut out = Vec::new();
            matcher.expand(template, text, &groups, &mut out);
            String::from_utf8(out).unwrap()
        };
        assert_eq!(expand("$2=${key}!"), "b=a!");
        assert_eq!(expand("$$1 $0 $9$none."), "$1 a=b .");
        assert_eq!(expand("${1}x $1x $"), "ax  $");
    }
}
