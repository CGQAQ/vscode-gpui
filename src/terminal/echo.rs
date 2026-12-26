//! Shows what somebody types at once when the answers of a far computer take
//! their time, as the local echo of VS Code does. These are guesses: they are
//! drawn over what the program printed and never change it. As soon as the
//! program answers, its own text takes their place.
use super::{Terminal, buffer::Line};
use gpui::{Context, Task};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};
use vt100::Screen;

/// How long an answer can take at least.
const PATIENCE: Duration = Duration::from_millis(500);
/// The same for a key that nobody sees yet, so that very slow lines count, too.
const LONGEST: Duration = Duration::from_secs(3);
/// A shell can draw its line in several pieces. Only then a guess was wrong.
const DOUBT: Duration = Duration::from_millis(50);
/// How many answers say how slow the program is, and how many it takes.
const KEPT: usize = 24;
const ENOUGH: usize = 5;
/// Programs that nobody helps, unless the settings say something else.
pub const WITHOUT: [&str; 4] = ["vim", "vi", "nano", "tmux"];

/// How guesses look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Style {
    Bold,
    Dim,
    Italic,
    Underlined,
    Inverted,
    Color(u32),
}

impl Style {
    /// What makes a terminal write so.
    pub fn code(self) -> String {
        let number = match self {
            Self::Bold => 1,
            Self::Dim => 2,
            Self::Italic => 3,
            Self::Underlined => 4,
            Self::Inverted => 7,
            Self::Color(color) => {
                let [_, r, g, b] = color.to_be_bytes();
                return format!("\x1b[38;2;{r};{g};{b}m");
            }
        };
        format!("\x1b[{number}m")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Always,
    Never,
    /// Only for programs of other computers.
    Far,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rules {
    when: When,
    /// Milliseconds. Slower programs get guesses.
    slow: i64,
    /// Programs without guesses.
    without: Vec<String>,
    pub style: Style,
}

impl Rules {
    pub fn read(get: impl Fn(&str) -> Value) -> Self {
        let names = get("localEchoExcludePrograms");
        let names = names.as_array().map(|names| {
            let names = names.iter().filter_map(Value::as_str);
            names.map(str::to_lowercase).collect()
        });
        Self {
            when: match get("localEchoEnabled").as_str() {
                Some("on") => When::Always,
                Some("auto") => When::Far,
                _ => When::Never,
            },
            slow: get("localEchoLatencyThreshold").as_i64().unwrap_or(30),
            without: names.unwrap_or_else(|| WITHOUT.map(Into::into).into()),
            style: match get("localEchoStyle").as_str() {
                Some("bold") => Style::Bold,
                Some("dim") | None => Style::Dim,
                Some("italic") => Style::Italic,
                Some("underlined") => Style::Underlined,
                Some("inverted") => Style::Inverted,
                Some(color) => {
                    let color = gpui::Rgba::try_from(color).ok();
                    Style::Color(color.map_or(0xff_0000, |color| u32::from(color) >> 8))
                }
            },
        }
    }

    /// Whether one of the programs is a word of this name.
    fn leaves_out(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        let is_part = |ch: char| ch.is_alphanumeric() || ch == '_';
        self.without.iter().any(|program| {
            !program.is_empty()
                && name.match_indices(program.as_str()).any(|(at, _)| {
                    let after = name[at + program.len()..].chars().next();
                    !name[..at].ends_with(is_part) && !after.is_some_and(is_part)
                })
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Letter(char),
    Erase,
    Move,
}

/// What a key does to the row of the cursor.
#[derive(Debug)]
struct Guess {
    kind: Kind,
    from: u16,
    to: u16,
    since: Instant,
    /// Nobody sees it, or those after it, before the program shows that it was
    /// right. So the letters of a password never appear.
    hidden: bool,
}

/// The row that somebody types in, and how far they went there.
#[derive(Clone, Copy, Debug)]
struct Row {
    line: Line,
    start: u16,
    end: u16,
    /// The program has shown a letter.
    shows: bool,
    /// A hidden letter waits for that.
    asked: bool,
}

/// What is drawn over the text of a program.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    pub line: Line,
    /// Letters, or nothing where one is gone.
    pub cells: BTreeMap<u16, Option<char>>,
    pub cursor: u16,
    pub style: Style,
}

#[derive(Default)]
pub(super) struct Echo {
    rules: Option<Rules>,
    guesses: VecDeque<Guess>,
    row: Option<Row>,
    /// Nobody knows what the last keys do. The next output is about them.
    lost: bool,
    /// How long the last answers took, and which guesses were right.
    times: VecDeque<(Duration, bool)>,
    /// The program is slow enough.
    slow: bool,
    /// It is one of those without guesses.
    without: bool,
    doubt: Option<Instant>,
    last: Option<Instant>,
}

fn letter(screen: &Screen, row: u16, col: u16) -> Option<char> {
    screen.cell(row, col)?.contents().chars().next()
}

/// Whether something in the row of the cursor takes two cells.
fn is_wide(screen: &Screen, col: u16) -> bool {
    let cell = screen.cell(screen.cursor_position().0, col);
    cell.is_some_and(|cell| cell.is_wide() || cell.is_wide_continuation())
}

impl Echo {
    /// `far` is a program on another computer.
    pub fn follow(&mut self, rules: &Rules, far: bool) {
        let on = match rules.when {
            When::Always => true,
            When::Never => false,
            When::Far => far,
        };
        let rules = (on && rules.slow >= 0).then(|| rules.clone());
        if self.rules != rules {
            (self.rules, self.slow) = (rules, false);
            self.forget();
            self.judge();
        }
    }

    /// Whether the next output says something about guesses.
    pub fn waits(&self) -> bool {
        self.lost || !self.guesses.is_empty()
    }

    pub fn forget(&mut self) {
        self.guesses.clear();
        self.doubt = None;
        if let Some(row) = &mut self.row {
            row.asked = false;
        }
    }

    /// Something that nobody can guess the answer to.
    fn lose(&mut self) {
        self.lost = true;
        if let Some(row) = &mut self.row {
            (row.shows, row.asked) = (false, false);
        }
    }

    /// Text goes to the program, which calls itself `name`.
    pub fn typed(&mut self, screen: &Screen, top: Line, text: &str, name: &str, now: Instant) {
        let Some(rules) = &self.rules else {
            return;
        };
        self.without = rules.leaves_out(name);
        let ((row, col), (rows, cols)) = (screen.cursor_position(), screen.size());
        // Programs such as `less` wait for keys after a colon.
        let pages = (row, col) == (rows - 1, 1) && letter(screen, row, 0) == Some(':');
        if self.lost || pages || screen.alternate_screen() || text.is_empty() {
            return;
        }
        let line = top + Line::from(row);
        let at = self.guesses.back().map_or(col, |guess| guess.to);
        match &mut self.row {
            Some(known) if known.line == line => {
                known.start = known.start.min(col);
                known.end = known.end.max(at);
            }
            _ if !self.guesses.is_empty() => return self.lose(),
            known => {
                *known = Some(Row {
                    line,
                    start: col,
                    end: col,
                    shows: false,
                    asked: false,
                });
            }
        }
        self.last = Some(now);
        let mut rest = text;
        while !rest.is_empty() {
            let Some(row) = &mut self.row else {
                return;
            };
            let at = self.guesses.back().map_or(col, |guess| guess.to);
            let (kind, to, hidden);
            if let Some(after) = rest.strip_prefix('\u{7f}') {
                if at == 0 || is_wide(screen, at - 1) {
                    return self.lose();
                }
                rest = after;
                (kind, to, hidden) = (Kind::Erase, at - 1, at <= row.start);
                if !hidden {
                    row.end = row.end.saturating_sub(1);
                }
            } else if let Some(key) = rest.chars().next().filter(|ch| matches!(ch, ' '..='~')) {
                // The last column is about to begin the next row.
                if at + 1 >= cols || is_wide(screen, at) {
                    return self.lose();
                }
                rest = &rest[1..];
                (kind, to, hidden) = (Kind::Letter(key), at + 1, !row.shows && !row.asked);
                row.asked |= hidden;
                row.end = row.end.max(to);
            } else if let Some((back, words, times, after)) = moved(rest) {
                rest = after;
                let (start, end) = (row.start, row.end);
                let Some(target) = self.target(screen, at, back, words, times) else {
                    return self.lose();
                };
                if target == at {
                    continue;
                }
                (kind, to) = (Kind::Move, target);
                hidden = !(start..=end).contains(&target);
            } else {
                return self.lose();
            }
            self.guesses.push_back(Guess {
                kind,
                from: at,
                to,
                since: now,
                hidden,
            });
        }
    }

    /// Where the cursor goes, as the row looks with all guesses.
    fn target(&self, screen: &Screen, at: u16, back: bool, words: bool, times: u16) -> Option<u16> {
        let (row, cols) = (screen.cursor_position().0, screen.size().1);
        let step = if back { -1 } else { 1 };
        let mut to = i32::from(at);
        if words {
            let cells = self.cells(usize::MAX);
            let read = |col: i32| {
                let col = u16::try_from(col).ok()?;
                let known = cells.get(&col).copied();
                known.unwrap_or_else(|| letter(screen, row, col))
            };
            for _ in 0..times.min(cols) {
                to = word_end(read, to, back);
            }
        } else {
            to += step * i32::from(times);
        }
        let to = u16::try_from(to).ok()?;
        (to < cols).then_some(to)
    }

    /// What the first guesses do to the row.
    fn cells(&self, count: usize) -> BTreeMap<u16, Option<char>> {
        let mut cells = BTreeMap::new();
        for guess in self.guesses.iter().take(count) {
            match guess.kind {
                Kind::Letter(letter) => cells.insert(guess.from, Some(letter)),
                Kind::Erase => cells.insert(guess.to, None),
                Kind::Move => None,
            };
        }
        cells
    }

    /// The program printed something. The row says how many guesses were right.
    pub fn settle(&mut self, screen: &Screen, top: Line, now: Instant) {
        if self.guesses.is_empty() {
            self.lost = false;
            return;
        }
        if screen.alternate_screen() {
            self.lost = false;
            return self.forget();
        }
        let (row, col) = screen.cursor_position();
        let is_here = self
            .row
            .is_some_and(|known| known.line == top + Line::from(row));
        let mut right = 0;
        if is_here && !screen.hide_cursor() {
            let mut letters = BTreeMap::new();
            for (ix, guess) in self.guesses.iter().enumerate() {
                match guess.kind {
                    Kind::Letter(letter) => drop(letters.insert(guess.from, letter)),
                    // The shell can offer something else behind the cursor.
                    Kind::Erase => letters.retain(|col, _| *col < guess.to),
                    Kind::Move => {}
                }
                let mut all = letters.iter();
                let reads = |(col, wanted): (&u16, &char)| {
                    letter(screen, row, *col).unwrap_or(' ') == *wanted
                };
                if guess.to == col && all.all(reads) {
                    right = ix + 1;
                }
            }
        }
        if right == 0 {
            let waits = is_here && self.guesses.front().is_some_and(|guess| guess.from == col);
            if waits && !screen.hide_cursor() {
                self.doubt = None;
            } else if self.lost {
                self.lost = false;
                self.forget();
            } else {
                self.doubt.get_or_insert(now);
            }
            return;
        }
        for guess in self.guesses.drain(..right) {
            if guess.hidden
                && matches!(guess.kind, Kind::Letter(_))
                && let Some(row) = &mut self.row
            {
                (row.shows, row.asked) = (true, false);
            }
            self.times.push_back((now - guess.since, true));
        }
        self.doubt = None;
        self.last = Some(now);
        self.judge();
    }

    /// Whether the program is so slow that guesses help.
    fn judge(&mut self) {
        while self.times.len() > KEPT {
            self.times.pop_front();
        }
        let Some(rules) = &self.rules else {
            return;
        };
        if rules.slow == 0 {
            self.slow = true;
            return;
        }
        let right = self.times.iter().filter(|(_, right)| *right);
        let mut right: Vec<_> = right.map(|(time, _)| *time).collect();
        if self.times.len() <= ENOUGH || right.len() * 10 <= self.times.len() * 3 {
            return;
        }
        right.sort();
        let usual = right[right.len() / 2].as_millis() as i64;
        if usual >= rules.slow {
            self.slow = true;
        } else if usual * 2 < rules.slow {
            self.slow = false;
        }
    }

    /// Give up guesses that nobody answers. This returns when to look again.
    pub fn look(&mut self, now: Instant) -> Option<Duration> {
        let guess = self.guesses.front()?;
        let (first, hidden) = (guess.since, guess.hidden);
        let right = self.times.iter().filter(|(_, right)| *right);
        let longest = right.map(|(time, _)| *time).max().unwrap_or_default();
        let last = self.last.unwrap_or(first);
        let end = match self.doubt {
            Some(doubt) => doubt + DOUBT,
            None if hidden => last + LONGEST,
            None => last + PATIENCE.max(longest * 3 / 2),
        };
        if now < end {
            return Some(end - now);
        }
        if self.doubt.is_some() {
            self.times.push_back((now - first, false));
            if let Some(row) = &mut self.row {
                row.shows = false;
            }
            self.judge();
        }
        self.forget();
        None
    }

    pub fn shown(&self) -> Option<Shown> {
        let rules = self.rules.as_ref()?;
        if !self.slow || self.without {
            return None;
        }
        let count = self.guesses.iter().take_while(|guess| !guess.hidden);
        let count = count.count();
        Some(Shown {
            line: self.row?.line,
            cells: self.cells(count),
            cursor: self.guesses.get(count.checked_sub(1)?)?.to,
            style: rules.style,
        })
    }
}

/// A key that moves the cursor: back or forward, by words, how often, and what
/// comes after it.
fn moved(text: &str) -> Option<(bool, bool, u16, &str)> {
    let rest = text.strip_prefix('\u{1b}')?;
    let direction = |rest: &str| match rest.as_bytes().first()? {
        b'D' | b'b' => Some(true),
        b'C' | b'f' => Some(false),
        _ => None,
    };
    if rest.starts_with(['b', 'f']) {
        return Some((direction(rest)?, true, 1, &rest[1..]));
    }
    if let Some(rest) = rest
        .strip_prefix('O')
        .filter(|rest| rest.starts_with(['C', 'D']))
    {
        return Some((direction(rest)?, false, 1, &rest[1..]));
    }
    let rest = rest.strip_prefix('[')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let times = rest[..digits].parse().unwrap_or(1).max(1);
    let rest = &rest[digits..];
    let by_words = rest.strip_prefix(";3").or(rest.strip_prefix(";5"));
    let (words, rest) = (by_words.is_some(), by_words.unwrap_or(rest));
    let moves = rest.starts_with(['C', 'D']);
    moves.then(|| Some((direction(rest)?, words, times, &rest[1..])))?
}

/// The next end of a word, or its start on the way back.
fn word_end(read: impl Fn(i32) -> Option<char>, mut at: i32, back: bool) -> i32 {
    let mut inside = false;
    if back {
        at -= 1;
    }
    while at >= 0 {
        let Some(letter) = read(at) else {
            return at;
        };
        if letter.is_ascii_alphanumeric() {
            inside = true;
        } else if inside {
            break;
        }
        at += if back { -1 } else { 1 };
    }
    if back { at + 1 } else { at }
}

/// Waits until a guess is too old.
pub(super) type Watch = Option<Task<()>>;

impl Terminal {
    pub(super) fn watch_guesses(&mut self, cx: &mut Context<Self>) {
        let next = self.buffer().echo.look(Instant::now());
        self.guesses = next.map(|time| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(time).await;
                let _ = this.update(cx, |this, cx| {
                    this.watch_guesses(cx);
                    cx.notify();
                });
            })
        });
    }

    /// Whether it would help here, once the program is slow.
    #[cfg(feature = "smoke")]
    pub fn has_echo(&self) -> bool {
        self.buffer().echo.rules.is_some()
    }

    #[cfg(feature = "smoke")]
    pub fn awaits_echo(&self) -> bool {
        self.buffer().echo.waits()
    }

    /// What the guesses add to the text.
    #[cfg(feature = "smoke")]
    pub fn guessed(&self) -> Option<(String, u16)> {
        let shown = self.buffer().echo.shown()?;
        let text = shown.cells.values().map(|cell| cell.unwrap_or(' '));
        Some((text.collect(), shown.cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::buffer::Buffer;
    use serde_json::json;
    use std::sync::mpsc;

    struct Shell {
        buffer: Buffer,
        now: Instant,
    }

    fn rules(value: Value) -> Rules {
        Rules::read(|key| value[key].clone())
    }

    impl Shell {
        fn new(value: Value) -> Self {
            let mut buffer = Buffer::new(5, 20, 10, mpsc::channel().0);
            buffer.echo.follow(&rules(value), false);
            let mut shell = Self {
                buffer,
                now: Instant::now(),
            };
            shell.says("$ ");
            shell
        }

        /// One that always shows guesses.
        fn slow() -> Self {
            Self::new(json!({"localEchoEnabled": "on", "localEchoLatencyThreshold": 0}))
        }

        fn wait(&mut self, time: u64) {
            self.now += Duration::from_millis(time);
        }

        fn says(&mut self, text: &str) {
            self.buffer.print(text.as_bytes());
            self.buffer.settle_guesses(self.now);
        }

        fn typed(&mut self, text: &str) {
            self.buffer.guess(text, "bash", self.now);
        }

        fn shown(&self) -> Option<(String, u16)> {
            let shown = self.buffer.echo.shown()?;
            let text = shown.cells.values().map(|cell| cell.unwrap_or('_'));
            Some((text.collect(), shown.cursor))
        }

        fn sees(&self, text: &str, cursor: u16) {
            assert_eq!(self.shown(), Some((text.into(), cursor)));
        }
    }

    #[test]
    fn letters_show_after_the_program_has_shown_one() {
        let mut shell = Shell::slow();
        shell.typed("l");
        shell.typed("s");
        assert_eq!(shell.shown(), None);
        shell.says("l");
        shell.sees("s", 4);
        shell.typed(" -a");
        shell.sees("s -a", 7);
        shell.says("s ");
        shell.sees("-a", 7);
        // It may use other colors, or draw all of it again.
        shell.says("\x1b[1;1H\x1b[32m$\x1b[m ls \x1b[36m-a\x1b[m");
        assert_eq!(shell.shown(), None);
        assert!(shell.buffer.echo.guesses.is_empty());
    }

    #[test]
    fn a_password_never_shows() {
        let mut shell = Shell::slow();
        shell.typed("a");
        shell.says("a");
        shell.typed("b");
        shell.sees("b", 4);
        shell.says("b");
        shell.typed("\r");
        shell.says("\r\nPassword: ");
        for letter in ["o", "p", "e", "n"] {
            shell.typed(letter);
            assert_eq!(shell.shown(), None);
        }
        // Nothing comes back, so they are forgotten.
        shell.wait(2999);
        assert_eq!(
            shell.buffer.echo.look(shell.now),
            Some(Duration::from_millis(1))
        );
        shell.wait(1);
        assert_eq!(shell.buffer.echo.look(shell.now), None);
        assert!(shell.buffer.echo.guesses.is_empty());
        shell.typed("s");
        assert_eq!(shell.shown(), None);

        // What somebody sees goes sooner.
        shell.says("s");
        shell.typed("u");
        shell.sees("u", 12);
        shell.wait(500);
        assert_eq!(shell.buffer.echo.look(shell.now), None);
        assert_eq!(shell.shown(), None);
    }

    #[test]
    fn letters_go_and_the_cursor_moves() {
        let mut shell = Shell::slow();
        shell.typed("g");
        shell.says("g");
        shell.typed("it st\x7f\x7f");
        shell.sees("it __", 6);
        // Two words, and back into the first one.
        shell.typed("log\x1bb\x1b[1;5D\x1b[2C");
        shell.sees("it log", 4);
        shell.says("it st\x08 \x08\x08 \x08log\x1b[3D\x1b[4D");
        shell.sees("", 4);
        shell.says("\x1b[2C");
        assert_eq!(shell.shown(), None);
        // The prompt is not ours, so nobody knows whether these keys go there.
        shell.typed("\x1b[D\x1b[D");
        shell.sees("", 2);
        shell.typed("\x1bOD");
        shell.sees("", 2);
        shell.typed("\x7f");
        shell.sees("", 2);
        assert!(shell.buffer.echo.guesses.iter().any(|guess| guess.hidden));
    }

    #[test]
    fn guesses_are_drawn_over_a_copy_of_the_row() {
        let mut shell = Shell::slow();
        shell.typed("a");
        shell.says("\x1b[32ma");
        shell.typed("bc\x7f");
        let (row, screen) = shell.buffer.guessed_row().unwrap();
        assert_eq!((row, screen.contents().trim_end()), (0, "$ ab"));
        let cell = |col| screen.cell(0, col).unwrap();
        assert!(!cell(2).dim() && cell(3).dim());
        assert_eq!(cell(3).fgcolor(), cell(2).fgcolor());
        assert_eq!(shell.buffer.guessed_cursor(), Some((0, 4)));
        assert_eq!(shell.buffer.screen().contents(), "$ a");
        // The line can move while its answer is on the way.
        shell.says(&"\r\n".repeat(6));
        shell.buffer.screen_mut().set_scrollback(1);
        assert!(shell.buffer.guessed_row().is_none());
        shell.buffer.screen_mut().set_scrollback(2);
        assert_eq!(shell.buffer.guessed_row().unwrap().0, 0);
        assert_eq!(shell.buffer.guessed_cursor(), None);
        shell.buffer.resize(6, 20);
        assert_eq!(shell.shown(), None);
        for (style, code) in [
            (Style::Bold, "\x1b[1m"),
            (Style::Inverted, "\x1b[7m"),
            (Style::Color(0x12_34ff), "\x1b[38;2;18;52;255m"),
        ] {
            assert_eq!(style.code(), code);
        }
    }

    #[test]
    fn a_wrong_guess_goes_after_a_moment() {
        let mut shell = Shell::slow();
        shell.typed("a");
        shell.says("a");
        shell.typed("bc");
        // The shell is only half done.
        shell.says("\r$ ");
        shell.says("\x1b[?25l\r");
        shell.sees("bc", 5);
        shell.wait(20);
        shell.says("$ abc\x1b[?25h");
        assert_eq!(shell.shown(), None);
        assert_eq!(shell.buffer.echo.doubt, None);

        shell.typed("d");
        shell.says("\r\nA message\r\n$ ");
        shell.sees("d", 6);
        assert_eq!(shell.buffer.echo.look(shell.now), Some(DOUBT));
        shell.wait(50);
        assert_eq!(shell.buffer.echo.look(shell.now), None);
        assert_eq!(shell.shown(), None);
        // The next letter has to prove itself again.
        shell.typed("e");
        assert_eq!(shell.shown(), None);
    }

    #[test]
    fn nobody_guesses_what_other_keys_do() {
        let mut shell = Shell::slow();
        shell.typed("a");
        shell.says("a");
        for key in ["\t", "\x1b[A", "\x12", "ä", "\x1b[200~x", "\r"] {
            shell.typed(key);
            shell.typed("b");
            assert_eq!(shell.shown(), None, "{key:?}");
            assert!(shell.buffer.echo.lost);
            shell.says("\r$ a");
            assert!(!shell.buffer.echo.lost);
            shell.typed("b");
            shell.says("b");
            shell.says("\x08 \x08");
        }
        // Letters before such a key can still be right.
        shell.typed("bc\t");
        shell.sees("bc", 5);
        shell.says("b");
        shell.sees("c", 5);
        shell.says("comes");
        assert_eq!(shell.shown(), None);
        assert!(!shell.buffer.echo.lost && shell.buffer.echo.doubt.is_none());
        // The end of the row, a pager and a program with its own screen.
        shell.says("\r$ ");
        shell.typed(&"x".repeat(19));
        assert!(shell.buffer.echo.lost);
        for text in ["\x1b[2J\x1b[5;1H:", "\x1b[?1049h$ "] {
            shell.says(text);
            shell.typed("q");
            assert!(shell.buffer.echo.guesses.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn only_slow_programs_get_guesses() {
        let mut shell = Shell::new(json!({"localEchoEnabled": "on"}));
        let type_ten = |shell: &mut Shell, time: u64| {
            shell.says("\r\x1b[K$ ");
            for _ in 0..10 {
                shell.typed("a");
                shell.wait(time);
                shell.says("a");
            }
            shell.typed("b");
            let shown = shell.shown().is_some();
            shell.says("b");
            shown
        };
        assert!(!type_ten(&mut shell, 5));
        assert!(!type_ten(&mut shell, 40));
        assert!(type_ten(&mut shell, 40));
        // Between half of the time and all of it, nothing changes.
        type_ten(&mut shell, 20);
        type_ten(&mut shell, 20);
        assert!(type_ten(&mut shell, 20));
        type_ten(&mut shell, 5);
        assert!(!type_ten(&mut shell, 5));
    }

    #[test]
    fn settings_say_where_and_how() {
        let usual = rules(json!({}));
        assert_eq!(
            (usual.when, usual.slow, usual.style),
            (When::Never, 30, Style::Dim)
        );
        for (name, left_out) in [
            ("vim", true),
            ("~/work - Vi", true),
            ("/usr/bin/nano:x", true),
            ("vimium", false),
            ("evil", false),
            ("", false),
        ] {
            assert_eq!(usual.leaves_out(name), left_out, "{name}");
        }
        for (style, wanted) in [
            ("inverted", Style::Inverted),
            ("#0f8", Style::Color(0x00_ff88)),
            ("#123456", Style::Color(0x12_3456)),
            ("pink", Style::Color(0xff_0000)),
        ] {
            assert_eq!(rules(json!({ "localEchoStyle": style })).style, wanted);
        }
        let mut echo = Echo::default();
        for (when, slow, far, on) in [
            ("on", 30, false, true),
            ("on", -1, false, false),
            ("auto", 30, false, false),
            ("auto", 30, true, true),
            ("off", 0, true, false),
        ] {
            let value = json!({"localEchoEnabled": when, "localEchoLatencyThreshold": slow});
            echo.follow(&rules(value), far);
            assert_eq!(echo.rules.is_some(), on, "{when} {slow} {far}");
        }
    }
}
