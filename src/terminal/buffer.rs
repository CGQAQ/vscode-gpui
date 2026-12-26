//! What a terminal shows, with a number for every line. vt100 only knows rows
//! of the screen, and those change whenever output scrolls. A line keeps its
//! number until it falls out of the history, so a selection and the places of
//! commands stay where they are.
use super::{
    Replies,
    answers::Answers,
    echo::Echo,
    marks::Marks,
    pictures::{self, Part, Pictures},
    questions::Facts,
    record::Recording,
};
use gpui::{Pixels, Size};
use std::{ops::Range, sync::mpsc, time::Instant};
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
    /// How many lines to keep above the screen, as soon as that can change.
    lines: usize,
    /// Cells from one tab stop to the next.
    tab: u16,
    pub answers: Answers,
    pub record: Option<Recording>,
    pub pictures: Pictures,
    pub echo: Echo,
}

impl Buffer {
    pub fn new(rows: u16, cols: u16, lines: usize, input: mpsc::Sender<String>) -> Self {
        let replies = Replies {
            input,
            history: lines,
            cursor: None,
            rang: false,
            title: String::new(),
            told: false,
            prompt: Default::default(),
            marks: Marks::default(),
            anchors: Default::default(),
            kitty: Default::default(),
            console: false,
            facts: Default::default(),
            notes: Default::default(),
            reported: Default::default(),
        };
        Self {
            parser: Parser::new_with_callbacks(rows, cols, lines, replies),
            scan: Scan::default(),
            selection: (0, 0)..(0, 0),
            block: false,
            lines,
            tab: TAB,
            answers: Answers::default(),
            record: None,
            pictures: Pictures::default(),
            echo: Echo::default(),
        }
    }

    pub fn set_tab(&mut self, cells: u16) {
        self.tab = cells.max(1);
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        self.answers.resized();
        self.echo.forget();
        self.leave_console();
        if let Some(record) = &self.record {
            record.lock().unwrap().resized(rows, cols);
        }
        let screen = self.parser.screen_mut();
        let view = screen.scrollback();
        if cols < screen.size().1 {
            uncut(screen, cols);
        }
        screen.set_size(rows, cols);
        screen.set_scrollback(view);
        self.clear_selection();
    }

    /// Take a row out of the screen. Those below it move up, with all that is
    /// known about them.
    pub(super) fn remove_row(&mut self, row: u16) {
        self.echo.forget();
        self.print(format!("\x1b[{};1H\x1b[M", row + 1).as_bytes());
        let line = self.top() + Line::from(row);
        self.marks().removed(line);
        let told = self.parser.callbacks_mut();
        told.anchors.removed(line);
        told.prompt.removed(row);
    }

    /// Change how many lines there can be above the screen.
    pub fn keep(&mut self, lines: usize) {
        self.lines = lines.clamp(2, 100_000);
        self.settle();
    }

    /// Those lines are out of reach while a program has a screen of its own.
    fn settle(&mut self) {
        let lines = self.lines;
        if lines != self.callbacks().history && !self.screen().alternate_screen() {
            self.parser.callbacks_mut().history = lines;
            rebuild(self.parser.screen_mut(), lines, lines);
            self.trim();
        }
    }

    /// What programs can ask for: pictures, and the keyboard of Kitty.
    pub fn allow(&mut self, pictures: bool, kitty: bool, cell: Size<Pixels>) {
        let cell = (f32::from(cell.width), f32::from(cell.height));
        if !pictures {
            self.pictures.clear();
        }
        (self.pictures.on, self.pictures.cell) = (pictures, cell);
        let replies = self.parser.callbacks_mut();
        replies.kitty.on = kitty;
        replies.facts = Facts {
            pictures,
            cell: (cell.0.round() as u16, cell.1.round() as u16),
        };
    }

    /// What a program wants to know about keys.
    pub fn key_wishes(&self) -> u8 {
        let other = self.screen().alternate_screen();
        self.callbacks().kitty.flags(other)
    }

    /// Whether the console of Windows asked for all keys.
    pub fn console(&self) -> bool {
        self.callbacks().console
    }

    /// Whether the bell rang since the last call.
    pub fn rang(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().rang)
    }

    /// Whether a program told something about itself since the last call.
    pub fn told(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().told)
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

    pub fn reported(&mut self) -> &mut super::reported::Reported {
        &mut self.parser.callbacks_mut().reported
    }

    pub fn notes(&mut self) -> &mut super::notify::Notes {
        &mut self.parser.callbacks_mut().notes
    }

    pub fn process(&mut self, bytes: &[u8]) {
        for answer in self.answers.read(bytes, Instant::now()) {
            let _ = self.callbacks().input.send(answer);
        }
        if let Some(record) = &self.record {
            record.lock().unwrap().output(bytes);
        }
        if self.pictures.on {
            for part in self.pictures.read(bytes) {
                match part {
                    Part::Text(text) => self.print_from_console(&text),
                    Part::Picture(kind, body) => self.picture(kind, &body),
                }
            }
        } else {
            self.print(bytes);
        }
        self.settle_guesses(Instant::now());
    }

    /// Think about what the program will print for these keys.
    pub fn guess(&mut self, keys: &str, names: &str, now: Instant) {
        let top = self.top();
        self.echo.typed(self.parser.screen(), top, keys, names, now);
    }

    /// Compare that with what it did print.
    pub(super) fn settle_guesses(&mut self, now: Instant) {
        if !self.echo.waits() {
            return;
        }
        let (top, view) = (self.top(), self.screen().scrollback());
        self.screen_mut().set_scrollback(0);
        self.echo.settle(self.parser.screen(), top, now);
        self.screen_mut().set_scrollback(view);
    }

    /// Where the cursor goes with all guesses, in the newest rows.
    pub fn guessed_cursor(&self) -> Option<(u16, u16)> {
        let shown = self.echo.shown()?;
        let row = u16::try_from(shown.line.checked_sub(self.top())?).ok()?;
        (row < self.screen().size().0).then_some((row, shown.cursor))
    }

    /// The row in view that has guesses, in a screen of its own.
    pub fn guessed_row(&self) -> Option<(u16, Screen)> {
        let (shown, screen) = (self.echo.shown()?, self.screen());
        let (rows, cols) = screen.size();
        let row = u16::try_from(shown.line.checked_sub(self.view())?).ok()?;
        let text = screen.rows_formatted(0, cols).nth(row.into());
        let text = text.filter(|_| row < rows)?;
        let mut parser = Parser::new(row + 1, cols, 0);
        parser.process(format!("\x1b[{}H", row + 1).as_bytes());
        parser.process(&text);
        parser.process(&screen.attributes_formatted());
        for (col, letter) in shown.cells {
            let look = letter.map(|_| shown.style.code()).unwrap_or_default();
            let letter = letter.unwrap_or(' ');
            let text = format!("\x1b[{};{}H{look}{letter}", row + 1, col + 1);
            parser.process(text.as_bytes());
        }
        Some((row, parser.screen().clone()))
    }

    pub(super) fn print(&mut self, mut bytes: &[u8]) {
        let mut view = self.screen().scrollback();
        // A piece must not scroll by as many lines as there can be.
        let most = (self.callbacks().history - 1).min(256);
        while !bytes.is_empty() {
            let (len, cut) = self.scan.piece(bytes, most, self.tab != TAB);
            let (mut piece, rest) = bytes.split_at(len);
            bytes = rest;
            let other = self.screen().alternate_screen();
            // Above the newest rows, vt100 moves the view along with every
            // line that leaves the screen. One row up is enough to count them.
            let screen = self.parser.screen_mut();
            screen.set_scrollback(1);
            let history = screen.scrollback() == 1;
            if cut == Cut::Tab {
                piece = &piece[..len - 1];
            }
            self.parser.process(piece);
            if cut == Cut::Tab {
                self.tab();
            }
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
                self.parser.callbacks_mut().anchors.clear();
                self.parser.callbacks_mut().cursor = None;
                self.parser.callbacks_mut().kitty.reset();
                self.parser.callbacks_mut().console = false;
                self.pictures.clear();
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
        self.settle();
    }

    /// Go to the next tab stop. vt100 only knows the usual ones.
    fn tab(&mut self) {
        let (col, cols) = (self.screen().cursor_position().1, self.screen().size().1);
        let next = (col / self.tab + 1).saturating_mul(self.tab);
        let steps = next.min(cols - 1).saturating_sub(col);
        if steps > 0 {
            self.parser.process(format!("\x1b[{steps}C").as_bytes());
        }
    }

    /// Forget what is about lines that are no longer there.
    fn trim(&mut self) {
        let oldest = self.oldest();
        self.marks().trim(oldest);
        self.parser.callbacks_mut().anchors.trim(oldest);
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

    pub fn selection(&self) -> (Range<Spot>, bool) {
        (self.selection.clone(), self.block)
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

    /// The rows of the selection, each with its columns.
    pub fn selected_cells(&self) -> Vec<(Line, Range<u16>)> {
        let Range { start, end } = self.selection.clone();
        if start == end {
            return vec![];
        }
        let cols = self.screen().size().1;
        let rows = (start.0..=end.0).map(|line| {
            let from = if self.block || line == start.0 {
                start.1
            } else {
                0
            };
            let to = if self.block || line == end.0 {
                end.1
            } else {
                cols
            };
            (line, from..to)
        });
        rows.collect()
    }

    /// How many cells the longest line in view has, over all of its rows.
    pub fn longest(&mut self) -> usize {
        let view = self.view();
        let (rows, cols) = self.screen().size();
        let (mut most, mut line) = (0, view);
        while line < view + Line::from(rows) {
            let (first, last) = self.rows_of(line);
            let end = self.row(last, |screen, row| {
                let used = |col: &u16| {
                    screen
                        .cell(row, *col)
                        .is_some_and(vt100::Cell::has_contents)
                };
                (0..cols)
                    .rev()
                    .find(used)
                    .map_or(0, |col| usize::from(col) + 1)
            });
            most = most.max((last - first) as usize * usize::from(cols) + end);
            line = last + 1;
        }
        most
    }

    /// Read a row that can be out of view.
    pub fn row<T>(&mut self, line: Line, read: impl FnOnce(&Screen, u16) -> T) -> T {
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
        self.answers.typed();
        if let Some(record) = &self.record {
            record.lock().unwrap().typed(text);
        }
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
        self.echo.forget();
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
            self.pictures.clear();
            let lines = self.callbacks().history;
            rebuild(self.parser.screen_mut(), lines, 0);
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
    pub fn none() -> Self {
        Self {
            first: 0,
            range: (0, 0)..(0, 0),
            block: false,
        }
    }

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
pub(super) fn history_len(screen: &mut Screen) -> usize {
    let view = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let len = screen.scrollback();
    screen.set_scrollback(view);
    len
}

/// Change a screen without a word to the parser, which may be in the middle of
/// a sequence.
pub(super) fn apply(screen: &mut Screen, bytes: &[u8]) {
    let mut parser = Parser::new(1, 1, 0);
    *parser.screen_mut() = screen.clone();
    parser.process(bytes);
    *screen = parser.screen().clone();
}

/// Remove the wide letters that a narrower screen would cut in two. vt100 ends
/// the whole program when something is written over half a letter.
fn uncut(screen: &mut Screen, cols: u16) {
    let mut parser = Parser::new(1, 1, 0);
    std::mem::swap(parser.screen_mut(), screen);
    let other = parser.screen().alternate_screen();
    let attributes = parser.screen().attributes_formatted();
    // The screen that is not in use can come back, so it needs the same.
    for other in [!other, other] {
        parser.process(if other { b"\x1b[?47h" } else { b"\x1b[?47l" });
        let screen = parser.screen_mut();
        screen.set_scrollback(0);
        let rows = screen.size().0;
        let is_cut = |row: &u16| {
            screen
                .cell(*row, cols - 1)
                .is_some_and(vt100::Cell::is_wide)
        };
        let cut: Vec<_> = (0..rows).filter(is_cut).collect();
        if cut.is_empty() {
            continue;
        }
        let (row, col) = screen.cursor_position();
        let mut go = |steps: &[u8]| {
            parser.process(steps);
            parser.screen().cursor_position().0
        };
        // Rows can be counted from the first one that scrolls.
        let (top, bottom) = (go(b"\x1b[H"), go(b"\x1b[999H"));
        go(b"\x1b[?6l\x1b[m");
        for row in cut {
            go(format!("\x1b[{};{cols}H\x1b[X", row + 1).as_bytes());
        }
        if (top, bottom) != (0, rows - 1) {
            go(b"\x1b[?6h");
        }
        let row = row.saturating_sub(top);
        go(format!("\x1b[{};{}H", row + 1, col + 1).as_bytes());
    }
    parser.process(&attributes);
    std::mem::swap(parser.screen_mut(), screen);
}

/// Leave only the newest lines above the screen, in one that has room for
/// another number of them.
pub(super) fn rebuild(screen: &mut Screen, room: usize, left: usize) {
    let ((rows, cols), view) = (screen.size(), screen.scrollback());
    let mut fresh = Parser::new(rows, cols, room);
    for back in (1..=history_len(screen).min(left)).rev() {
        screen.set_scrollback(back);
        fresh.process(b"\x1b[m");
        if let Some(row) = screen.rows_formatted(0, cols).next() {
            fresh.process(&row);
        }
        // Go on in the next row like the text did, or begin one. Rows that
        // are older than the last change of the size can be shorter.
        let wide =
            back + 1 > usize::from(rows) || screen.cell(1, 0).is_some_and(vt100::Cell::is_wide);
        let col = fresh.screen().cursor_position().1;
        if !screen.row_wrapped(0) || col + u16::from(wide) < cols {
            fresh.process(b"\r\n");
        } else if back == 1 {
            fresh.process("漢".as_bytes());
        }
    }
    let up = fresh.screen().cursor_position().0;
    if up > 0 {
        fresh.process(format!("\x1b[m\x1b[{up}S").as_bytes());
    }
    screen.set_scrollback(0);
    fresh.process(&screen.state_formatted());
    fresh.screen_mut().set_scrollback(view);
    *screen = fresh.screen().clone();
}

/// Where vt100 has its tab stops.
const TAB: u16 = 8;

/// How many lines a terminal keeps above its screen, if nothing says more.
pub(super) const HISTORY: usize = 1000;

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
        let part = pictures::without(screen.contents_between(row, from, row, to));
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
    /// Something to read for the terminal, such as a title.
    Words,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    Plain,
    /// The terminal starts from nothing.
    Reset,
    /// All rows are empty now.
    Erased,
    /// It ends with a tab.
    Tab,
}

impl Scan {
    fn piece(&mut self, bytes: &[u8], most: usize, tabs: bool) -> (usize, Cut) {
        for (i, &byte) in bytes.iter().enumerate().take(most) {
            let state = self.state;
            self.state = match (state, byte) {
                (_, 0x1b) if i > 0 => return (i, Cut::Plain),
                (_, 0x1b) => State::Escape,
                (State::Text, b'\t') if tabs => return (i + 1, Cut::Tab),
                (State::Escape, b']' | b'P' | b'X' | b'^' | b'_') => State::Words,
                (State::Words, 0x07) => State::Text,
                (State::Words, _) => State::Words,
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
        (bytes.len().min(most), Cut::Plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HISTORY: usize = 3000;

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
    fn tab_stops_can_be_anywhere() {
        let mut b = buffer(4, 20);
        let text = b"a\tb\r\nabcd\t\x1b]0;x\ty\x07\te\r\n";
        b.process(text);
        assert_eq!(lines(&mut b, 0, 1), ["a       b", "abcd            e"]);
        b.set_tab(4);
        b.process(b"\x1b[2J\x1b[H");
        b.process(text);
        assert_eq!(lines(&mut b, 0, 1), ["a   b", "abcd        e"]);
        assert_eq!(b.callbacks().title, "xy");
        b.process(b"\t\t\t\t\t\t\t\tz");
        assert_eq!(lines(&mut b, 2, 2), ["                   z"]);
        assert_eq!(b.cursor_line(), 2);
    }

    #[test]
    fn a_smaller_screen_cuts_no_letters_in_two() {
        let mut b = buffer(4, 8);
        let text = "漢漢漢漢\r\nab漢漢c\x1b[2;4H";
        // Both screens have some, and one of them scrolls only in its middle.
        b.process(format!("{text}\x1b[?47h\x1b[H{text}\x1b[2;3r\x1b[?6h\x1b[31m").as_bytes());
        b.resize(4, 5);
        assert_eq!(b.screen().contents(), "漢漢\nab漢");
        assert_eq!(b.screen().cursor_position(), (1, 0));
        assert_eq!(b.screen().fgcolor(), vt100::Color::Idx(1));
        b.process(b"\x1b[1;5Hx\x1b[?6l\x1b[1;5Hx");
        assert_eq!(b.screen().contents(), "漢漢x\nab漢x");
        b.process(b"\x1b[?47l");
        assert_eq!(b.screen().cursor_position(), (1, 3));
        b.process(b"\x1b[1;5Hx\x1b[4;1H\r\n");
        assert_eq!(b.text((0, 0)..(1, 5)), format!("漢漢x{BREAK}ab漢"));
        b.scroll_to(0);
        b.resize(3, 4);
        assert_eq!(b.view(), 0);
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
    fn the_number_of_kept_lines_can_change() {
        let mut b = buffer(4, 8);
        for i in 0..50 {
            b.process(format!("\x1b[3{}m{i}\r\n", i % 8).as_bytes());
        }
        // Lines that need two rows, one of them with a wide letter at the end.
        b.process("abcdefghij\r\n1234567漢\r\nend\r\n\x1b[1mx\x1b[?2004h".as_bytes());
        let (top, all) = (b.top(), {
            b.select_all();
            b.selected().unwrap()
        });
        assert_eq!(top, 52);
        b.scroll_to(20);
        for lines in [5000, 40, 100] {
            b.keep(lines);
            assert_eq!((b.top(), b.view()), (top, 20));
            let oldest = if lines == 5000 { 0 } else { top - 40 };
            assert_eq!(b.oldest(), oldest);
            b.select_all();
            let kept = b.selected().unwrap();
            assert!(all.ends_with(&kept) && kept.starts_with(&oldest.to_string()));
            assert_eq!(
                b.row(33, |s, row| s.cell(row, 0).unwrap().fgcolor()),
                vt100::Color::Idx(1)
            );
            assert!(b.screen().bracketed_paste() && b.screen().bold());
        }
        // Less than a screen of older lines, and one of them goes on below. A
        // row from before the terminal became wider is a line of its own.
        for (cols, long) in [(8, "abcdefghij"), (5, "abcde\r\nfghij")] {
            let mut b = buffer(4, cols);
            b.process(b"one\r\nabcdefghij\r\n2\r\n3\r\n4");
            if cols < 8 {
                b.resize(4, 8);
            }
            b.keep(10);
            b.process(b"\r\n5");
            assert_eq!(b.oldest(), 0);
            b.select_all();
            let long = long.replace("\r\n", BREAK);
            let expected = ["one", &long, "2", "3", "4", "5"].join(BREAK);
            assert_eq!(b.selected().unwrap(), expected, "{cols}");
        }
    }

    #[test]
    fn few_lines_are_counted_as_well() {
        for wish in [0, 3] {
            let mut b = buffer(3, 8);
            b.keep(wish);
            let kept = wish.max(2) as Line;
            for i in 0..100 {
                b.process(format!("{i}\r\n\r\n\r\n").as_bytes());
            }
            assert_eq!((b.top(), b.oldest()), (298, 298 - kept));
            b.process(b"\x1b[?1049h");
            b.keep(50);
            assert_eq!(b.callbacks().history as Line, kept);
            b.process(b"\x1b[?1049l");
            assert_eq!(b.callbacks().history, 50);
            b.process(&b"x\r\n".repeat(60));
            assert_eq!((b.top(), b.oldest()), (358, 308));
        }
    }

    #[test]
    fn programs_choose_a_cursor_and_ring() {
        let mut b = buffer(3, 20);
        b.process(b"\x1b[4 q");
        assert_eq!(b.callbacks().cursor, super::super::cursor::wanted(4));
        assert!(b.callbacks().cursor.is_some() && !b.rang());
        for reset in [&b"\x1b[ q"[..], b"\x1b[0 q", b"\x1bc"] {
            b.process(b"\x1b[5 q\x07");
            b.process(reset);
            assert!(b.callbacks().cursor.is_none() && b.rang() && !b.rang());
        }
        // The end of a title is no bell.
        b.process(b"\x1b]0;title\x07");
        assert!(!b.rang());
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
