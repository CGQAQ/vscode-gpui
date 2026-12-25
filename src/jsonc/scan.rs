//! The pieces of a JSON text, with comments.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token {
    Open,
    Close,
    OpenList,
    CloseList,
    Comma,
    Colon,
    Text,
    Number,
    True,
    False,
    Null,
    /// `// …`
    Line,
    /// `/* … */`
    Block,
    Unknown,
    End,
}

impl Token {
    pub fn is_comment(self) -> bool {
        matches!(self, Self::Line | Self::Block)
    }
}

pub struct Scanner<'a> {
    pub text: &'a str,
    /// Where the token is.
    pub span: Range<usize>,
    /// Whether a new line comes before the token.
    pub breaks: bool,
    /// Whether the token is complete.
    pub sound: bool,
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// What Code - OSS takes for a blank, with line breaks.
pub fn is_blank(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\u{b}' | '\u{c}' | '\u{a0}' | '\u{1680}' | '\u{202f}' | '\u{205f}'
    ) || matches!(c, '\u{2000}'..='\u{200b}' | '\u{3000}' | '\u{feff}')
        || is_break(c)
}

/// How long the start of a text is that fits.
fn run(text: &str, fits: impl Fn(char) -> bool) -> usize {
    text.find(|c| !fits(c)).unwrap_or(text.len())
}

fn digits(text: &str) -> usize {
    run(text, |c| c.is_ascii_digit())
}

impl<'a> Scanner<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            span: 0..0,
            breaks: false,
            sound: true,
        }
    }

    pub fn piece(&self) -> &'a str {
        &self.text[self.span.clone()]
    }

    pub fn next(&mut self) -> Token {
        let before = &self.text[self.span.end..];
        let blank = run(before, is_blank);
        self.breaks = before[..blank].contains(is_break);
        let start = self.span.end + blank;
        let rest = &before[blank..];
        self.sound = true;
        let (token, size) = self.token(rest);
        self.span = start..start + size;
        token
    }

    fn token(&mut self, rest: &str) -> (Token, usize) {
        let Some(first) = rest.chars().next() else {
            return (Token::End, 0);
        };
        let sign = match first {
            '{' => Token::Open,
            '}' => Token::Close,
            '[' => Token::OpenList,
            ']' => Token::CloseList,
            ',' => Token::Comma,
            ':' => Token::Colon,
            '"' => return (Token::Text, self.string(rest)),
            '/' => return self.comment(rest),
            '0'..='9' => return (Token::Number, self.number(rest)),
            '-' if digits(&rest[1..]) > 0 => return (Token::Number, 1 + self.number(&rest[1..])),
            '-' => Token::Unknown,
            _ => {
                let size = run(rest, |c| !is_blank(c) && !"{}[]\":,/".contains(c));
                let token = match &rest[..size] {
                    "true" => Token::True,
                    "false" => Token::False,
                    "null" => Token::Null,
                    _ => Token::Unknown,
                };
                return (token, size);
            }
        };
        (sign, 1)
    }

    fn comment(&mut self, rest: &str) -> (Token, usize) {
        if rest.starts_with("//") {
            return (Token::Line, run(rest, |c| !is_break(c)));
        }
        let Some(comment) = rest.strip_prefix("/*") else {
            return (Token::Unknown, 1);
        };
        let end = comment.find("*/");
        self.sound = end.is_some();
        (Token::Block, end.map_or(rest.len(), |end| end + 4))
    }

    fn string(&mut self, rest: &str) -> usize {
        let mut letters = rest.char_indices().skip(1);
        while let Some((at, c)) = letters.next() {
            match c {
                '"' => return at + 1,
                '\n' | '\r' => {
                    self.sound = false;
                    return at;
                }
                '\\' => {
                    letters.next();
                }
                _ => {}
            }
        }
        self.sound = false;
        rest.len()
    }

    /// Behind the sign. What comes behind a point or an `e` may be missing.
    fn number(&mut self, rest: &str) -> usize {
        let mut size = match rest.starts_with('0') {
            true => 1,
            false => digits(rest),
        };
        if rest[size..].starts_with('.') {
            let more = digits(&rest[size + 1..]);
            size += 1 + more;
            self.sound = more > 0;
        }
        if self.sound && rest[size..].starts_with(['e', 'E']) {
            size += 1;
            size += usize::from(rest[size..].starts_with(['+', '-']));
            let more = digits(&rest[size..]);
            size += more;
            self.sound = more > 0;
        }
        size
    }
}

/// What a text in quotes says, and whether all of it is fine. The quote at the
/// end can be missing.
pub fn decoded(quoted: &str) -> (String, bool) {
    let mut sound = quoted.len() > 1 && quoted.ends_with('"');
    let mut text = String::new();
    // Two escapes can be the halves of one letter.
    let mut halves = vec![];
    let mut rest = quoted.strip_prefix('"').unwrap_or(quoted);
    while let Some(c) = rest.chars().next() {
        let escape = rest.strip_prefix("\\u");
        if escape.is_none() {
            text.push_str(&String::from_utf16_lossy(&halves));
            halves.clear();
        }
        if let Some(code) = escape {
            let hex = |c: &char| c.is_ascii_hexdigit();
            let size = code.chars().take(4).take_while(hex).count();
            match u16::from_str_radix(&code[..size], 16) {
                Ok(half) if size == 4 => halves.push(half),
                _ => sound = false,
            }
            rest = &code[size..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '"' => return (text, sound),
            '\\' => {
                let mut letters = rest.chars();
                match letters.next() {
                    Some(c @ ('"' | '\\' | '/')) => text.push(c),
                    Some('b') => text.push('\u{8}'),
                    Some('f') => text.push('\u{c}'),
                    Some('n') => text.push('\n'),
                    Some('r') => text.push('\r'),
                    Some('t') => text.push('\t'),
                    _ => sound = false,
                }
                rest = letters.as_str();
            }
            _ => {
                sound &= c >= ' ';
                text.push(c);
            }
        }
    }
    text.push_str(&String::from_utf16_lossy(&halves));
    (text, false)
}
