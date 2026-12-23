//! What a terminal shows, with a number for every line. vt100 only knows rows
//! of the screen, and those change whenever output scrolls. A line keeps its
//! number until it falls out of the history, so a selection and the places of
//! commands stay where they are.
use super::{Replies, marks::Marks};
use std::{ops::Range, sync::mpsc};
use vt100::{Parser, Screen};

/// Counted from the first line that the terminal ever showed.
pub(super) type Line = u64;
pub(super) type Spot = (Line, u16);

/// Other programs on Windows expect these line breaks.
pub(super) const BREAK: &str = if cfg!(windows) { "\r\n" } else { "\n" };

pub(super) struct Buffer {
    parser: Parser<Replies>,
    scan: Scan,
    selection: Range<Spot>,
    /// The selection is a rectangle, from its first to its last column.
    block: bool,
}

impl Buffer {
    pub fn new(rows: u16, cols: u16, lines: usize, input: mpsc::Sender<String>) -> Self {
        let replies = Replies {
            input,
            prompt: Default::default(),
            marks: Marks::default(),
        };
        Self {
            parser: Parser::new_with_callbacks(rows, cols, lines, replies),
            scan: Scan::default(),
            selection: (0, 0)..(0, 0),
            block: false,
        }
    }

    pub fn screen(&self) -> &Screen {
        self.parser.screen()
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        self.parser.screen_mut()
    }

    pub fn callbacks(&self) -> &Replies {
        self.parser.callbacks()
    }

    pub fn marks(&mut self) -> &mut Marks {
        &mut self.parser.callbacks_mut().marks
    }

    pub fn process(&mut self, mut bytes: &[u8]) {
        let mut view = self.screen().scrollback();
        while !bytes.is_empty() {
            let (len, cut) = self.scan.piece(bytes);
            let (piece, rest) = bytes.split_at(len);
            bytes = rest;
            let other = self.screen().alternate_screen();
            // Above the newest rows, vt100 moves the view along with every
            // line that leaves the screen. One row up is enough to count them.
            let screen = self.parser.screen_mut();
            screen.set_scrollback(1);
            let history = screen.scrollback() == 1;
            self.parser.process(piece);
            if other != self.screen().alternate_screen() {
                self.clear_selection();
                view = 0;
                continue;
            }
            if other {
                continue;
            }
            if cut == Cut::Reset {
                let rows = self.screen().size().0;
                self.marks().restart(rows);
                self.clear_selection();
                view = 0;
                continue;
            }
            let forgot = std::mem::take(&mut self.marks().forgot);
            let screen = self.parser.screen_mut();
            let left = if history && !forgot {
                screen.scrollback().saturating_sub(1)
            } else {
                history_len(screen)
            };
            self.marks().top += left as Line;
            if forgot {
                view = 0;
            } else if view > 0 {
                view += left;
            }
            if cut == Cut::Erased {
                self.marks().erased();
            }
        }
        self.screen_mut().set_scrollback(view);
        self.trim();
    }

    /// Forget what is about lines that are no longer there.
    fn trim(&mut self) {
        let oldest = self.oldest();
        self.marks().trim(oldest);
        let Range { start, end } = &mut self.selection;
        if start.0 < oldest {
            *start = (oldest, if self.block { start.1 } else { 0 });
        }
        if *end <= *start {
            self.clear_selection();
        }
    }

    pub fn has_selection(&self) -> bool {
        !self.selection.is_empty()
    }

    pub fn clear_selection(&mut self) {
        self.select((0, 0)..(0, 0));
    }

    pub fn select(&mut self, range: Range<Spot>) {
        self.selection = range;
        self.block = false;
    }

    /// Everything in the rectangle between two corners.
    pub fn select_block(&mut self, a: Spot, b: Spot) {
        self.selection = (a.0.min(b.0), a.1.min(b.1))..(a.0.max(b.0), a.1.max(b.1));
        self.block = true;
        if a.1 == b.1 {
            self.clear_selection();
        }
    }

    /// The first line that can still be scrolled to.
    pub fn oldest(&mut self) -> Line {
        let top = self.marks().top;
        top - history_len(self.screen_mut()) as Line
    }

    /// The first line of the newest rows, which programs write to.
    pub fn top(&self) -> Line {
        self.callbacks().marks.top
    }

    pub fn newest(&self) -> Line {
        self.top() + Line::from(self.screen().size().0) - 1
    }

    /// The first line in view.
    pub fn view(&self) -> Line {
        self.top() - self.screen().scrollback() as Line
    }

    pub fn cursor_line(&self) -> Line {
        self.top() + Line::from(self.screen().cursor_position().0)
    }

    /// Show this line first, or as near to that as there are lines.
    pub fn scroll_to(&mut self, line: Line) {
        let back = self.top().saturating_sub(line);
        self.screen_mut().set_scrollback(back as usize);
    }

    pub fn select_lines(&mut self, first: Line, last: Line) {
        let cols = self.screen().size().1;
        self.select(if first <= last {
            (first, 0)..(last, cols)
        } else {
            (0, 0)..(0, 0)
        });
    }

    pub fn select_all(&mut self) {
        let (first, last) = (self.oldest(), self.newest());
        self.select_lines(first, last);
    }

    pub fn selected(&mut self) -> Option<String> {
        let Range { start, end } = self.selection.clone();
        if start == end {
            return None;
        }
        if !self.block {
            return Some(self.text(start..end));
        }
        let rows = (start.0..=end.0).map(|line| {
            let row = self.text((line, start.1)..(line, end.1));
            row.trim_end().to_owned()
        });
        Some(rows.collect::<Vec<_>>().join(BREAK))
    }

    /// Read a row that can be out of view.
    fn row<T>(&mut self, line: Line, read: impl FnOnce(&Screen, u16) -> T) -> T {
        let back = self.top().saturating_sub(line);
        let row = (line + back - self.top()) as u16;
        let screen = self.screen_mut();
        let view = screen.scrollback();
        screen.set_scrollback(back as usize);
        let value = read(screen, row);
        screen.set_scrollback(view);
        value
    }

    /// The rows of one line of output, which can be wider than the terminal.
    fn rows_of(&mut self, line: Line) -> (Line, Line) {
        let (oldest, newest) = (self.oldest(), self.newest());
        let (mut first, mut last) = (line, line);
        while first > oldest && self.row(first - 1, Screen::row_wrapped) {
            first -= 1;
        }
        while last < newest && self.row(last, Screen::row_wrapped) {
            last += 1;
        }
        (first, last)
    }

    pub fn whole_line(&mut self, line: Line) -> Range<Spot> {
        let (first, last) = self.rows_of(line);
        (first, 0)..(last, self.screen().size().1)
    }

    /// The word around a cell, or the space between words. A separator that
    /// was hit counts as a letter.
    pub fn word(&mut self, at: Spot, separators: &str) -> Option<Range<Spot>> {
        let (first, last) = self.rows_of(at.0);
        let cols = self.screen().size().1;
        let mut cells = vec![];
        for line in first..=last {
            self.row(line, |screen, row| {
                for col in 0..cols {
                    if let Some(cell) = screen.cell(row, col)
                        && !cell.is_wide_continuation()
                    {
                        let letter = cell.contents().chars().next().unwrap_or(' ');
                        let end = col + 1 + u16::from(cell.is_wide());
                        cells.push((letter, (line, col), (line, end)));
                    }
                }
            });
        }
        let hit = cells.iter().rposition(|(_, start, _)| *start <= at)?;
        let blank = cells[hit].0 == ' ';
        let joins = |cell: &(char, Spot, Spot)| match blank {
            true => cell.0 == ' ',
            false => !separators.contains(cell.0),
        };
        let before = cells[..hit].iter().rev().take_while(|cell| joins(cell));
        let after = cells[hit + 1..].iter().take_while(|cell| joins(cell));
        let start = before.last().unwrap_or(&cells[hit]).1;
        Some(start..after.last().unwrap_or(&cells[hit]).2)
    }

    pub fn text(&mut self, range: Range<Spot>) -> String {
        let top = self.top();
        text(self.screen_mut(), top, range, BREAK)
    }

    pub fn picked(&self) -> Picked {
        Picked {
            first: self.view(),
            range: self.selection.clone(),
            block: self.block,
        }
    }

    /// Input goes to the newest rows, and nothing is selected any more.
    pub fn typed(&mut self, text: &str) {
        self.screen_mut().set_scrollback(0);
        self.clear_selection();
        if text == "\r" && !self.screen().alternate_screen() {
            let (line, col) = (self.cursor_line(), self.screen().cursor_position().1);
            self.marks().entered(line, col);
        }
    }

    /// Leave only the line of the cursor. A console of Windows keeps its own
    /// positions, so there the line has to stay in its row.
    pub fn clear(&mut self, stay: bool) {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(0);
        let (row, col) = screen.cursor_position();
        let place = if stay { row } else { 0 };
        let mut steps = String::from("\x1b[m");
        if row > 0 && stay {
            steps += &format!("\x1b[{row};999H\x1b[1J");
        } else if row > 0 {
            steps += &format!("\x1b[1;1H\x1b[{row}M");
        }
        if place + 1 < screen.size().0 {
            steps += &format!("\x1b[{};1H\x1b[J", place + 2);
        }
        steps += &format!("\x1b[{};{}H", place + 1, col + 1);
        let mut steps = steps.into_bytes();
        steps.extend(screen.attributes_formatted());
        apply(screen, &steps);
        self.clear_selection();
        if !self.screen().alternate_screen() {
            forget(self.parser.screen_mut());
            let row = self.screen().cursor_position().0;
            let rows = self.screen().size().0;
            self.marks().cleared(rows, row);
        }
    }
}

/// The selection in the rows of a view.
pub(super) struct Picked {
    first: Line,
    range: Range<Spot>,
    block: bool,
}

impl Picked {
    pub fn contains(&self, row: u16, col: u16) -> bool {
        let line = self.first + Line::from(row);
        let Range { start, end } = &self.range;
        if self.block {
            return (start.0..=end.0).contains(&line) && (start.1..end.1).contains(&col);
        }
        self.range.contains(&(line, col))
    }
}

/// How many lines there are above the screen.
fn history_len(screen: &mut Screen) -> usize {
    let view = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let len = screen.scrollback();
    screen.set_scrollback(view);
    len
}

/// Change a screen without a word to the parser, which may be in the middle of
/// a sequence.
fn apply(screen: &mut Screen, bytes: &[u8]) {
    let mut parser = Parser::new(1, 1, 0);
    *parser.screen_mut() = screen.clone();
    parser.process(bytes);
    *screen = parser.screen().clone();
}

/// Remove the lines above the screen.
pub(super) fn forget(screen: &mut Screen) {
    let ((rows, cols), len) = (screen.size(), HISTORY);
    screen.set_scrollback(0);
    let mut fresh = Parser::new(rows, cols, len);
    fresh.process(&screen.state_formatted());
    *screen = fresh.screen().clone();
}

/// How many lines a terminal keeps above its screen.
pub(super) const HISTORY: usize = 3000;

/// Text without the empty ends of lines. A line that went on in the next row
/// is one line again.
pub(super) fn text(screen: &mut Screen, top: Line, range: Range<Spot>, lines: &str) -> String {
    let (start, end) = (range.start, range.end);
    let view = screen.scrollback();
    let rows = Line::from(screen.size().0);
    let mut parts: Vec<String> = vec![];
    let mut goes_on = false;
    for line in start.0..=end.0.min(top + rows - 1) {
        let back = top.saturating_sub(line);
        screen.set_scrollback(back as usize);
        if screen.scrollback() as Line != back {
            continue;
        }
        let row = (line + back - top) as u16;
        let from = if line == start.0 { start.1 } else { 0 };
        let to = if line == end.0 { end.1 } else { u16::MAX };
        let part = screen.contents_between(row, from, row, to);
        match parts.last_mut() {
            Some(last) if goes_on => last.push_str(&part),
            _ => parts.push(part),
        }
        goes_on = screen.row_wrapped(row);
    }
    screen.set_scrollback(view);
    parts.join(lines).replace('\u{a0}', " ")
}

/// Finds where output has to be cut, so that every piece either scrolls or
/// does something else to the lines.
#[derive(Default)]
struct Scan {
    state: State,
    number: u16,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    Text,
    Escape,
    Sequence,
    Mode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    Plain,
    /// The terminal starts from nothing.
    Reset,
    /// All rows are empty now.
    Erased,
}

impl Scan {
    /// So few that they can't scroll more than any history has lines.
    const MOST: usize = 256;

    fn piece(&mut self, bytes: &[u8]) -> (usize, Cut) {
        for (i, &byte) in bytes.iter().enumerate().take(Self::MOST) {
            let state = self.state;
            self.state = match (state, byte) {
                (_, 0x1b) if i > 0 => return (i, Cut::Plain),
                (_, 0x1b) => State::Escape,
                (State::Escape, b'[') => {
                    self.number = 0;
                    State::Sequence
                }
                (State::Escape, b'c') => {
                    self.state = State::Text;
                    return (i + 1, Cut::Reset);
                }
                (State::Sequence, b'0'..=b'9') => {
                    let digit = u16::from(byte - b'0');
                    self.number = self.number.saturating_mul(10).saturating_add(digit);
                    State::Sequence
                }
                (State::Sequence, b'J') if matches!(self.number, 2 | 3) => {
                    self.state = State::Text;
                    return (i + 1, Cut::Erased);
                }
                (State::Sequence, b'?') => State::Mode,
                // Another screen may begin or end here.
                (State::Mode, 0x40..=0x7e) => {
                    self.state = State::Text;
                    return (i + 1, Cut::Plain);
                }
                (State::Mode, _) => State::Mode,
                _ => State::Text,
            };
        }
        (bytes.len().min(Self::MOST), Cut::Plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(rows: u16, cols: u16) -> Buffer {
        Buffer::new(rows, cols, HISTORY, mpsc::channel().0)
    }

    fn lines(buffer: &mut Buffer, first: Line, last: Line) -> Vec<String> {
        let text = buffer.text((first, 0)..(last, 999));
        text.split(BREAK).map(str::to_owned).collect()
    }

    #[test]
    fn lines_keep_their_number_while_output_scrolls() {
        let mut b = buffer(4, 20);
        for i in 0..5000 {
            b.process(format!("\x1b[3{}mline {i}\x1b[0m\r\n", i % 8).as_bytes());
        }
        assert_eq!(b.top(), 4997);
        assert_eq!(b.oldest(), 1997);
        assert_eq!(lines(&mut b, 4990, 4991), ["line 4990", "line 4991"]);
        b.process(&b"x\r\n".repeat(1000));
        assert_eq!(b.top(), 5997);
        assert_eq!(lines(&mut b, 4999, 5000), ["line 4999", "x"]);
        // Programs may cut sequences anywhere.
        for byte in b"\x1b[31mred\x1b[0m\r\n\x1b]0;title\x07next\r\n" {
            b.process(&[*byte]);
        }
        assert_eq!(b.top(), 5999);
        assert_eq!(lines(&mut b, 6000, 6001), ["red", "next"]);
    }

    #[test]
    fn a_view_of_older_lines_and_a_selection_stay_where_they_are() {
        let mut b = buffer(3, 20);
        for i in 0..20 {
            b.process(format!("{i}\r\n").as_bytes());
        }
        b.scroll_to(5);
        assert_eq!((b.view(), b.top()), (5, 18));
        b.selection = (6, 0)..(7, 1);
        b.process(b"a\r\nb\r\nc\r\n");
        assert_eq!((b.view(), b.top()), (5, 21));
        assert_eq!(b.selected().unwrap(), format!("6{BREAK}7"));
        assert_eq!(b.view(), 5, "reading must not move the view");
        b.scroll_to(0);
        assert_eq!(b.view(), 0);
        b.scroll_to(99);
        assert_eq!(b.view(), 21);
        b.process(b"d\r\n");
        assert_eq!(b.view(), 22);
        // Lines fall out of the history, and the selection with them.
        b.process(&b"\r\n".repeat(HISTORY - 15));
        assert_eq!(b.oldest(), 7);
        assert_eq!(b.selected().unwrap(), "7");
        b.process(b"\r\n");
        assert_eq!(b.selected(), None);
    }

    #[test]
    fn copies_wrapped_lines_as_one_and_no_empty_ends() {
        let mut b = buffer(5, 6);
        b.process("abcdefgh\r\n  x \x1b[K\r\n\r\na\u{a0}b".as_bytes());
        b.select_all();
        let expected = ["abcdefgh", "  x ", "", "a b"].join(BREAK);
        assert_eq!(b.selected().unwrap(), expected);
        b.selection = (0, 2)..(1, 1);
        assert_eq!(b.selected().unwrap(), "cdefg");
        b.select_lines(3, 2);
        assert_eq!(b.selected(), None);
    }

    #[test]
    fn selects_words_lines_and_rectangles() {
        let mut b = buffer(4, 8);
        // The first line needs two rows.
        b.process("ab (cdefgh) \r\n\r\nü漢x  y\r\n".as_bytes());
        let word = |b: &mut Buffer, at| {
            let range = b.word(at, " ()").unwrap();
            b.select(range);
            b.selected().unwrap()
        };
        assert_eq!(word(&mut b, (0, 1)), "ab");
        assert_eq!(word(&mut b, (0, 5)), "cdefgh");
        assert_eq!(word(&mut b, (1, 1)), "cdefgh");
        assert_eq!(word(&mut b, (0, 3)), "(cdefgh");
        assert_eq!(word(&mut b, (0, 2)), " ");
        for col in 0..4 {
            assert_eq!(word(&mut b, (3, col)), "ü漢x");
        }
        assert_eq!(word(&mut b, (3, 4)), "  ");
        assert_eq!(b.whole_line(1), (0, 0)..(1, 8));
        assert_eq!(b.whole_line(2), (2, 0)..(2, 8));

        b.select_block((3, 6), (0, 1));
        assert!(b.has_selection());
        let expected = ["b (cd", "h)", "", "漢x"].join(BREAK);
        assert_eq!(b.selected().unwrap(), expected);
        let first = b.view();
        let hit = |b: &Buffer, (line, col): Spot| b.picked().contains((line - first) as u16, col);
        assert!(hit(&b, (first, 1)) && hit(&b, (3, 5)));
        assert!(!hit(&b, (first, 0)) && !hit(&b, (first, 6)));
        b.select_block((3, 6), (1, 6));
        assert!(!b.has_selection());
    }

    #[test]
    fn full_screen_programs_leave_the_lines_alone() {
        let mut b = buffer(3, 20);
        b.process(b"1\r\n2\r\n3\r\n4\r\n");
        let top = b.top();
        b.select_all();
        b.process(b"\x1b[?1049h\r\n\r\n\r\n\r\n\r\nfull");
        assert_eq!((b.top(), b.oldest()), (top, top));
        assert_eq!(b.selected(), None);
        b.select_all();
        b.process(b"\x1b[?1049l5\r\n6\r\n");
        assert_eq!(b.selected(), None);
        assert_eq!((b.top(), b.oldest()), (top + 2, 0));
        assert_eq!(lines(&mut b, 0, 5), ["1", "2", "3", "4", "5", "6"]);
    }

    #[test]
    fn erased_history_is_gone_but_the_screen_and_its_modes_stay() {
        let mut b = buffer(3, 20);
        b.process(b"1\r\n2\r\n3\r\n\x1b[?2004h\x1b[1m$ ls");
        b.scroll_to(0);
        b.process(b"\x1b[3J");
        assert_eq!((b.oldest(), b.top(), b.view()), (1, 1, 1));
        assert_eq!(lines(&mut b, 1, 3), ["2", "3", "$ ls"]);
        assert!(b.screen().bracketed_paste() && b.screen().bold());
        assert_eq!(b.screen().cursor_position(), (2, 4));
        b.process(b"\r\nnext\r\n");
        assert_eq!((b.oldest(), b.top()), (1, 3));
        // `clear` empties the screen first.
        b.process(b"\x1b[H\x1b[2J\x1b[3J$ ");
        assert_eq!(b.oldest(), b.top());
        let top = b.top();
        assert_eq!(lines(&mut b, top, top), ["$ "]);
        b.process(b"\r\n\r\n\r\n\x1bcnew");
        let top = b.top();
        assert_eq!(
            (b.oldest(), lines(&mut b, top, top)),
            (top, vec!["new".into()])
        );
    }

    #[test]
    fn clearing_keeps_the_line_of_the_cursor() {
        for (stay, row) in [(false, 0), (true, 3)] {
            let mut b = buffer(4, 20);
            b.process(b"1\r\n2\r\n3\r\n4\r\n5\r\n\x1b[31m$ \x1b[0mls -l\x1b[2D");
            let old = b.top();
            b.scroll_to(1);
            b.clear(stay);
            assert_eq!(b.screen().contents().trim_start(), "$ ls -l");
            assert_eq!(b.screen().cursor_position(), (row, 5));
            assert_eq!(
                b.screen().cell(row, 0).unwrap().fgcolor(),
                vt100::Color::Idx(1)
            );
            assert_eq!(b.oldest(), b.top());
            assert!(b.top() > old + 3, "numbers are not used twice");
            b.process(b"x");
            assert_eq!(b.screen().cell(row, 5).unwrap().contents(), "x");
        }
        // In the middle of the screen, and in the middle of a sequence.
        for (stay, row) in [(false, 0), (true, 1)] {
            let mut b = buffer(4, 20);
            b.process(b"1\r\n$ \r\nbelow\x1b[2;3H\x1b[3");
            b.clear(stay);
            b.process(b"4mx");
            assert_eq!(b.screen().contents().trim_start(), "$ x");
            let cell = b.screen().cell(row, 2).unwrap();
            assert_eq!(cell.fgcolor(), vt100::Color::Idx(4));
        }
    }
}
