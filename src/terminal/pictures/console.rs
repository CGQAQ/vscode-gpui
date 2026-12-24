//! The console of Windows prints for a screen of its own. It does not know
//! that a picture takes rows, so its cursor is above ours after one. When it
//! says where something goes, this finds the row that it means.
use super::{Buffer, Range, Tile};
use std::sync::Arc;
use vt100::Parser;

/// No sequence that is of interest here has more numbers.
const LONGEST: usize = 32;

/// The screen as the console has it, without the rows of pictures.
pub(super) struct Console {
    parser: Parser,
    /// The end of the last output, if it can belong to a sequence.
    held: Vec<u8>,
}

#[derive(Debug, PartialEq)]
enum Found {
    Nothing,
    /// More bytes have to tell.
    Perhaps(usize),
    Moves(Range<usize>),
    Clears(Range<usize>),
}

/// The first sequence that names a row or clears the screen.
fn find(bytes: &[u8]) -> Found {
    let mut from = 0;
    while let Some(at) = bytes[from..].iter().position(|byte| *byte == 0x1b) {
        let at = from + at;
        from = at + 1;
        let body = match &bytes[from..] {
            [] | [b'['] => return Found::Perhaps(at),
            [b'[', body @ ..] => body,
            _ => continue,
        };
        let number = |byte: &&u8| byte.is_ascii_digit() || **byte == b';';
        let len = body.iter().take_while(number).count();
        let whole = at..at + len + 3;
        match body.get(len) {
            None if len < LONGEST => return Found::Perhaps(at),
            Some(b'H' | b'f' | b'd') => return Found::Moves(whole),
            Some(b'J') if body[..len] == *b"2" => return Found::Clears(whole),
            _ => {}
        }
    }
    Found::Nothing
}

impl Buffer {
    /// Call this before a picture appears that the console does not know.
    pub(super) fn begin_console(&mut self, number: u32) {
        // Programs with a screen of their own say themselves where things go.
        if self.screen().alternate_screen() {
            return;
        }
        if let Some(shown) = Arc::make_mut(&mut self.pictures.shown).get_mut(&number) {
            shown.takes_rows = true;
        }
        if self.pictures.console.is_some() {
            return;
        }
        let screen = self.screen();
        let (rows, cols) = screen.size();
        let mut parser = Parser::new(rows, cols, 0);
        parser.process(&screen.state_formatted());
        self.pictures.console = Some(Console {
            parser,
            held: vec![],
        });
    }

    /// The console prints its whole screen again when its size changes. Take
    /// the rows away first that only we have, so that all others are where it
    /// puts them.
    pub(in crate::terminal) fn leave_console(&mut self) {
        let Some(console) = self.pictures.console.take() else {
            return;
        };
        if self.screen().alternate_screen() {
            return;
        }
        let mut ahead = self.ahead(&console);
        let (mut row, col) = self.screen().cursor_position();
        let cols = self.screen().size().1;
        for at in (0..row).rev() {
            let cell = |col| self.screen().cell(at, col).and_then(Tile::of);
            let only_ours = |tile: Tile| tile.row > 0 && self.pictures.takes_rows(tile);
            if ahead <= 0 || !(0..cols).filter_map(cell).any(only_ours) {
                continue;
            }
            self.remove_row(at);
            (ahead, row) = (ahead - 1, row - 1);
        }
        self.print(format!("\x1b[{};{}H", row + 1, col + 1).as_bytes());
    }

    /// How many rows our cursor is below the one of the console.
    fn ahead(&self, console: &Console) -> i32 {
        let row = |screen: &vt100::Screen| i32::from(screen.cursor_position().0);
        row(self.screen()) - row(console.parser.screen())
    }

    pub(in crate::terminal) fn print_from_console(&mut self, bytes: &[u8]) {
        let Some(mut console) = self.pictures.console.take() else {
            return self.print(bytes);
        };
        let mut all = std::mem::take(&mut console.held);
        all.extend_from_slice(bytes);
        let mut rest = &all[..];
        while !rest.is_empty() {
            let found = find(rest);
            let (text, hit) = match &found {
                Found::Nothing => (rest.len(), rest.len()),
                Found::Perhaps(at) => (*at, rest.len()),
                Found::Moves(range) | Found::Clears(range) => (range.start, range.end),
            };
            let (text, hit, after) = (&rest[..text], &rest[text..hit], &rest[hit..]);
            console.parser.process(text);
            self.print(text);
            rest = after;
            if self.screen().alternate_screen() {
                console.parser.process(hit);
                self.print(hit);
                continue;
            }
            let ahead = self.ahead(&console);
            match found {
                Found::Perhaps(_) => console.held = hit.to_vec(),
                Found::Moves(_) => {
                    console.parser.process(hit);
                    let (row, col) = console.parser.screen().cursor_position();
                    self.go_to(i32::from(row) + ahead, col);
                }
                Found::Clears(_) => {
                    // Both begin again with an empty screen.
                    self.print(hit);
                    let (row, col) = console.parser.screen().cursor_position();
                    self.go_to(row.into(), col);
                    return self.print(rest);
                }
                // Both are at the lower edge now, and stay together.
                Found::Nothing if ahead == 0 => return,
                Found::Nothing => {}
            }
        }
        self.pictures.console = Some(console);
    }

    /// The console can have room below where we have none.
    fn go_to(&mut self, row: i32, col: u16) {
        let last = i32::from(self.screen().size().0) - 1;
        let more = (row - last).clamp(0, last);
        let lines = "\n".repeat(more as usize);
        let (row, col) = (row.clamp(0, last) + 1, col + 1);
        let below = match more {
            0 => String::new(),
            _ => format!("\x1b[{};1H{lines}", last + 1),
        };
        self.print(format!("{below}\x1b[{row};{col}H").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const PICTURE: &str = "\x1b]1337;File=inline=1;width=2;height=3:";

    fn buffer(rows: u16) -> Buffer {
        let mut buffer = Buffer::new(rows, 20, 100, mpsc::channel().0);
        buffer.pictures.on = true;
        buffer.pictures.through_console = true;
        buffer.pictures.cell = (10., 20.);
        buffer
    }

    fn show(buffer: &mut Buffer) {
        use base64::prelude::*;
        let file = BASE64_STANDARD.encode(super::super::tests::png(20, 60));
        buffer.process(format!("{PICTURE}{file}\x07").as_bytes());
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        let (_, cols) = buffer.screen().size();
        let rows = buffer.screen().rows(0, cols);
        rows.map(super::super::without).collect()
    }

    #[test]
    fn finds_what_names_a_row() {
        assert_eq!(find(b"a\x1b[31mb\x1b[12;3Hc"), Found::Moves(7..14));
        assert_eq!(find(b"\x1b[H"), Found::Moves(0..3));
        assert_eq!(find(b"\x1b[J\x1b[2J"), Found::Clears(3..7));
        assert_eq!(find(b"a\x1b[12;"), Found::Perhaps(1));
        assert_eq!(find(b"a\x1b"), Found::Perhaps(1));
        assert_eq!(find(b"\x1b[?25l\x1b]0;H\x07\x1b[K"), Found::Nothing);
    }

    #[test]
    fn what_is_typed_below_a_picture_stays_there() {
        let mut buffer = buffer(10);
        buffer.process(b"$ show\r\n");
        show(&mut buffer);
        // The console thinks that this is its third row.
        buffer.process(b"\r\n$ ");
        assert_eq!(buffer.screen().cursor_position(), (4, 2));
        for piece in ["\x1b[3;3Hab\x1b[3;", "4Hc", "\x1b[4;1Hnext", "\x1b[1dx"] {
            buffer.process(piece.as_bytes());
        }
        assert_eq!(
            rows(&buffer)[..6],
            ["$ show", "", "    x", "", "$ ac", "next"]
        );
    }

    #[test]
    fn both_come_together_at_the_lower_edge() {
        let mut buffer = buffer(6);
        buffer.process(b"$ show\r\n");
        show(&mut buffer);
        // Our screen has no row for the last one yet.
        buffer.process(b"\r\none\x1b[5;1Htwo");
        assert_eq!(rows(&buffer)[2..], ["", "one", "", "two"]);
        assert!(buffer.pictures.console.is_some());
        buffer.process(b"\r\nthree");
        assert!(buffer.pictures.console.is_none());
        buffer.process(b"\x1b[6;1Hend");
        assert_eq!(rows(&buffer)[2..], ["one", "", "two", "endee"]);
    }

    #[test]
    fn an_empty_screen_is_the_same_for_both() {
        let mut buffer = buffer(10);
        show(&mut buffer);
        buffer.process(b"\r\ntext\x1b[H\x1b[2Jnew\x1b[2;1Hnext");
        assert!(buffer.pictures.console.is_none());
        assert_eq!(rows(&buffer)[..3], ["new", "next", ""]);
    }

    #[test]
    fn other_screens_and_sizes_need_no_help() {
        let mut buffer = buffer(10);
        show(&mut buffer);
        buffer.process(b"\r\n$ \x1b[?1049h\x1b[2;1Hedit\x1b[?1049l");
        assert_eq!(buffer.screen().cursor_position(), (3, 2));
        buffer.process(b"\x1b[2;3Hx");
        assert_eq!(rows(&buffer)[3], "$ x");
    }

    #[test]
    fn a_new_size_leaves_the_rows_of_the_console() {
        let mut buffer = buffer(10);
        buffer.process(b"\x1b]633;A\x07$ \x1b]633;B\x07show\r\n\x1b]633;C\x07");
        show(&mut buffer);
        buffer.process(b"\r\nshown\r\n\x1b]633;D;0\x07\x1b]633;A\x07$ \x1b]633;B\x07next");
        assert_eq!(buffer.screen().cursor_position(), (5, 6));
        buffer.resize(9, 20);
        assert_eq!(buffer.screen().cursor_position(), (3, 6));
        assert_eq!(rows(&buffer)[..5], ["$ show", "", "shown", "$ next", ""]);
        let command = buffer.marks().commands()[0].clone();
        assert_eq!(command.output_rows(), Some(1..3));
        let line = buffer.callbacks().prompt.line(buffer.screen()).unwrap();
        assert_eq!(line.text, "next");
        // The console prints all of it again, and needs no help any more.
        buffer.process(b"\x1b[H$ show\x1b[K\r\n\x1b[K\r\nshown\x1b[K\r\n$ next\x1b[K");
        assert!(buffer.pictures.console.is_none());
        assert_eq!(rows(&buffer)[..5], ["$ show", "", "shown", "$ next", ""]);
    }
}
