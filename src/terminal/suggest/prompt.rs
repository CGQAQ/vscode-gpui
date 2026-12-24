//! What is typed at the prompt, as it is on the screen between the marks of the
//! shell. Never made up from keys, and nothing else of the screen is read.
use super::super::Position;
use vt100::{Cell, Color, Screen};

#[derive(Default)]
pub(in crate::terminal) struct Prompt {
    start: Option<Position>,
    anchor: String,
    /// The whole prompt, how many cells it has, and in which size of screen.
    whole: (String, u16),
    size: (u16, u16),
    right: Option<u16>,
    generation: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::terminal) struct Line {
    /// Counts the prompts, because two of them can have the same text.
    pub generation: u64,
    /// With the text that the shell suggests by itself.
    pub text: String,
    /// All places are bytes.
    pub cursor: usize,
    /// Where the suggestion of the shell begins.
    pub ghost: Option<usize>,
}

/// What a look at the prompt finds.
#[derive(Debug, PartialEq)]
pub(super) enum Seen {
    At(Line),
    /// The shell is drawing.
    Busy,
    /// A program runs, or the prompt is out of sight.
    Gone,
}

impl Prompt {
    fn anchor(screen: &Screen, row: u16, col: u16) -> String {
        // A zero-column prompt has no prefix. Use the preceding row to
        // distinguish a hard newline that scrolled at the bottom of the PTY.
        let top = if col == 0 { row.saturating_sub(1) } else { row };
        let text = screen.contents_between(top, 0, row, col);
        // After a new size the console of Windows leaves out spaces at the end.
        text.trim_end_matches(' ').to_owned()
    }

    pub fn osc(&mut self, screen: &Screen, params: &[&[u8]]) {
        match params {
            [b"633" | b"133", b"B", ..] => {
                let (row, col) = screen.cursor_position();
                self.start = Some((row, col));
                self.anchor = Self::anchor(screen, row, col);
                let first = first_row(screen, row);
                self.size = screen.size();
                let cells = (row - first).saturating_mul(self.size.1);
                let whole = screen.contents_between(first, 0, row, col);
                self.whole = (whole.trim_end().to_owned(), cells.saturating_add(col));
                self.generation = self.generation.wrapping_add(1);
                self.right = None;
            }
            [b"633", b"H", ..] => self.right = Some(screen.cursor_position().1),
            [b"633" | b"133", b"A" | b"C" | b"D" | b"E" | b"F", ..] => self.start = None,
            _ => {}
        }
    }

    /// A row of the screen went away, and those below it moved up.
    pub fn removed(&mut self, gone: u16) {
        if let Some((row, _)) = &mut self.start {
            *row -= u16::from(*row > gone);
        }
    }

    /// Whether the shell ever told where a prompt is.
    pub fn known(&self) -> bool {
        self.generation > 0
    }

    pub fn line(&self, screen: &Screen) -> Option<Line> {
        match self.look(screen) {
            Seen::At(line) => Some(line),
            _ => None,
        }
    }

    pub(super) fn look(&self, screen: &Screen) -> Seen {
        if self.start.is_none() || screen.alternate_screen() || screen.scrollback() != 0 {
            Seen::Gone
        } else if screen.hide_cursor() {
            Seen::Busy
        } else {
            self.read(screen).map_or(Seen::Gone, Seen::At)
        }
    }

    /// Where the command begins now.
    fn find(&self, screen: &Screen) -> Option<Position> {
        let (start_row, start_col) = self.start?;
        let row = screen.cursor_position().0;
        if self.right.is_none() && screen.size() != self.size {
            let found = self.find_whole(screen);
            if found.is_some() {
                return found;
            }
        }
        // The prompt may scroll up while typing a wrapped command. Follow only
        // soft wraps, stopping at any hard newline.
        let mut first = start_row.min(row);
        if (first..row).any(|r| !screen.row_wrapped(r)) {
            return None;
        }
        while Self::anchor(screen, first, start_col) != self.anchor {
            if first == 0 || !screen.row_wrapped(first - 1) {
                return None;
            }
            first -= 1;
        }
        Some((first, start_col))
    }

    /// The same prompt can take other rows after a new size.
    fn find_whole(&self, screen: &Screen) -> Option<Position> {
        let (whole, cells) = &self.whole;
        let (row, col) = screen.cursor_position();
        let first = first_row(screen, row);
        let width = screen.size().1;
        let (mut down, mut at) = (cells / width, cells % width);
        if at == 0 && first + down > row {
            (down, at) = (down.checked_sub(1)?, width);
        }
        let text = screen.contents_between(first, 0, row, col);
        text.starts_with(whole).then_some((first + down, at))
    }

    fn read(&self, screen: &Screen) -> Option<Line> {
        let (first, start_col) = self.find(screen)?;
        let (row, col) = screen.cursor_position();
        let (height, width) = screen.size();
        if first == row && col < start_col {
            return None;
        }
        let mut last = row;
        while last + 1 < height && screen.row_wrapped(last) {
            last += 1;
        }
        let mut cursor = None;
        let mut text = String::new();
        let mut cells = vec![];
        for r in first..=last {
            let from = if r == first { start_col } else { 0 };
            let to = if r == first && first == last {
                self.right.filter(|&end| end > col).unwrap_or(width)
            } else {
                width
            };
            for c in from..to {
                if (r, c) == (row, col) {
                    cursor = Some((text.len(), cells.len()));
                }
                let cell = screen.cell(r, c)?;
                if cell.is_wide_continuation() {
                    continue;
                }
                cells.push((text.len(), cell));
                let value = cell.contents();
                text.push_str(if value.is_empty() { " " } else { value });
                if text.len() > 16384 {
                    return None;
                }
            }
            if row == r && col == to {
                cursor = Some((text.len(), cells.len()));
            }
        }
        let (cursor, at) = cursor?;
        text.truncate(cursor.max(text.trim_end_matches(' ').len()));
        if text.encode_utf16().count() > 4096 {
            return None;
        }
        let ghost = ghost(&cells, at).map(|ix| cells[ix].0);
        Some(Line {
            generation: self.generation,
            ghost: ghost.filter(|&at| at < text.len()),
            text,
            cursor,
        })
    }
}

/// The row that a line begins with, if it goes on in others.
fn first_row(screen: &Screen, row: u16) -> u16 {
    let rows = (0..row).rev();
    row - rows.take_while(|&row| screen.row_wrapped(row)).count() as u16
}

impl Line {
    pub fn prefix(&self) -> &str {
        &self.text[..self.cursor]
    }

    /// What someone typed, without the suggestion of the shell.
    pub fn typed(&self) -> &str {
        &self.text[..self.ghost.unwrap_or(self.text.len())]
    }

    /// For recordings, with a bar where the cursor is and the suggestion of
    /// the shell in brackets.
    pub fn with_cursor(&self) -> String {
        let typed = self.typed();
        let at = self.cursor.min(typed.len());
        let mut text = format!("{}|{}", &typed[..at], &typed[at..]);
        if let Some(ghost) = self.ghost.filter(|ghost| *ghost < self.text.len()) {
            text += &format!("[{}]", &self.text[ghost..]);
        }
        text
    }

    /// VS Code counts the letters of a command in UTF-16.
    pub fn place(&self, units: usize) -> Option<usize> {
        let mut seen = 0;
        for (index, ch) in self.text.char_indices() {
            if seen == units {
                return Some(index);
            }
            seen += ch.len_utf16();
        }
        (seen == units).then_some(self.text.len())
    }
}

type Style = (Color, Color, [bool; 5]);

fn style(cell: &Cell) -> Style {
    let marks = [
        cell.bold(),
        cell.dim(),
        cell.italic(),
        cell.underline(),
        cell.inverse(),
    ];
    (cell.fgcolor(), cell.bgcolor(), marks)
}

fn blank(cell: &Cell) -> bool {
    cell.contents().trim().is_empty()
}

/// Which cell a suggestion of the shell begins with. VS Code decides this in
/// the same way: it is dim or italic, or has a style of its own.
fn ghost(cells: &[(usize, &Cell)], cursor: usize) -> Option<usize> {
    let faint = |cell: &Cell| cell.dim() || cell.italic();
    let typed = cells[..cursor].iter().rev().find(|(_, cell)| !blank(cell));
    let (_, typed) = typed?;
    let after = &cells[cursor..];
    if !faint(typed) {
        let mut near = after.iter().take_while(|(_, cell)| cell.has_contents());
        if let Some(at) = near.position(|(_, cell)| faint(cell)) {
            return Some(cursor + at);
        }
    }
    let (_, last) = after.iter().rev().find(|(_, cell)| !blank(cell))?;
    let own = style(last);
    let same = |(_, cell): &&(usize, &Cell)| style(cell) == own;
    // Text that looks like what was typed is part of the command.
    if cells[..cursor].iter().any(|cell| same(&cell)) {
        return None;
    }
    let first = after.iter().position(|cell| same(&cell))?;
    let gap = cells[..cursor + first].iter().rev();
    let gap = gap.take_while(|(_, cell)| blank(cell)).count();
    if first > 1 && gap >= 5 {
        // This is a prompt at the right edge.
        return None;
    }
    let count = after.iter().filter(same).count();
    let run = after[first..].iter().take_while(same).count();
    (run == count).then_some(cursor + first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::buffer::Buffer;

    fn parser(width: u16) -> Buffer {
        let (input, _) = std::sync::mpsc::channel();
        Buffer::new(5, width, 50, input)
    }

    fn line(parser: &Buffer) -> Option<Line> {
        parser.callbacks().prompt.line(parser.screen())
    }

    #[test]
    fn captures_only_echoed_input_at_a_marked_prompt() {
        let mut p = parser(12);
        p.process(b"secret\r\n");
        assert!(line(&p).is_none() && !p.callbacks().prompt.known());
        p.process(b"\x1b]633;A\x07$ \x1b]633;");
        assert!(line(&p).is_none());
        p.process(b"B\x07git ");
        assert!(p.callbacks().prompt.known());
        assert_eq!(line(&p).unwrap().text, "git ");
        p.process("🐈 --version\x1b[2D".as_bytes());
        let command = line(&p).unwrap();
        assert_eq!(command.text, "git 🐈 --version");
        assert_eq!(command.prefix(), "git 🐈 --versi");
        assert_eq!(command.place(6), Some("git 🐈".len()));
        assert_eq!(command.place(5), None);
        p.process(b"\x1b]633;C\x07password:");
        assert!(line(&p).is_none());
        p.process(b"\r\n\x1b]633;B\x07cmd\r\nunmarked");
        assert!(line(&p).is_none());
    }

    #[test]
    fn a_prompt_stays_known_when_the_console_prints_it_again() {
        let mut p = parser(24);
        p.process(b"$ \x1b]633;B\x07");
        p.resize(4, 24);
        p.process(b"\x1b[?25l\x1b[H$\x1b[K\r\n\x1b[K\r\n\x1b[K\x1b[1;3H\x1b[?25h");
        assert_eq!(line(&p).unwrap().text, "");
        p.process(b"git");
        assert_eq!(line(&p).unwrap().text, "git");
        p.process(b"\x1b[H>\x1b[1;6H");
        assert!(line(&p).is_none());
    }

    #[test]
    fn a_long_prompt_stays_known_when_its_rows_change() {
        let mut p = parser(24);
        p.process(b"old\r\nlong/path/to/it $ \x1b]633;B\x07git st");
        assert_eq!(line(&p).unwrap().text, "git st");
        // Now it takes two rows, and later three with the command.
        p.resize(5, 12);
        p.process(b"\x1b[Hold\x1b[K\r\nlong/path/to/it $ git st\x1b[K");
        let command = line(&p).unwrap();
        assert_eq!((command.text.as_str(), command.cursor), ("git st", 6));
        p.process(b"atus\x1b[2D");
        assert_eq!(line(&p).unwrap().prefix(), "git stat");
        p.resize(5, 9);
        p.process(b"\x1b[H\x1b[Jlong/path/to/it $");
        assert!(line(&p).is_none());
        p.process(b" ");
        assert_eq!(line(&p).unwrap().text, "");
        p.process(b"\x1b[H\x1b[Jlong/other/to/it $ ");
        assert!(line(&p).is_none());
    }

    #[test]
    fn the_end_of_a_long_prompt_is_enough_after_clearing() {
        let mut p = parser(12);
        p.process(b"old\r\nlong/path/to/it $ \x1b]633;B\x07");
        p.resize(4, 12);
        assert_eq!(line(&p).unwrap().text, "");
        p.process(b"\x1b[H\x1b[J/it $ git");
        assert_eq!(line(&p).unwrap().text, "git");
    }

    #[test]
    fn excludes_right_prompts_and_invalidates_identical_commands_across_prompts() {
        let mut p = parser(24);
        p.process(b"$ \x1b]633;B\x07git\x1b[14G\x1b]633;H\x07clock\x1b]633;I\x07\x1b[6G");
        let first = line(&p).unwrap();
        assert_eq!(first.text, "git");
        p.process(b"\r\n$ \x1b]633;B\x07git");
        assert_ne!(first, line(&p).unwrap());
        let look = |p: &Buffer| p.callbacks().prompt.look(p.screen());
        p.process(b"\x1b[?25l");
        assert_eq!(look(&p), Seen::Busy);
        p.process(b"\x1b[?25h\x1b[?1049h");
        assert_eq!(look(&p), Seen::Gone);
    }

    #[test]
    fn finds_what_the_shell_suggests() {
        let ghost = |text: &str| {
            let mut p = parser(60);
            p.process(format!("$ \x1b]633;B\x07{text}").as_bytes());
            let line = line(&p).unwrap();
            (line.typed().to_owned(), line.text)
        };
        let both = |typed: &str, text: &str| (typed.to_owned(), text.to_owned());
        // fish, the plugin of zsh and PSReadLine.
        let dim = ghost("git \x1b[2mstatus\x1b[0m\x1b[6D");
        assert_eq!(dim, both("git ", "git status"));
        let grey = ghost("\x1b[32mgit\x1b[39m st\x1b[38;5;8matus --short\x1b[39m\x1b[13D");
        assert_eq!(grey, both("git st", "git status --short"));
        let colors = ghost("\x1b[33mls\x1b[39m \x1b[36mfile\x1b[39m\x1b[7D");
        assert_eq!(colors.0, "ls file");
        let plain = ghost("git status\x1b[6D");
        assert_eq!(plain, both("git status", "git status"));
        let right = ghost("ls\x1b[30G\x1b[31m12:30\x1b[0m\x1b[5G");
        assert_eq!(right.0, right.1);
        assert_eq!(ghost("\x1b[2mtype here\x1b[0m\x1b[9D").0, "type here");
    }
}
