//! What a console shows. Text of a program arrives in pieces, so a line can
//! grow until its line break comes.
use super::{
    ansi::{self, Pen, Runs},
    filter::Filter,
    trees::{Inside, Tree},
};
use crate::{
    host::debug::{Group, Output, Place, Variable},
    workbench::debug::links::Links,
};
use gpui::SharedString;
use std::{borrow::Cow, cell::OnceCell, collections::VecDeque, rc::Rc};

const MAX_LINE: usize = 1024 * 1024;
const MAX_BYTES: usize = 8 * MAX_LINE;

/// A program writes this to clear the screen.
const CLEAR: &str = "\x1b[2J";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Limits {
    pub lines: usize,
    /// Show a line that repeats once, with a number.
    pub collapses: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            lines: 10_000,
            collapses: true,
        }
    }
}

impl crate::workbench::settings::Settings {
    pub(in crate::workbench) fn console_limits(&self) -> Limits {
        let lines = self.get("debug.console.maximumLines", "").as_u64();
        let usual = Limits::default();
        Limits {
            lines: lines.map_or(usual.lines, |lines| lines as usize),
            collapses: self.get("debug.console.collapseIdenticalLines", "") != false,
        }
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    crate::workbench::fonts::typed(vec![(
        "debug.console.maximumLines",
        "Debug · Console · Maximum Lines",
        "The most lines that the Debug Console keeps. The oldest ones go first.",
        serde_json::json!(Limits::default().lines),
        Some((1., 1_000_000.)),
    )])
}

/// What a line is, which decides about its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) enum Tone {
    /// A message of the debugger.
    #[default]
    Plain,
    Info,
    Warning,
    Error,
    /// The console says something about itself.
    Note,
    Typed,
    Value,
}

#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Line {
    /// Without escape sequences.
    pub text: SharedString,
    pub runs: Runs,
    /// What there is room for, if that is not all.
    pub short: Option<(SharedString, Runs)>,
    pub tone: Tone,
    /// What the debugger calls the type of the value.
    pub kind: Option<String>,
    pub place: Option<Place>,
    /// The number of the place that the value names, and the session that knows it.
    pub leads: Option<(String, i64)>,
    pub tree: Option<Box<Tree>>,
    pub links: OnceCell<Rc<Links>>,
    pub count: usize,
    /// How many groups are around it.
    pub depth: usize,
    /// Whether the group that starts here is open.
    pub group: Option<bool>,
    /// What was typed to get this value.
    pub expression: Option<String>,
    /// How many letters wide the longest part between two line breaks is.
    pub columns: usize,
    /// Where the program wrote it to. A message of the debugger has none.
    stream: Option<String>,
    /// A line without its end, as it came, and the style that it starts with.
    open: Option<(String, Pen)>,
    version: u32,
}

/// The number of a line, and that of a value inside of it. The line itself
/// has the second number zero.
pub(in crate::workbench) type Key = (u64, usize);

/// A row at one point in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Row {
    pub key: Key,
    version: u32,
}

#[derive(Clone, Default)]
pub(in crate::workbench) struct Transcript {
    lines: VecDeque<Line>,
    /// The number of the first line. Numbers are never used again.
    first: u64,
    bytes: usize,
    depth: usize,
    pub changes: u64,
}

impl Line {
    /// What the user typed and got stays visible with a filter.
    pub fn is_answer(&self) -> bool {
        matches!(self.tone, Tone::Typed | Tone::Value | Tone::Error) && self.stream.is_none()
    }

    /// What the filter looks at: the text and the file that wrote it.
    pub fn said(&self) -> Cow<'_, str> {
        match &self.place {
            Some(place) => format!("{} {}", self.text, place.name).into(),
            None => self.text.as_ref().into(),
        }
    }

    pub fn shows_with(&self, filter: &Filter) -> bool {
        self.is_answer() || filter.shows(&self.said())
    }

    /// Whether something can be opened below it.
    pub fn is_open(&self) -> Option<bool> {
        let tree = self.tree.as_ref().map(|tree| tree.is_open());
        self.group.or(tree)
    }

    /// The value in one of the rows below it.
    pub fn inside(&self, row: usize) -> Option<Inside<'_>> {
        self.tree.as_ref()?.row(row.checked_sub(1)?)
    }

    fn repeats(&self, other: &Self) -> bool {
        // The lines of a group are always all there, as in Code - OSS.
        self.depth + other.depth == 0
            && self.text == other.text
            && self.runs == other.runs
            && self.stream == other.stream
            && self.place == other.place
            && ![self, other].iter().any(|line| {
                line.open.is_some()
                    || line.is_answer()
                    || line.group.is_some()
                    || line.tree.is_some()
            })
    }
}

#[cfg(any(test, feature = "smoke"))]
impl PartialEq<&str> for Line {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

#[cfg(any(test, feature = "smoke"))]
impl PartialEq<str> for Line {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

fn columns(c: char) -> usize {
    if c >= '\u{1100}' { 2 } else { 1 }
}

/// The end of a text that is too long. A line can't be longer than this.
fn cut(text: &str) -> &str {
    &text[text.ceil_char_boundary(text.len().saturating_sub(MAX_LINE))..]
}

impl Transcript {
    pub fn lines(&self) -> &VecDeque<Line> {
        &self.lines
    }

    pub fn get(&self, id: u64) -> Option<&Line> {
        self.lines.get(id.checked_sub(self.first)? as usize)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Line> {
        self.lines.get_mut(id.checked_sub(self.first)? as usize)
    }

    pub fn clear(&mut self) {
        self.first += self.lines.len() as u64;
        self.lines.clear();
        self.bytes = 0;
        self.depth = 0;
        self.changes += 1;
    }

    /// Returns whether the line got a row of its own.
    fn push(&mut self, mut line: Line, limits: Limits) -> bool {
        line.depth = self.depth;
        if limits.collapses
            && let Some(last) = self.lines.back_mut()
            && last.repeats(&line)
        {
            last.count += 1;
            last.version += 1;
            return false;
        }
        self.bytes += line.text.len();
        line.short = ansi::shorten(&line.text, &line.runs).map(|(text, runs)| (text.into(), runs));
        let drawn = line.short.as_ref().map_or(&line.text, |(text, _)| text);
        let parts = drawn.split('\n');
        let columns = parts.map(|part| part.chars().map(columns).sum());
        self.lines.push_back(Line {
            count: 1,
            columns: columns.max().unwrap_or(0),
            ..line
        });
        while self.lines.len() > limits.lines.max(1) || self.bytes > MAX_BYTES {
            self.bytes -= self.lines.pop_front().unwrap().text.len();
            self.first += 1;
        }
        true
    }

    /// The program goes on with a line, if the last one has no end yet. Text
    /// of another stream or of another place in the program starts a new one.
    fn go_on(&mut self, output: &Output) -> Option<(String, Pen, u32)> {
        let last = self.lines.back()?;
        if last.stream != output.stream
            || last.place != output.source
            || last.depth != self.depth
            || last.open.is_none()
        {
            return None;
        }
        let line = self.lines.pop_back()?;
        self.bytes -= line.text.len();
        let (text, pen) = line.open?;
        Some((text, pen, line.version + 1))
    }

    /// Add what the program wrote or the user typed. The session is the one
    /// that knows what is inside of a value.
    pub fn append(&mut self, session: &str, output: &Output, limits: Limits) {
        self.changes += 1;
        let mut text = output.text.as_str();
        let tone = match output.stream.as_deref() {
            _ if output.input => Tone::Typed,
            _ if output.failed => Tone::Error,
            _ if output.value => Tone::Value,
            None => Tone::Plain,
            Some("stderr") => Tone::Error,
            Some("console") => Tone::Warning,
            Some(_) => Tone::Info,
        };
        let line = Line {
            tone,
            place: output.source.clone(),
            leads: output.location.map(|id| (session.to_owned(), id)),
            stream: output.stream.clone(),
            ..Line::default()
        };
        let mut pen = Pen::default();
        let mut read = |text: &str| match output.styled {
            true => ansi::read(cut(text), &mut pen),
            false => (cut(text).to_owned(), Runs::new()),
        };
        let group = match output.group {
            Some(Group::Start) => Some(true),
            Some(Group::StartCollapsed) => Some(false),
            _ => None,
        };
        if group.is_some() || output.input || output.value || output.reference > 0 {
            let (text, runs) = read(match group {
                Some(_) => text.trim_end(),
                None => text.strip_suffix('\n').unwrap_or(text),
            });
            let line = Line {
                text: text.into(),
                runs,
                group,
                kind: output.kind.clone(),
                expression: output.expression.clone(),
                tree: Tree::new(session, output.reference).filter(|_| group.is_none()),
                stream: line.stream.filter(|_| !output.value),
                ..line
            };
            self.push(line, limits);
            self.depth += usize::from(group.is_some());
            return;
        }
        let is_program = output.stream.is_some();
        if is_program && let Some(at) = text.rfind(CLEAR) {
            self.clear();
            let note = Line {
                text: "Console was cleared".into(),
                tone: Tone::Note,
                ..Line::default()
            };
            self.push(note, limits);
            text = &text[at + CLEAR.len()..];
        }
        if output.group == Some(Group::End) {
            self.depth = self.depth.saturating_sub(1);
        }
        let joined: String;
        let mut version = 0;
        if is_program
            && !text.is_empty()
            && let Some((start, style, next)) = self.go_on(output)
        {
            joined = start + text;
            (text, pen, version) = (&joined, style, next);
        }
        for part in text.split_inclusive('\n') {
            let start = pen;
            let whole = part.strip_suffix('\n');
            let plain = whole.map_or(part, |line| line.strip_suffix('\r').unwrap_or(line));
            let (text, runs) = match output.styled {
                true => ansi::read(cut(plain), &mut pen),
                false => (cut(plain).to_owned(), Runs::new()),
            };
            let line = Line {
                text: text.into(),
                runs,
                open: (is_program && whole.is_none()).then(|| (cut(part).to_owned(), start)),
                version,
                ..line.clone()
            };
            // The next line can get the number that this one had.
            if self.push(line, limits) {
                version = 0;
            }
        }
    }

    /// The lines that are not in a closed group and that the filter lets through.
    pub fn rows(&self, filter: &Filter) -> Vec<Row> {
        let mut rows = vec![];
        let mut hidden = None;
        for (id, line) in (self.first..).zip(&self.lines) {
            if hidden.is_some_and(|depth| line.depth > depth) {
                continue;
            }
            let shows = line.shows_with(filter);
            hidden =
                (line.group == Some(false) || line.group.is_some() && !shows).then_some(line.depth);
            if shows {
                let inside = line.tree.as_ref().map_or(0, |tree| tree.count());
                rows.extend((0..=inside).map(|at| Row {
                    key: (id, at),
                    version: line.version,
                }));
            }
        }
        rows
    }

    /// Open or close a group or a value. Returns the session to ask for the
    /// values inside, and their number.
    pub fn toggle(&mut self, (id, row): Key) -> Option<(String, i64)> {
        let line = self.get_mut(id)?;
        let mut missing = None;
        if let Some(open) = &mut line.group {
            *open = !*open;
        } else if let Some(tree) = &mut line.tree {
            missing = tree.toggle(row).map(|id| (tree.session.clone(), id));
        }
        line.version += 1;
        self.changes += 1;
        missing
    }

    pub fn receive(&mut self, id: u64, parent: i64, items: Vec<Variable>) {
        let Some(line) = self.get_mut(id) else {
            return;
        };
        if let Some(tree) = &mut line.tree {
            tree.receive(parent, items);
            line.version += 1;
            self.changes += 1;
        }
    }

    pub fn close_all(&mut self) {
        for line in &mut self.lines {
            if line.is_open() != Some(true) {
                continue;
            }
            line.group = line.group.map(|_| false);
            if let Some(tree) = &mut line.tree {
                tree.close();
            }
            line.version += 1;
        }
        self.changes += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Limits = Limits {
        lines: 10_000,
        collapses: false,
    };

    fn program(text: &str) -> Output {
        Output {
            text: text.into(),
            stream: Some("stdout".into()),
            styled: true,
            ..Output::default()
        }
    }

    impl Transcript {
        fn add(&mut self, output: &Output, limits: Limits) {
            self.append("a", output, limits);
        }
    }

    fn group(text: &str, group: Group) -> Output {
        Output {
            group: Some(group),
            ..program(text)
        }
    }

    fn texts(log: &Transcript) -> Vec<(&str, usize)> {
        let lines = log.lines.iter();
        lines.map(|line| (line.text.as_ref(), line.count)).collect()
    }

    fn shown(log: &Transcript, filter: &str) -> Vec<String> {
        let rows = log.rows(&Filter::new(filter)).into_iter();
        rows.map(|row| log.get(row.key.0).unwrap().text.to_string())
            .collect()
    }

    #[test]
    fn text_in_pieces_becomes_whole_lines() {
        let mut log = Transcript::default();
        for part in ["on", "e\r", "\ntwo\n\nth", "ree"] {
            log.add(&program(part), ALL);
        }
        assert_eq!(texts(&log), [("one", 1), ("two", 1), ("", 1), ("three", 1)]);
        let error = Output {
            stream: Some("stderr".into()),
            ..program("oh")
        };
        log.add(&error, ALL);
        log.add(&program("four"), ALL);
        assert_eq!(texts(&log)[3..], [("three", 1), ("oh", 1), ("four", 1)]);
    }

    #[test]
    fn a_line_that_repeats_shows_a_number() {
        let mut log = Transcript::default();
        log.add(&program("tick\ntick\nti"), Limits::default());
        log.add(&program("ck\ntock\n"), Limits::default());
        assert_eq!(texts(&log), [("tick", 3), ("tock", 1)]);
        // Dots of a progress bar are one line and not a number of dots.
        for _ in 0..3 {
            log.add(&program("."), Limits::default());
        }
        assert_eq!(texts(&log)[2..], [("...", 1)]);
        for _ in 0..2 {
            let answer = Output {
                text: "7".into(),
                expression: Some("seven".into()),
                value: true,
                ..Output::default()
            };
            log.add(&answer, Limits::default());
        }
        assert_eq!(texts(&log)[3..], [("7", 1), ("7", 1)]);
    }

    #[test]
    fn old_lines_go_and_numbers_stay() {
        let mut log = Transcript::default();
        let limits = Limits { lines: 3, ..ALL };
        log.add(&program("a\nb\nc\nd\n"), limits);
        assert_eq!(texts(&log), [("b", 1), ("c", 1), ("d", 1)]);
        assert!(log.get(0).is_none());
        assert_eq!(log.get(1).unwrap().text, "b");
        log.clear();
        log.add(&program("e\n"), limits);
        assert_eq!(log.get(4).unwrap().text, "e");
        log.add(&program(&"🐈".repeat(MAX_LINE / 4 + 1)), limits);
        assert_eq!(log.lines.back().unwrap().text.len(), MAX_LINE);
    }

    #[test]
    fn groups_open_and_close() {
        let mut log = Transcript::default();
        log.add(&group("outer\n", Group::Start), ALL);
        log.add(&program("one\n"), ALL);
        log.add(&group("inner", Group::StartCollapsed), ALL);
        log.add(&program("two\n"), ALL);
        log.add(&group("", Group::End), ALL);
        log.add(&program("three\n"), ALL);
        log.add(&group("done\n", Group::End), ALL);
        assert_eq!(shown(&log, ""), ["outer", "one", "inner", "three", "done"]);
        log.toggle((2, 0));
        assert_eq!(shown(&log, "").len(), 6);
        assert_eq!(log.get(3).unwrap().depth, 2);
        log.close_all();
        assert_eq!(shown(&log, ""), ["outer", "done"]);
        log.toggle((0, 0));
        assert_eq!(shown(&log, "!outer"), ["done"]);
    }

    #[test]
    fn a_line_shows_the_values_inside_of_it() {
        let mut log = Transcript::default();
        let object = Output {
            reference: 4,
            ..program("{a: 1}\n")
        };
        log.add(&object, ALL);
        log.add(&program("next\n"), ALL);
        assert_eq!(log.toggle((0, 0)), Some(("a".into(), 4)));
        let value = serde_json::json!({"name": "a", "value": "1", "reference": 0});
        let value: Variable = serde_json::from_value(value).unwrap();
        log.receive(0, 4, vec![value.clone(), value]);
        let keys = |log: &Transcript| {
            let rows = log.rows(&Filter::default()).into_iter();
            rows.map(|row| row.key).collect::<Vec<_>>()
        };
        assert_eq!(keys(&log), [(0, 0), (0, 1), (0, 2), (1, 0)]);
        let line = log.get(0).unwrap();
        assert_eq!((line.text.as_ref(), line.is_open()), ("{a: 1}", Some(true)));
        assert_eq!(line.inside(2).unwrap().item.value, "1");
        assert!(line.inside(0).is_none() && line.inside(3).is_none());
        log.close_all();
        assert_eq!(keys(&log), [(0, 0), (1, 0)]);
    }

    #[test]
    fn styles_go_on_in_the_lines_of_one_output() {
        let mut log = Transcript::default();
        for part in ["\x1b[31mre", "d\nstill", " red\x1b[0m\n", "plain\n"] {
            log.add(&program(part), ALL);
        }
        assert_eq!(texts(&log), [("red", 1), ("still red", 1), ("plain", 1)]);
        let styled = log.lines.iter().map(|line| line.runs.len());
        assert_eq!(styled.collect::<Vec<_>>(), [1, 1, 0]);
        assert_eq!(log.lines[1].runs[0].0, 0..9);
        log.add(&program("bye\n\x1b[2J\x1b[Hnew"), ALL);
        assert_eq!(texts(&log), [("Console was cleared", 1), ("new", 1)]);
        assert_eq!(log.lines[0].tone, Tone::Note);
        log.add(&program(&format!("{}\n", "x".repeat(10_010))), ALL);
        let line = &log.lines[1];
        assert_eq!(line.short.as_ref().unwrap().0.chars().count(), 10_001);
        // The dots may be as wide as two letters.
        assert_eq!((line.text.len(), line.columns), (10_013, 10_002));
    }

    #[test]
    fn a_filter_leaves_what_the_user_typed() {
        let mut log = Transcript::default();
        log.add(&program("alpha\nbeta\n"), ALL);
        let typed = Output {
            text: "x".into(),
            input: true,
            ..Output::default()
        };
        log.add(&typed, ALL);
        assert_eq!(shown(&log, "alp"), ["alpha", "x"]);
        assert_eq!(shown(&log, "!alp"), ["beta", "x"]);
        let source = Some(Place {
            name: "app.js".into(),
            ..Place::default()
        });
        let named = Output {
            source,
            ..program("gamma\n")
        };
        log.add(&named, ALL);
        assert_eq!(shown(&log, "app.js"), ["x", "gamma"]);
    }
}
