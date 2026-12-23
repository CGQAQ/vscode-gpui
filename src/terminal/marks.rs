//! Where commands ran in a terminal. Shells with integration tell where their
//! prompts, commands and output begin. In all others, the line where Enter was
//! pressed is taken for a command.
use super::buffer::{Line, Spot, text};
use vt100::Screen;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    prompt: Line,
    /// Where the typed text begins.
    input: Option<Spot>,
    output: Option<Line>,
    end: Line,
    text: Option<String>,
    pub code: Option<i32>,
    pub folder: Option<String>,
}

impl Command {
    pub fn text(&self) -> &str {
        self.text.as_deref().unwrap_or_default()
    }

    #[cfg(test)]
    pub fn ran(text: &str, code: Option<i32>, folder: &str) -> Self {
        Self {
            text: Some(text.into()),
            code,
            folder: Some(folder.into()),
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub(super) struct Marks {
    /// The number of the first row of the screen.
    pub top: Line,
    /// The lines above the screen were removed.
    pub forgot: bool,
    /// Whether the shell tells about its commands.
    told: bool,
    now: Option<Command>,
    done: Vec<Command>,
    /// Lines where Enter was pressed.
    guesses: Vec<Line>,
    folder: Option<String>,
    /// All folders the shell was in, the last one at the end.
    folders: Vec<String>,
    news: News,
}

/// Commands that ended, and folders the shell went to, since the workbench
/// asked last.
#[derive(Debug, Default, PartialEq)]
pub struct News {
    pub commands: Vec<String>,
    /// How each command ended, if the shell knows it.
    pub codes: Vec<Option<i32>>,
    pub folders: Vec<String>,
}

/// At least this many letters are before the cursor when a prompt waits.
const PROMPT: u16 = 2;

impl Marks {
    /// Take a report of the shell. The newest rows have to be in view.
    pub fn osc(&mut self, screen: &mut Screen, params: &[&[u8]]) {
        if screen.alternate_screen() {
            return;
        }
        let (row, col) = screen.cursor_position();
        let line = self.top + Line::from(row);
        match params {
            [b"633" | b"133", b"A", ..] => self.prompt_at(line),
            [b"633" | b"133", b"B", ..] => {
                self.told = true;
                if self.now.is_none() {
                    self.prompt_at(line);
                }
                if let Some(now) = &mut self.now {
                    now.input = Some((line, col));
                }
            }
            [b"633", b"E", command, ..] => {
                if let Some(now) = &mut self.now {
                    now.text = Some(unescape(command));
                }
            }
            [b"633" | b"133", b"C", ..] => {
                let top = self.top;
                if let Some(now) = &mut self.now {
                    now.output = Some(line);
                    if let (None, Some(input)) = (&now.text, now.input) {
                        let typed = text(screen, top, input..(line, col), "\n");
                        now.text = Some(typed.trim_end().to_owned());
                    }
                }
            }
            [b"633" | b"133", b"D", rest @ ..] => self.finish(line, rest.first().copied()),
            [b"633", b"P", property, ..] => {
                if let Some(folder) = unescape(property).strip_prefix("Cwd=") {
                    self.enter(folder.to_owned());
                }
            }
            [b"9", b"9", folder @ ..] => {
                let folder = String::from_utf8_lossy(&folder.join(&b';')).into_owned();
                self.enter(folder.trim_matches('"').to_owned());
            }
            _ => {}
        }
    }

    fn prompt_at(&mut self, line: Line) {
        self.now = Some(Command {
            prompt: line,
            folder: self.folder.clone(),
            ..Default::default()
        });
    }

    fn finish(&mut self, line: Line, code: Option<&[u8]>) {
        self.told = true;
        let Some(mut now) = self.now.take() else {
            return;
        };
        if now.input.is_none() {
            return;
        }
        now.end = line;
        now.output.get_or_insert(line);
        now.code = code
            .and_then(|code| std::str::from_utf8(code).ok())
            .and_then(|code| code.parse().ok());
        if !now.text().trim().is_empty() {
            self.news.commands.push(now.text().to_owned());
            self.news.codes.push(now.code);
        }
        self.done.push(now);
    }

    fn enter(&mut self, folder: String) {
        if folder.is_empty() || self.folder.as_ref() == Some(&folder) {
            return;
        }
        self.news.folders.push(folder.clone());
        self.folders.retain(|old| *old != folder);
        self.folders.push(folder.clone());
        if let Some(now) = &mut self.now
            && now.output.is_none()
        {
            now.folder = Some(folder.clone());
        }
        self.folder = Some(folder);
    }

    /// Enter was pressed at this place.
    pub fn entered(&mut self, line: Line, col: u16) {
        if !self.told && col >= PROMPT && self.guesses.last() != Some(&line) {
            self.guesses.push(line);
        }
    }

    /// All rows of the screen are empty.
    pub fn erased(&mut self) {
        let top = self.top;
        self.guesses.retain(|line| *line < top);
        self.done.retain(|command| command.prompt < top);
    }

    /// The terminal begins anew, with this many rows.
    pub fn restart(&mut self, rows: u16) {
        self.top += Line::from(rows);
        self.forgot = false;
        self.guesses.clear();
        self.done.clear();
        self.now = None;
    }

    /// Only the row of the cursor is left. A prompt in it goes on.
    pub fn cleared(&mut self, rows: u16, row: u16) {
        let now = self.now.take();
        self.restart(rows);
        let line = self.top + Line::from(row);
        self.now = now.map(|now| Command {
            prompt: line,
            input: now.input.map(|(_, col)| (line, col)),
            output: now.output.map(|_| line),
            ..now
        });
    }

    /// Forget commands on lines that are gone.
    pub fn trim(&mut self, oldest: Line) {
        self.guesses.retain(|line| *line >= oldest);
        self.done.retain(|command| command.prompt >= oldest);
    }

    /// The lines of all commands. An empty one has no exit code.
    pub fn lines(&self) -> Vec<Line> {
        if !self.told {
            return self.guesses.clone();
        }
        let running = self.now.iter().filter(|now| now.output.is_some());
        let done = self.done.iter().filter(|command| command.code.is_some());
        done.chain(running).map(|command| command.prompt).collect()
    }

    pub fn commands(&self) -> &[Command] {
        &self.done
    }

    /// The commands with the lines of their prompts, also the one that runs.
    /// A guess has no text.
    pub fn placed(&self) -> Vec<(Line, Option<String>)> {
        if !self.told {
            return self.guesses.iter().map(|line| (*line, None)).collect();
        }
        let running = self.now.iter().filter(|now| now.output.is_some());
        let all = self.done.iter().chain(running);
        let named = all.filter(|command| !command.text().is_empty());
        let place = |command: &Command| (command.prompt, Some(command.text().to_owned()));
        named.map(place).collect()
    }

    /// The command that runs now.
    pub fn running(&self) -> Option<&str> {
        let now = self.now.as_ref().filter(|now| now.output.is_some())?;
        Some(now.text())
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    pub fn news(&mut self) -> News {
        std::mem::take(&mut self.news)
    }
}

/// What a command printed.
pub(super) fn output(screen: &mut Screen, top: Line, command: &Command) -> Option<String> {
    let first = command.output.filter(|first| *first < command.end)?;
    let output = text(screen, top, (first, 0)..(command.end, 0), "\n");
    (!output.is_empty()).then_some(output)
}

/// Undo how shell integration writes characters with a meaning.
fn unescape(text: &[u8]) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, next)) = rest.split_first() {
        rest = next;
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        let code = next
            .get(..3)
            .filter(|code| code[0] == b'x')
            .and_then(|code| std::str::from_utf8(&code[1..]).ok())
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        if let Some(code) = code {
            bytes.push(code);
            rest = &next[3..];
        } else {
            bytes.push(b'\\');
            if next.first() == Some(&b'\\') {
                rest = &next[1..];
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Where someone is who goes from command to command.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Place {
    Top,
    #[default]
    Bottom,
    At(Line),
}

#[derive(Debug, Default)]
pub(super) struct Walk {
    at: Place,
    /// Where a selection began.
    from: Option<Place>,
}

/// The lines of a terminal, and which ones are in view.
#[derive(Clone, Copy, Debug)]
pub(super) struct Extent {
    pub oldest: Line,
    pub top: Line,
    pub view: Line,
    pub cursor: Line,
    pub rows: u16,
}

impl Extent {
    fn newest(&self) -> Line {
        self.top + Line::from(self.rows) - 1
    }

    fn line(&self, place: Place) -> Line {
        match place {
            Place::Top => self.oldest,
            Place::Bottom => self.newest(),
            Place::At(line) => line,
        }
    }

    fn shows(&self, line: Line) -> bool {
        (self.view..self.view + Line::from(self.rows)).contains(&line)
    }
}

impl Walk {
    /// The line that is marked now.
    pub fn line(&self) -> Option<Line> {
        match self.at {
            Place::At(line) => Some(line),
            _ => None,
        }
    }

    /// Go to the command above or below. The result is the first line to show.
    pub fn command(&mut self, up: bool, select: bool, lines: &[Line], extent: Extent) -> Line {
        self.keep(select);
        // Someone may have scrolled in the meantime. What is in view counts.
        let scrolled = match self.at {
            Place::At(line) => !extent.shows(line),
            Place::Top => extent.view != extent.oldest,
            Place::Bottom => extent.view != extent.top,
        };
        let from = if scrolled {
            extent.view
        } else {
            match self.at {
                Place::Top if up => return extent.oldest,
                Place::Bottom if !up => return extent.top,
                Place::Top if lines.first() == Some(&extent.oldest) => {
                    self.at = Place::At(extent.oldest);
                    return extent.oldest;
                }
                Place::Bottom => extent.newest() + 1,
                place => extent.line(place),
            }
        };
        let found = if up {
            lines.iter().rfind(|line| **line < from)
        } else {
            lines.iter().find(|line| **line > from)
        };
        let Some(&line) = found else {
            self.at = if up { Place::Top } else { Place::Bottom };
            return if up { extent.oldest } else { extent.top };
        };
        self.at = Place::At(line);
        reveal(line, extent)
    }

    /// Go one line up or down.
    pub fn line_by_line(&mut self, up: bool, select: bool, extent: Extent) -> Line {
        self.keep(select);
        let line = match (self.at, up) {
            (Place::Top, true) => return extent.oldest,
            (Place::Bottom, false) => return extent.top,
            (Place::Bottom, true) => extent.cursor.saturating_sub(1),
            (Place::Top, false) => extent.oldest + 1,
            (Place::At(line), true) => line.saturating_sub(1),
            (Place::At(line), false) => line + 1,
        };
        let line = line.clamp(extent.oldest, extent.newest());
        self.at = Place::At(line);
        reveal(line, extent)
    }

    fn keep(&mut self, select: bool) {
        if !select {
            self.from = None;
        } else if self.from.is_none() {
            self.from = Some(self.at);
        }
    }

    /// The first and last line of the selection.
    pub fn selection(&self, extent: Extent) -> Option<(Line, Line)> {
        let (a, b) = (extent.line(self.at), extent.line(self.from?));
        // The next command begins on the last line, and is not a part of it.
        a.max(b).checked_sub(1).map(|last| (a.min(b), last))
    }
}

/// Show a line with some of what is above it.
fn reveal(line: Line, extent: Extent) -> Line {
    if extent.shows(line) {
        return extent.view;
    }
    let above = Line::from(extent.rows / 4);
    line.saturating_sub(above).max(extent.oldest)
}

#[cfg(test)]
mod tests {
    use super::super::buffer::Buffer;
    use super::*;
    use std::sync::mpsc;

    fn buffer(rows: u16) -> Buffer {
        Buffer::new(rows, 30, 100, mpsc::channel().0)
    }

    fn run(b: &mut Buffer, command: &str, output: &str, code: i32) {
        b.process(b"\x1b]633;A\x07$ \x1b]633;B\x07");
        b.process(format!("{command}\r\n\x1b]633;C\x07{output}\x1b]633;D;{code}\x07").as_bytes());
    }

    #[test]
    fn reads_commands_folders_and_output() {
        let mut b = buffer(4);
        b.process(b"\x1b]633;P;Cwd=/home/me\x07");
        run(&mut b, "ls", "one\r\ntwo\r\nthree\r\nfour\r\n", 0);
        b.process(b"\x1b]633;P;Cwd=/tmp\x07");
        run(&mut b, "false", "", 1);
        run(&mut b, "a very long command of several rows", "x\r\n", 0);
        let commands = b.marks().commands().to_vec();
        let texts = commands.iter().map(Command::text).collect::<Vec<_>>();
        assert_eq!(
            texts,
            ["ls", "false", "a very long command of several rows"]
        );
        assert_eq!(commands[0].folder.as_deref(), Some("/home/me"));
        assert_eq!(commands[1].folder.as_deref(), Some("/tmp"));
        assert_eq!((commands[0].code, commands[1].code), (Some(0), Some(1)));
        let top = b.top();
        let print = |b: &mut Buffer, i: usize| output(b.screen_mut(), top, &commands[i]);
        assert_eq!(print(&mut b, 0).unwrap(), "one\ntwo\nthree\nfour\n");
        assert_eq!(print(&mut b, 1), None);
        assert_eq!(print(&mut b, 2).unwrap(), "x\n");
        assert_eq!(b.marks().lines(), [0, 5, 6]);
        assert_eq!(b.marks().folders(), ["/home/me", "/tmp"]);
        let news = b.marks().news();
        assert_eq!(news.commands, texts);
        assert_eq!(news.codes, [Some(0), Some(1), Some(0)]);
        assert_eq!(news.folders, ["/home/me", "/tmp"]);
        assert_eq!(b.marks().news(), News::default());
        b.process(b"\x1b]633;P;Cwd=/home/me\x07");
        assert_eq!(b.marks().folders(), ["/tmp", "/home/me"]);
    }

    #[test]
    fn trusts_the_command_line_of_the_shell_and_skips_empty_commands() {
        let mut b = buffer(6);
        b.process(b"\x1b]633;A\x07$ \x1b]633;B\x07ls\x1b]633;E;echo a\\x3bb\\x0ac\\\\d;id\x07\r\n");
        b.process(b"\x1b]633;C\x07");
        assert_eq!(b.marks().running(), Some("echo a;b\nc\\d"));
        assert_eq!(b.marks().lines(), [0], "a running command counts");
        b.process(b"\x1b]633;D;0\x07\x1b]633;A\x07$ \x1b]633;B\x07\r\n\x1b]633;D\x07");
        assert_eq!(b.marks().running(), None);
        assert_eq!(b.marks().commands().len(), 2);
        assert_eq!(b.marks().lines(), [0]);
        // Other terminals use this number, and folders of Windows.
        b.process(b"\x1b]133;A\x07> \x1b]133;B\x07x\r\n\x1b]133;C\x07\x1b]133;D;2\x07");
        b.process(b"\x1b]9;9;\"C:\\a;b\"\x07");
        assert_eq!(b.marks().commands()[2].text(), "x");
        assert_eq!(b.marks().folder(), Some("C:\\a;b"));
        b.process(b"\x1b[2J");
        assert!(b.marks().commands().is_empty());
    }

    #[test]
    fn enter_marks_commands_of_silent_shells() {
        let mut b = buffer(4);
        for i in 0..6 {
            b.process(format!("$ {i}").as_bytes());
            let (line, col) = (b.cursor_line(), b.screen().cursor_position().1);
            b.marks().entered(line, col);
            b.process(b"\r\n");
        }
        b.marks().entered(6, 1);
        assert_eq!(b.marks().lines(), [0, 1, 2, 3, 4, 5]);
        assert_eq!(b.top(), 3);
        b.process(b"\x1b[2J");
        assert_eq!(b.marks().lines(), [0, 1, 2]);
        b.process(b"\x1b]633;A\x07");
        b.process(&b"\r\n".repeat(200));
        assert!(b.marks().lines().is_empty());
    }

    fn extent(view: Line) -> Extent {
        Extent {
            oldest: 0,
            top: 100,
            view,
            cursor: 109,
            rows: 20,
        }
    }

    #[test]
    fn walks_from_command_to_command_and_past_the_ends() {
        let lines = [10, 50, 104];
        let mut walk = Walk::default();
        assert_eq!(walk.command(true, false, &lines, extent(100)), 100);
        assert_eq!(walk.line(), Some(104));
        assert_eq!(walk.command(true, false, &lines, extent(100)), 45);
        assert_eq!(walk.command(true, false, &lines, extent(45)), 5);
        assert_eq!(walk.command(true, false, &lines, extent(5)), 0);
        assert_eq!(walk.line(), None);
        assert_eq!(walk.command(true, false, &lines, extent(0)), 0);
        assert_eq!(walk.command(false, false, &lines, extent(0)), 0);
        assert_eq!(walk.line(), Some(10));
        assert_eq!(walk.command(false, false, &lines, extent(0)), 45);
        assert_eq!(walk.command(false, false, &lines, extent(45)), 99);
        assert_eq!(walk.command(false, false, &lines, extent(99)), 100);
        assert_eq!(walk.line(), None);
        // Someone scrolled away from the marked command.
        walk.command(true, false, &lines, extent(100));
        assert_eq!(walk.command(true, false, &lines, extent(30)), 5);
        assert_eq!(walk.command(false, false, &lines, extent(60)), 99);
        // The first line has a command too.
        let mut walk = Walk {
            at: Place::Top,
            from: None,
        };
        assert_eq!(walk.command(false, false, &[0, 50], extent(0)), 0);
        assert_eq!(walk.line(), Some(0));
    }

    #[test]
    fn selects_whole_commands_and_single_lines() {
        let lines = [10, 50, 104];
        let mut walk = Walk::default();
        walk.command(true, true, &lines, extent(100));
        assert_eq!(walk.selection(extent(100)), Some((104, 118)));
        walk.command(true, true, &lines, extent(100));
        assert_eq!(walk.selection(extent(45)), Some((50, 118)));
        walk.command(false, true, &lines, extent(45));
        assert_eq!(walk.selection(extent(100)), Some((104, 118)));
        walk.command(true, false, &lines, extent(100));
        assert_eq!(walk.selection(extent(45)), None);
        walk.command(true, true, &lines, extent(45));
        assert_eq!(walk.selection(extent(5)), Some((10, 49)));
        let mut walk = Walk::default();
        assert_eq!(walk.line_by_line(true, true, extent(100)), 100);
        assert_eq!(walk.selection(extent(100)), Some((108, 118)));
        for _ in 0..9 {
            walk.line_by_line(true, true, extent(100));
        }
        assert_eq!(walk.line(), Some(99));
        assert_eq!(walk.line_by_line(false, true, extent(94)), 94);
        assert_eq!(walk.selection(extent(100)), Some((100, 118)));
    }
}
