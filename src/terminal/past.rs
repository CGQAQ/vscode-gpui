//! The text of a terminal as a program would print it, with its colors. A new
//! terminal can begin with it.
use super::{buffer, pictures::Tile, *};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use vt100::{Cell, Color};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub rows: u16,
    pub cols: u16,
    pub text: String,
    /// Nothing old. It is about the shell that begins below.
    #[serde(skip)]
    is_note: bool,
}

impl Past {
    pub fn note(text: &str) -> Self {
        let size = PtySize::default();
        Self {
            rows: size.rows,
            cols: size.cols,
            text: text.to_owned(),
            is_note: true,
        }
    }

    pub(super) fn size(&self) -> PtySize {
        PtySize {
            rows: self.rows.clamp(2, 1000),
            cols: self.cols.clamp(2, 1000),
            ..Default::default()
        }
    }

    /// What a terminal with so many rows shows before its shell begins.
    pub(super) fn replay(&self, rows: u16, windows: bool) -> String {
        let end = match self.is_note {
            true => "",
            false => "\x1b[7m * \x1b[0;104m History restored \x1b[m\r\n",
        };
        let mut out = format!("{}\x1b[m\r\n{end}", self.text);
        // The console of Windows begins with an empty screen, and names the
        // rows of that one. So all of this has to be above the screen.
        if windows && !self.is_note {
            out += &"\r\n".repeat(usize::from(rows) - 1);
            out += "\x1b[H";
        }
        out
    }
}

/// The colors and shapes of a cell, for `m`. Empty for the usual ones.
fn style(cell: &Cell) -> String {
    let mut out = String::new();
    if Tile::of(cell).is_some() {
        return out;
    }
    for (on, number) in [
        (cell.bold(), 1),
        (cell.dim(), 2),
        (cell.italic(), 3),
        (cell.underline(), 4),
        (cell.inverse(), 7),
    ] {
        if on {
            let _ = write!(out, ";{number}");
        }
    }
    for (color, number) in [(cell.fgcolor(), 38), (cell.bgcolor(), 48)] {
        let _ = match color {
            Color::Default => Ok(()),
            Color::Idx(ix) => write!(out, ";{number};5;{ix}"),
            Color::Rgb(r, g, b) => write!(out, ";{number};2;{r};{g};{b}"),
        };
    }
    out
}

fn write_row(out: &mut String, screen: &Screen, row: u16) {
    let cells: Vec<_> = (0..u16::MAX)
        .map_while(|col| screen.cell(row, col))
        .collect();
    // The color of the letters does not show in a blank.
    let blank = |cell: &&Cell| {
        let empty = matches!(cell.contents(), "" | " ") && !cell.is_wide_continuation();
        let plain = !cell.underline() && !cell.inverse() && cell.bgcolor() == Color::Default;
        Tile::of(cell).is_some() || (empty && plain)
    };
    let end = cells.iter().rposition(|cell| !blank(cell));
    let end = end.map_or(0, |last| last + 1);
    let mut now = String::new();
    for cell in &cells[..end] {
        if cell.is_wide_continuation() {
            continue;
        }
        let next = style(cell);
        if next != now {
            let _ = write!(out, "\x1b[0{next}m");
            now = next;
        }
        out.push_str(match cell.contents() {
            _ if Tile::of(cell).is_some() => " ",
            "" => " ",
            text => text,
        });
    }
    if !now.is_empty() {
        out.push_str("\x1b[m");
    }
    // A long line goes on by itself in a terminal that is as wide.
    if end < cells.len() || !screen.row_wrapped(row) {
        out.push_str("\r\n");
    }
}

impl Buffer {
    /// The screen and so many lines above it.
    fn past(&mut self, lines: usize) -> String {
        let other = self.screen().alternate_screen();
        let screen = self.screen_mut();
        // What a program shows on a screen of its own ends with it.
        if other {
            buffer::apply(screen, b"\x1b[?47l");
        }
        let view = screen.scrollback();
        let mut out = String::new();
        for back in (1..=buffer::history_len(screen).min(lines)).rev() {
            screen.set_scrollback(back);
            write_row(&mut out, screen, 0);
        }
        screen.set_scrollback(0);
        for row in 0..screen.size().0 {
            write_row(&mut out, screen, row);
        }
        screen.set_scrollback(view);
        if other {
            buffer::apply(screen, b"\x1b[?47h");
        }
        out.truncate(out.trim_end_matches("\r\n").len());
        out
    }
}

impl Terminal {
    /// What a new terminal needs to show the same text again.
    pub fn past(&self, lines: usize) -> Past {
        // Nobody wants a prompt for each time that nothing happened.
        if let Some(past) = self.past.as_ref().filter(|_| self.untouched()) {
            return past.clone();
        }
        let mut buffer = self.buffer();
        let (rows, cols) = buffer.screen().size();
        Past {
            rows,
            cols,
            text: buffer.past(lines),
            is_note: false,
        }
    }

    /// All of it, above and on the screen.
    #[cfg(feature = "smoke")]
    pub fn all_text(&self) -> String {
        self.buffer().past(usize::MAX)
    }

    /// Nobody sees it for a while.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(there) = self.session.there() {
            there.far.leave();
        }
        self.dismiss_suggestions(cx);
        self.mouse.forget();
        self.end_record();
    }

    /// Stop the shell while no window has it.
    pub fn end(&mut self) {
        self.session.close();
    }

    /// It appears in a window, which can be another one than before.
    pub fn enter(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = &self.focus;
        cx.on_blur(focus, window, |this, _, cx| this.dismiss_suggestions(cx))
            .detach();
    }

    /// It moves to another window. The field to find text stays open.
    pub fn move_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enter(window, cx);
        self.renew_find(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(rows: u16, cols: u16) -> Buffer {
        Buffer::new(rows, cols, 100, mpsc::channel().0)
    }

    fn shown(buffer: &Buffer) -> Vec<String> {
        let (_, cols) = buffer.screen().size();
        let rows = buffer.screen().rows(0, cols);
        rows.map(|row| row.trim_end().to_owned()).collect()
    }

    #[test]
    fn text_comes_back_with_its_colors_and_long_lines() {
        let mut old = buffer(3, 10);
        old.process("one\r\n\x1b[1;31mred\x1b[m 漢字\r\n0123456789abc\r\n\r\n$ ".as_bytes());
        assert_eq!(old.past(0), "3456789abc"[7..].to_owned() + "\r\n\r\n$");
        let text = old.past(100);
        assert_eq!(
            text,
            "one\r\n\x1b[0;1;38;5;1mred\x1b[0m 漢字\r\n0123456789abc\r\n\r\n$"
        );
        // The line is one again if there is room for it.
        let mut new = buffer(6, 20);
        new.process(text.as_bytes());
        assert_eq!(
            shown(&new),
            ["one", "red 漢字", "0123456789abc", "", "$", ""]
        );
        let cell = new.screen().cell(1, 2).unwrap();
        assert!(cell.bold() && cell.fgcolor() == Color::Idx(1));
        assert!(!new.screen().cell(1, 3).unwrap().bold());
        assert_eq!(old.past(1), text[text.find("0123").unwrap()..]);
    }

    #[test]
    fn blanks_with_a_color_stay_and_others_go() {
        let mut old = buffer(3, 10);
        old.process(b"a  \x1b[44m  \x1b[33;49m  \r\n\x1b[4;7;38;2;1;2;3mx\x1b[m\x1b[K");
        assert_eq!(
            old.past(0),
            "a  \x1b[0;48;5;4m  \x1b[m\r\n\x1b[0;4;7;38;2;1;2;3mx\x1b[m"
        );
    }

    #[test]
    fn a_program_with_a_screen_of_its_own_is_not_part_of_it() {
        let mut old = buffer(3, 10);
        old.process(b"1\r\n2\r\n3\r\n$ edit\x1b[?1049h\x1b[2J\x1b[Hfile\x1b[3");
        assert_eq!(old.past(100), "1\r\n2\r\n3\r\n$ edit");
        // It goes on, even in the middle of a sequence.
        old.process(b";2Hx");
        assert_eq!(shown(&old), ["file", "", " x"]);
        old.process(b"\x1b[?1049l");
        assert_eq!(shown(&old), ["2", "3", "$ edit"]);
    }

    #[test]
    fn pictures_leave_empty_rows() {
        let mut old = buffer(5, 10);
        old.pictures.on = true;
        old.process(b"a\r\n\x1bPq\"1;1;20;40#1~\x1b\\\r\nb");
        let text = old.past(100);
        assert!(!text.contains('\u{10fffd}'));
        assert!(text.starts_with("a\r\n\r\n") && text.ends_with("\r\nb"));
    }

    #[test]
    fn a_new_shell_begins_below_the_old_text() {
        let past = Past {
            rows: 4,
            cols: 30,
            text: "$ ls\r\nfile\r\n$".into(),
            is_note: false,
        };
        for windows in [true, false] {
            let mut new = buffer(4, 30);
            new.process(past.replay(4, windows).as_bytes());
            if windows {
                assert_eq!(shown(&new), [""; 4]);
                assert_eq!(new.screen().cursor_position(), (0, 0));
            }
            new.process(b"$ ");
            assert_eq!(
                new.past(100)
                    .replace("\x1b[0;104m", "")
                    .replace("\x1b[0;7m", ""),
                "$ ls\r\nfile\r\n$\r\n * \x1b[0;48;5;12m History restored \x1b[m\r\n$"
            );
        }
        let odd = Past::default();
        assert_eq!((odd.size().rows, odd.size().cols), (2, 2));
    }
}
