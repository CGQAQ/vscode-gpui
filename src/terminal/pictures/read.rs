//! Takes the sequences with pictures out of the output of a program. All else
//! goes on to the terminal as it is.
use std::borrow::Cow;

/// More than this is no picture that anyone wants to see in a terminal.
pub(super) const MOST: usize = 25_000_000;
/// How long the beginning of such a sequence can be.
const HEAD: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::terminal) enum Kind {
    Sixel,
    Iterm,
    Kitty,
}

#[derive(Debug, PartialEq)]
pub(in crate::terminal) enum Part<'a> {
    Text(Cow<'a, [u8]>),
    /// Without what begins and ends the sequence. Those of iTerm keep the
    /// name of the command.
    Picture(Kind, Vec<u8>),
}

#[derive(Default)]
pub(super) struct Reader {
    /// The end of the last output, if it can be the beginning of a picture.
    held: Vec<u8>,
    now: Option<(Kind, Vec<u8>)>,
}

enum Head {
    No,
    /// More bytes have to tell.
    Perhaps,
    Yes(Kind, usize),
}

fn head(bytes: &[u8]) -> Head {
    match bytes {
        [_] | [_, b'_' | b'P' | b']'] => Head::Perhaps,
        [_, b'_', b'G', ..] => Head::Yes(Kind::Kitty, 3),
        [_, b'P', rest @ ..] => {
            let number = |byte: &u8| byte.is_ascii_digit() || *byte == b';';
            match rest.iter().position(|byte| !number(byte)) {
                Some(at) if rest[at] == b'q' => Head::Yes(Kind::Sixel, 2),
                None if rest.len() < HEAD => Head::Perhaps,
                _ => Head::No,
            }
        }
        [_, b']', rest @ ..] => {
            for name in ["File=", "MultipartFile=", "FilePart=", "FileEnd"] {
                let name = format!("1337;{name}");
                if rest.starts_with(name.as_bytes()) {
                    return Head::Yes(Kind::Iterm, 2 + 5);
                }
                if name.as_bytes().starts_with(rest) {
                    return Head::Perhaps;
                }
            }
            Head::No
        }
        _ => Head::No,
    }
}

impl Reader {
    pub fn read<'a>(&mut self, bytes: &'a [u8]) -> Vec<Part<'a>> {
        if !self.held.is_empty() {
            let mut all = std::mem::take(&mut self.held);
            all.extend_from_slice(bytes);
            let parts = self.cut(&all).into_iter();
            let own = parts.map(|part| match part {
                Part::Text(text) => Part::Text(Cow::Owned(text.into_owned())),
                Part::Picture(kind, body) => Part::Picture(kind, body),
            });
            return own.collect();
        }
        self.cut(bytes)
    }

    fn cut<'a>(&mut self, mut bytes: &'a [u8]) -> Vec<Part<'a>> {
        let mut parts = vec![];
        while !bytes.is_empty() {
            let Some((kind, mut body)) = self.now.take() else {
                bytes = self.text(bytes, &mut parts);
                continue;
            };
            let bell = kind == Kind::Iterm;
            let ends = |byte: &u8| matches!(byte, 0x1b | 0x18 | 0x1a) || bell && *byte == 7;
            let Some(at) = bytes.iter().position(ends) else {
                keep(&mut body, bytes);
                self.now = Some((kind, body));
                break;
            };
            keep(&mut body, &bytes[..at]);
            bytes = &bytes[at..];
            match bytes {
                [0x1b] => {
                    self.held = bytes.to_vec();
                    self.now = Some((kind, body));
                    break;
                }
                [0x1b, b'\\', rest @ ..] | [0x07, rest @ ..] => {
                    bytes = rest;
                    if body.len() <= MOST {
                        parts.push(Part::Picture(kind, body));
                    }
                }
                // The program gave up on this one.
                [0x1b, ..] => {}
                _ => bytes = &bytes[1..],
            }
        }
        parts
    }

    /// Text up to the next picture. Gives what follows its head.
    fn text<'a>(&mut self, bytes: &'a [u8], parts: &mut Vec<Part<'a>>) -> &'a [u8] {
        let mut from = 0;
        let mut end = bytes.len();
        let mut rest = &bytes[end..];
        while let Some(at) = bytes[from..].iter().position(|byte| *byte == 0x1b) {
            let at = from + at;
            match head(&bytes[at..]) {
                Head::No => from = at + 1,
                Head::Perhaps => {
                    self.held = bytes[at..].to_vec();
                    end = at;
                    break;
                }
                Head::Yes(kind, len) => {
                    self.now = Some((kind, vec![]));
                    (end, rest) = (at, &bytes[at + len..]);
                    break;
                }
            }
        }
        if end > 0 {
            parts.push(Part::Text(Cow::Borrowed(&bytes[..end])));
        }
        rest
    }
}

/// One byte more than allowed tells that there was too much.
fn keep(body: &mut Vec<u8>, bytes: &[u8]) {
    let room = (MOST + 1).saturating_sub(body.len());
    body.extend_from_slice(&bytes[..bytes.len().min(room)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Part<'static> {
        Part::Text(Cow::Owned(text.as_bytes().to_vec()))
    }

    fn joined(parts: Vec<Part>) -> Vec<Part<'static>> {
        let mut out: Vec<Part<'static>> = vec![];
        for part in parts {
            match (out.last_mut(), part) {
                (Some(Part::Text(last)), Part::Text(more)) => last.to_mut().extend(&*more),
                (_, Part::Text(more)) => out.push(Part::Text(Cow::Owned(more.into_owned()))),
                (_, Part::Picture(kind, body)) => out.push(Part::Picture(kind, body)),
            }
        }
        out
    }

    #[test]
    fn pictures_come_out_of_the_text_wherever_it_was_cut() {
        let output = "a\x1b[31mb\x1b]0;title\x07\x1bP0;1q\"1;1#0~\x1b\\c\
            \x1b]1337;File=inline=1:QUJD\x07\x1b]1337;CurrentDir=/x\x07\
            \x1b_Ga=T;QUJD\x1b\\\x1bP$qm\x1b\\\x1b]1337;FileEnd\x1b\\end\x1b";
        let expected = [
            text("a\x1b[31mb\x1b]0;title\x07"),
            Part::Picture(Kind::Sixel, b"0;1q\"1;1#0~".to_vec()),
            text("c"),
            Part::Picture(Kind::Iterm, b"File=inline=1:QUJD".to_vec()),
            text("\x1b]1337;CurrentDir=/x\x07"),
            Part::Picture(Kind::Kitty, b"a=T;QUJD".to_vec()),
            text("\x1bP$qm\x1b\\"),
            Part::Picture(Kind::Iterm, b"FileEnd".to_vec()),
            text("end"),
        ];
        let bytes = output.as_bytes();
        let mut reader = Reader::default();
        assert_eq!(joined(reader.read(bytes)), expected);
        assert_eq!(reader.held, b"\x1b");
        for size in [1, 2, 3, 7] {
            let mut reader = Reader::default();
            let mut parts = vec![];
            for piece in bytes.chunks(size) {
                parts.extend(joined(reader.read(piece)));
            }
            assert_eq!(joined(parts), expected, "{size}");
        }
    }

    #[test]
    fn a_picture_without_end_does_not_swallow_the_rest() {
        let mut reader = Reader::default();
        assert_eq!(reader.read(b"\x1bPq~~\x1b[mtext"), [text("\x1b[mtext")]);
        assert_eq!(reader.read(b"\x1b_Gf=1\x18x"), [text("x")]);
        // Digits without end are no head.
        let long = format!("\x1bP{}", "1".repeat(100));
        assert_eq!(reader.read(long.as_bytes()), [text(&long)]);
    }
}
