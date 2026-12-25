//! What can be a link in a line of text: paths, also with a place in the file,
//! addresses and words. Nothing here looks at the disk. All ranges count bytes.
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// A place in a file as programs print it, counted from 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub line: u32,
    pub column: Option<u32>,
    pub end_line: Option<u32>,
    pub end_column: Option<u32>,
}

impl Place {
    /// A path and the place at its end.
    pub fn split(path: &str) -> (&str, Option<Self>) {
        split_place(path)
    }

    /// The path that a word of the line begins with, and its place, which can
    /// be other words.
    pub fn in_line(line: &str, word: &str) -> Option<(String, Self)> {
        let found = placed(line).into_iter().find_map(|found| {
            let path = &line[found.path];
            word.starts_with(path)
                .then(|| (path.to_owned(), found.place))
        });
        found.and_then(|(path, place)| Some((path, place?)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub path: Range<usize>,
    /// With quotes and with the place.
    pub whole: Range<usize>,
    pub place: Option<Place>,
}

/// The places that programs write behind a path: `foo:3:12`, `foo(3,12)`,
/// `"foo", line 3, column 12` and many more.
fn places(end: &str) -> Regex {
    let number = "([0-9]+)";
    let forms = [
        format!(r#"(?::|#| |['"],|, ){number}(?:[:.]{number}(?:-(?:{number}\.)?{number})?)?{end}"#),
        format!(
            r#"['"]?(?:,? |: ?| on )lines? {number}(?:-{number})?(?:,? (?:col(?:umn)?|characters?) {number}(?:-{number})?)?{end}"#
        ),
        format!(r"(?::)? ?[\[(]{number}(?:(?:, ?|:){number})?[\])]{end}"),
    ];
    Regex::new(&forms.join("|").replace(' ', "[\u{a0} ]")).unwrap()
}

static PLACES: LazyLock<Regex> = LazyLock::new(|| places(""));
static LAST_PLACE: LazyLock<Regex> = LazyLock::new(|| places("$"));

fn place(found: &regex::Captures) -> Place {
    let number = |group: usize| found.get(group)?.as_str().parse().ok();
    let line = |group| number(group).unwrap_or_default();
    if found.get(1).is_some() {
        Place {
            line: line(1),
            column: number(2),
            end_line: number(3),
            end_column: number(4),
        }
    } else if found.get(5).is_some() {
        Place {
            line: line(5),
            end_line: number(6),
            column: number(7),
            end_column: number(8),
        }
    } else {
        Place {
            line: line(9),
            column: number(10),
            ..Default::default()
        }
    }
}

/// Take the place off the end of a path.
pub(super) fn split_place(path: &str) -> (&str, Option<Place>) {
    match LAST_PLACE.captures(path) {
        Some(found) => (&path[..found.get(0).unwrap().start()], Some(place(&found))),
        None => (path, None),
    }
}

fn quote(ch: char) -> bool {
    matches!(ch, '\'' | '"')
}

/// Paths that a place follows.
fn placed(line: &str) -> Vec<Found> {
    let mut found = vec![];
    for places in PLACES.captures_iter(line) {
        let whole = places.get(0).unwrap();
        // Prefixes of Git such as `1/` are no places.
        if line[whole.end()..].starts_with('/') {
            continue;
        }
        let before = &line[..whole.start()];
        let ends = |ch: char| ch.is_whitespace() || matches!(ch, '|' | '<' | '>');
        let word = before.rfind(ends).map_or(before, |at| {
            &before[at + before[at..].chars().next().unwrap().len_utf8()..]
        });
        let word = word.trim_start_matches(['[', '(', '{']);
        let path = word.trim_start_matches(quote);
        if path.trim().is_empty() {
            continue;
        }
        let quotes = &word[..word.len() - path.len()];
        // Of two quotes, the outer one can belong to the text around.
        let same = quotes.chars().next_back() == whole.as_str().chars().next();
        let quotes = if same { 1 } else { quotes.len() };
        let start = whole.start() - path.len();
        let place = Some(place(&places));
        let mut add = |start: usize, quotes: usize| {
            found.push(Found {
                path: start..whole.start(),
                whole: start - quotes..whole.end(),
                place,
            });
        };
        add(start, quotes);
        // A bracket can be a part of the path, or in front of it.
        for (at, _) in path.match_indices(['[', '(']) {
            let next = path[at + 1..].chars().next();
            if !matches!(next, None | Some(']' | ')')) {
                add(start + at + 1, 0);
            }
        }
    }
    found
}

static UNIX: LazyLock<Regex> = LazyLock::new(|| {
    let part = r#"[^\x00<>?\s!`&*()'":;\\]"#;
    let first = r#"[^\x00<>?\s!`&*()\[\]'":;\\]"#;
    let start = format!(r"(?:\.\.?|~|file://|{first}{part}*)");
    Regex::new(&format!("{start}?(?:/{part}+)+")).unwrap()
});
static WINDOWS: LazyLock<Regex> = LazyLock::new(|| {
    let part = r#"[^\x00<>?|/\s!`&*()'":;]"#;
    let first = r#"[^\x00<>?|/\s!`&*()\[\]'":;]"#;
    let start = format!(r"(?:(?:\\\\\?\\|file:///)?[a-zA-Z]:|\.\.?|~|{first}{part}*)");
    Regex::new(&format!(r"{start}?(?:[\\/]{part}+)+")).unwrap()
});
static DIFF: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[-+]{3} [abciow12]/").unwrap());

/// Paths with at least one slash, and nothing behind them.
fn plain(line: &str, windows: bool) -> Vec<Found> {
    let form = if windows { &WINDOWS } else { &UNIX };
    let all = form.find_iter(line).map(|found| {
        let (mut start, text) = (found.start(), found.as_str().as_bytes());
        let side = text.len() > 2 && b"abciow12".contains(&text[0]) && text[1] == b'/';
        let named = start == 4 && DIFF.is_match(line);
        if side && (named || line.starts_with("diff --git")) {
            start += 2;
        }
        Found {
            path: start..found.end(),
            whole: start..found.end(),
            place: None,
        }
    });
    all.collect()
}

pub(super) fn paths(line: &str, windows: bool) -> Vec<Found> {
    let mut found = placed(line);
    if found.is_empty() {
        return plain(line, windows);
    }
    for path in plain(line, windows) {
        if let Some(at) = free(&found, &path.path) {
            found.insert(at, path);
        }
    }
    found
}

/// Where a path belongs, unless it touches another. Behind the start of the
/// last one it always has a place, since what comes before it may not exist.
fn free(all: &[Found], path: &Range<usize>) -> Option<usize> {
    let (mut low, mut high) = (0, all.len());
    while low <= high {
        let mid = (low + high) / 2;
        let Some(next) = all.get(mid) else {
            return Some(mid);
        };
        let last = mid.checked_sub(1).map(|at| &all[at].path);
        if path.start < next.path.start && last.is_none_or(|last| last.start < path.start) {
            let apart = path.end < next.path.start && last.is_none_or(|last| last.end < path.start);
            return apart.then_some(mid);
        }
        if path.start > next.path.start {
            low = mid + 1;
        } else {
            high = mid.checked_sub(1)?;
        }
    }
    None
}

/// Addresses that begin with `http://`, `https://` or `file://`, found like in
/// a document.
pub(super) fn addresses(line: &str) -> Vec<Range<usize>> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)(?:https?|file)://").unwrap());
    const ENDS: &str = " \t<>'\"、。｡､，．：；‘〈「『〔（［｛｢｣｝］）〕』」〉’｀～…|";
    let mut found = vec![];
    let mut from = 0;
    while let Some(start) = START.find_at(line, from) {
        let before = line[..start.start()].chars().next_back();
        let rest = &line[start.end()..];
        from = start.end();
        // Whether a bracket was opened in the address.
        let (mut round, mut square, mut curly, mut inside) = (false, false, false, false);
        let mut len = rest.len();
        for (at, ch) in rest.char_indices() {
            let stops = match ch {
                '[' if at == 0 => {
                    square = true;
                    false
                }
                _ if at == 0 => ENDS.contains(ch),
                '(' => {
                    round = true;
                    false
                }
                ')' => !round,
                '[' => {
                    (square, inside) = (true, true);
                    false
                }
                ']' => {
                    inside = false;
                    !square
                }
                '{' => {
                    curly = true;
                    false
                }
                '}' => !curly,
                '\'' | '"' | '`' => before == Some(ch) || !matches!(before, Some('\'' | '"' | '`')),
                '*' => before == Some('*'),
                ' ' => !inside,
                _ => ENDS.contains(ch),
            };
            if stops {
                len = at;
                break;
            }
        }
        if len == 0 {
            continue;
        }
        let mut address = rest[..len].trim_end_matches(['.', ',', ';', ':']);
        let pair = (before, address.chars().next_back());
        if matches!(
            pair,
            (Some('('), Some(')')) | (Some('['), Some(']')) | (Some('{'), Some('}'))
        ) {
            address = &address[..address.len() - 1];
        }
        from = start.end() + len;
        found.push(start.start()..start.end() + address.len());
    }
    found
}

/// The words of a line, without a colon at their end.
pub(super) fn words(line: &str, separators: &str) -> Vec<Range<usize>> {
    let apart = |ch: char| separators.contains(ch) || ('\u{e0b0}'..='\u{e0bf}').contains(&ch);
    let mut words = vec![];
    let mut from = 0;
    for part in line.split(apart) {
        let start = from;
        from += part.len()
            + line[start + part.len()..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        let word = part.strip_suffix(':').unwrap_or(part);
        if !word.is_empty() {
            words.push(start..start + word.len());
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32, column: Option<u32>) -> Option<Place> {
        Some(Place {
            line,
            column,
            ..Default::default()
        })
    }

    #[test]
    fn places_have_many_forms() {
        let lines = [
            "foo:339",
            "foo 339",
            "foo#339",
            "foo, 339",
            "\"foo\",339",
            "\"foo\", line 339",
            "\"foo\":line 339",
            "\"foo\": line 339",
            "\"foo\" on line 339",
            "'foo' line 339",
            "foo(339)",
            "foo (339)",
            "foo: (339)",
            "foo[339]",
            "foo:\u{a0}line 339",
        ];
        for line in lines {
            let found = paths(line, false);
            assert_eq!(found.len(), 1, "{line}");
            assert_eq!(&line[found[0].path.clone()], "foo", "{line}");
            assert_eq!(found[0].whole, 0..line.len(), "{line}");
            assert_eq!(found[0].place, at(339, None), "{line}");
        }
        for line in [
            "foo:339:12",
            "foo:339.12",
            "foo 339:12",
            "foo#339:12",
            "\"foo\",339:12",
            "\"foo\", line 339, col 12",
            "\"foo\":line 339, column 12",
            "\"foo\" on line 339, column 12",
            "\"foo\" line 339 column 12",
            "\"foo\", line 339, character 12",
            "foo(339,12)",
            "foo(339, 12)",
            "foo (339:12)",
            "foo: [339, 12]",
        ] {
            assert_eq!(paths(line, false)[0].place, at(339, Some(12)), "{line}");
        }
        let all = Some(Place {
            line: 339,
            column: Some(12),
            end_line: Some(341),
            end_column: Some(789),
        });
        assert_eq!(paths("foo:339:12-341.789", false)[0].place, all);
        let long = "\"foo\", lines 339-341, characters 12-789";
        assert_eq!(paths(long, false)[0].place, all);
        assert_eq!(split_place("a b:3:4"), ("a b", at(3, Some(4))));
        assert_eq!(split_place("C:\\x (3)"), ("C:\\x", at(3, None)));
        assert_eq!(split_place("plain"), ("plain", None));
    }

    fn texts(line: &str, windows: bool) -> Vec<&str> {
        let found = paths(line, windows).into_iter();
        found.map(|found| &line[found.path]).collect()
    }

    #[test]
    fn paths_end_where_text_goes_on() {
        assert_eq!(
            texts("see /a/b, ./c and ~/d!", false),
            ["/a/b,", "./c", "~/d"]
        );
        assert_eq!(
            texts("a/b.rs:3:1 'c/d' (e/f)", false),
            ["a/b.rs", "c/d", "e/f"]
        );
        assert_eq!(texts("x|/a/b", true), ["/a/b"]);
        let line = r"C:\a\b.rs ..\c \\?\D:\e file:///f:/g h/i\j";
        let expected = [r"C:\a\b.rs", r"..\c", r"\\?\D:\e", "file:///f:/g", r"h/i\j"];
        assert_eq!(texts(line, true), expected);
        assert_eq!(texts("no links here", true), Vec::<&str>::new());
        // Brackets can surround a path or belong to it.
        assert_eq!(
            texts("app/(web)/[id].ts:3", false)[..2],
            ["app/(web)/[id].ts", "web)/[id].ts"]
        );
        assert_eq!(texts("[src/a.rs:3]", false), ["src/a.rs"]);
    }

    #[test]
    fn quotes_belong_to_the_link_but_not_to_the_path() {
        let line = "echo \"'foo' on line 1\"";
        let found = &paths(line, false)[0];
        assert_eq!(
            (&line[found.path.clone()], &line[found.whole.clone()]),
            ("foo", "'foo' on line 1")
        );
        assert_eq!(paths("'' on line 1", false), []);
    }

    #[test]
    fn diffs_have_a_letter_in_front_of_paths() {
        assert_eq!(texts("--- a/src/x.rs", false), ["src/x.rs"]);
        assert_eq!(texts("+++ b/src/x.rs", true), ["src/x.rs"]);
        assert_eq!(
            texts("diff --git a/x/y.rs b/x/y.rs", true),
            ["x/y.rs", "x/y.rs"]
        );
        assert_eq!(texts("--- 1/src/x.rs", false), ["src/x.rs"]);
        assert_eq!(texts("a/src/x.rs", false), ["a/src/x.rs"]);
    }

    #[test]
    fn addresses_end_like_in_documents() {
        let found = |line: &'static str| {
            let found = addresses(line).into_iter();
            found.map(|range| &line[range]).collect::<Vec<_>>()
        };
        assert_eq!(found("go to https://a.b/c?d=1."), ["https://a.b/c?d=1"]);
        assert_eq!(found("(http://a.b/c) x"), ["http://a.b/c"]);
        assert_eq!(found("http://a.b/c_(d) x"), ["http://a.b/c_(d)"]);
        assert_eq!(found("[x](http://a.b)"), ["http://a.b"]);
        assert_eq!(
            found("'http://a.b/\"c' FILE:///d"),
            ["http://a.b/\"c", "FILE:///d"]
        );
        assert_eq!(found("http://[::1]:80/x,"), ["http://[::1]:80/x"]);
        assert_eq!(found("http:// https://"), Vec::<&str>::new());
        assert_eq!(
            found("*http://a.b*、http://c.d。"),
            ["http://a.b", "http://c.d"]
        );
    }

    #[test]
    fn words_are_between_separators() {
        let line = "a: \u{e0b0}bc (d)::";
        let found: Vec<_> = words(line, " ()").into_iter().map(|r| &line[r]).collect();
        assert_eq!(found, ["a", "bc", "d", ":"]);
    }
}
