//! Reads JSON as Code - OSS does: a mistake costs only what stands there.
use super::scan::{Scanner, Token, decoded};
use serde_json::{Map, Value};

/// Deeper values are left out.
const DEPTH: usize = 200;

struct Reader<'a> {
    scanner: Scanner<'a>,
    token: Token,
    depth: usize,
    sound: bool,
}

/// What a text says, and whether it has no mistake. Comments and a comma
/// behind the last item are fine.
pub fn parse(text: &str) -> (Option<Value>, bool) {
    let mut reader = Reader {
        scanner: Scanner::new(text),
        token: Token::End,
        depth: 0,
        sound: true,
    };
    reader.next();
    let value = reader.value();
    let sound = reader.sound && value.is_some() && reader.token == Token::End;
    (value, sound)
}

impl Reader<'_> {
    fn next(&mut self) {
        loop {
            self.token = self.scanner.next();
            self.sound &= self.scanner.sound && self.token != Token::Unknown;
            if self.token != Token::Unknown && !self.token.is_comment() {
                return;
            }
        }
    }

    /// Something else belongs here. Goes on where one of these is.
    fn seek(&mut self, wanted: [Token; 2]) {
        self.sound = false;
        while self.token != Token::End && !wanted.contains(&self.token) {
            self.next();
        }
    }

    fn string(&mut self) -> String {
        let (text, sound) = decoded(self.scanner.piece());
        self.sound &= sound;
        text
    }

    fn number(&mut self) -> Value {
        let mut text = self.scanner.piece();
        if !self.scanner.sound {
            // As far as it is a number.
            text = text
                .trim_end_matches(['+', '-'])
                .trim_end_matches(['e', 'E']);
        }
        serde_json::from_str(text).unwrap_or_else(|_| {
            self.sound = false;
            0.into()
        })
    }

    fn value(&mut self) -> Option<Value> {
        let value = match self.token {
            Token::Open | Token::OpenList => {
                self.depth += 1;
                let (end, value) = match self.token {
                    _ if self.depth > DEPTH => (Token::End, Value::Null),
                    Token::Open => (Token::Close, Value::Object(self.object())),
                    _ => (Token::CloseList, Value::Array(self.list())),
                };
                self.depth -= 1;
                if self.token != end {
                    self.seek([end, end]);
                }
                value
            }
            Token::Text => Value::String(self.string()),
            Token::Number => self.number(),
            Token::True => Value::Bool(true),
            Token::False => Value::Bool(false),
            Token::Null => Value::Null,
            _ => return None,
        };
        self.next();
        Some(value)
    }

    /// Whether there is another item before `end`.
    fn more(&mut self, end: Token, first: bool) -> bool {
        if self.token == Token::Comma {
            self.sound &= !first;
            self.next();
            // Behind a comma there has to be something, except for the end.
            return self.token != end;
        }
        let more = self.token != end && self.token != Token::End;
        self.sound &= first || !more;
        more
    }

    fn object(&mut self) -> Map<String, Value> {
        let mut object = Map::new();
        let mut first = true;
        self.next();
        while self.more(Token::Close, first) {
            first = false;
            let stop = [Token::Close, Token::Comma];
            if self.token != Token::Text {
                self.seek(stop);
                continue;
            }
            let name = self.string();
            self.next();
            let mut value = None;
            if self.token == Token::Colon {
                self.next();
                value = self.value();
            }
            match value {
                Some(value) => {
                    object.insert(name, value);
                }
                None => self.seek(stop),
            }
        }
        object
    }

    fn list(&mut self) -> Vec<Value> {
        let mut list = vec![];
        let mut first = true;
        self.next();
        while self.more(Token::CloseList, first) {
            first = false;
            match self.value() {
                Some(value) => list.push(value),
                None => self.seek([Token::CloseList, Token::Comma]),
            }
        }
        list
    }
}
