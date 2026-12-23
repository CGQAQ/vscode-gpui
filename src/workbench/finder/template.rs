//! What a match is replaced with. With regular expressions the text can name
//! groups and change the case of their letters.
use crate::workspace::search::preserve_case;

#[derive(Debug, PartialEq)]
enum Piece {
    Text(String),
    /// The number of a group, and what happens to its letters in turn.
    Group(usize, Vec<char>),
}

#[derive(Debug, PartialEq)]
pub struct Template(Vec<Piece>);

impl Template {
    pub fn plain(text: &str) -> Self {
        Self(vec![Piece::Text(text.to_owned())])
    }

    pub fn parse(text: &str) -> Self {
        let mut pieces = Vec::new();
        let mut plain = String::new();
        let mut cases = Vec::new();
        let mut rest = text.chars().peekable();
        while let Some(c) = rest.next() {
            let next = match c {
                '\\' | '$' => rest.peek().copied(),
                _ => None,
            };
            match (c, next) {
                ('\\', Some('n')) => plain.push('\n'),
                ('\\', Some('t')) => plain.push('\t'),
                ('\\', Some('\\')) => plain.push('\\'),
                ('$', Some('$')) => plain.push('$'),
                ('\\', Some(case @ ('u' | 'U' | 'l' | 'L'))) => cases.push(case),
                ('$', Some(digit @ ('&' | '0'..='9'))) => {
                    rest.next();
                    let mut group = digit.to_digit(10).unwrap_or(0) as usize;
                    if group > 0
                        && let Some(digit) = rest.peek().and_then(|c| c.to_digit(10))
                    {
                        rest.next();
                        group = group * 10 + digit as usize;
                    }
                    if !plain.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut plain)));
                    }
                    pieces.push(Piece::Group(group, std::mem::take(&mut cases)));
                    continue;
                }
                // Anything else means itself.
                (_, Some(other)) => plain.extend([c, other]),
                _ => {
                    plain.push(c);
                    continue;
                }
            }
            rest.next();
        }
        if !plain.is_empty() || pieces.is_empty() {
            pieces.push(Piece::Text(plain));
        }
        Self(pieces)
    }

    /// The first group is the whole match.
    pub fn fill(&self, groups: &[Option<&str>], keep_case: bool) -> String {
        if let [Piece::Text(text)] = self.0.as_slice() {
            let found = groups.first().copied().flatten().unwrap_or_default();
            return match keep_case {
                true => preserve_case(found, text),
                false => text.clone(),
            };
        }
        let mut result = String::new();
        for piece in &self.0 {
            match piece {
                Piece::Text(text) => result.push_str(text),
                Piece::Group(number, cases) => {
                    result.push_str(&with_cases(&group(*number, groups), cases));
                }
            }
        }
        result
    }
}

/// `$12` is the first group and a 2 if there is no twelfth one.
fn group(number: usize, groups: &[Option<&str>]) -> String {
    let get = |number: usize| groups.get(number).map(|group| group.unwrap_or_default());
    if let Some(group) = get(number) {
        return group.to_owned();
    }
    match get(number / 10).filter(|_| number >= 10) {
        Some(group) => format!("{group}{}", number % 10),
        None => format!("${number}"),
    }
}

fn with_cases(text: &str, cases: &[char]) -> String {
    let mut cases = cases.iter().copied().peekable();
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match cases.peek() {
            Some('u' | 'U') => result.extend(c.to_uppercase()),
            Some(_) => result.extend(c.to_lowercase()),
            None => result.push(c),
        }
        cases.next_if(|case| matches!(case, 'u' | 'l'));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(template: &str, groups: &[&str]) -> String {
        let groups: Vec<_> = groups.iter().map(|group| Some(*group)).collect();
        Template::parse(template).fill(&groups, false)
    }

    // The examples follow the tests of Code OSS.
    #[test]
    fn templates_name_groups_and_characters() {
        for (template, expected) in [
            ("hello", "hello"),
            (r"\thello\n", "\thello\n"),
            (r"hello\\t", r"hello\t"),
            (r"hello\\\t", "hello\\\t"),
            (r"hello\", r"hello\"),
            (r"hello\0 \x", r"hello\0 \x"),
            ("hello$", "hello$"),
            ("$$1 $a", "$1 $a"),
            ("$&-$0", "one two-one two"),
            ("$2 $1", "two one"),
            ("$10", "one0"),
            ("$3$99", "$3$99"),
            ("", ""),
        ] {
            assert_eq!(fill(template, &["one two", "one", "two"]), expected);
        }
        assert_eq!(Template::parse("$1").fill(&[Some("a"), None], false), "");
    }

    #[test]
    fn letters_of_a_group_change_their_case() {
        for (template, expected) in [
            (r"\U$1", "BAR"),
            (r"\u$1", "Bar"),
            (r"\u\u\l$1", "BAr"),
            (r"\u\U$1x", "BARx"),
            (r"\ufoo $1", "foo Bar"),
            (r"\L$0", "bar"),
        ] {
            assert_eq!(fill(template, &["BaR", "bar"]), expected, "{template}");
        }
        assert_eq!(fill(r"\l$1", &["", "ÄB"]), "äB");
    }

    #[test]
    fn only_plain_text_takes_the_case_of_the_match() {
        let found = [Some("ABC"), Some("ABC")];
        assert_eq!(Template::plain("hello").fill(&found, true), "HELLO");
        assert_eq!(Template::plain("$1").fill(&found, false), "$1");
        assert_eq!(Template::parse("hello").fill(&found, true), "HELLO");
        assert_eq!(Template::parse("x$1").fill(&found, true), "xABC");
    }
}
