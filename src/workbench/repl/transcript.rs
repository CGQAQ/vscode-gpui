//! What a console shows. Text of a program arrives in pieces, so a line can
//! grow until its line break comes.
use super::filter::Filter;
use crate::host::debug::{Group, Output};
use gpui::SharedString;
use std::collections::VecDeque;

const MAX_LINE: usize = 1024 * 1024;
const MAX_BYTES: usize = 8 * MAX_LINE;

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

#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Line {
    pub text: SharedString,
    pub count: usize,
    /// How many groups are around it.
    pub depth: usize,
    /// Whether the group that starts here is open.
    pub group: Option<bool>,
    /// What was typed to get this value.
    pub expression: Option<String>,
    /// How many letters wide the longest part between two line breaks is.
    pub columns: usize,
    /// What the user typed and got stays visible with a filter.
    is_answer: bool,
    /// Where the program wrote it to. A message of the debugger has none.
    stream: Option<String>,
    is_open: bool,
    version: u32,
}

/// A line at one point in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Row {
    pub id: u64,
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
    pub fn is_answer(&self) -> bool {
        self.is_answer
    }

    fn repeats(&self, other: &Self) -> bool {
        self.text == other.text
            && self.depth == other.depth
            && self.stream == other.stream
            && ![self, other]
                .iter()
                .any(|line| line.is_open || line.is_answer || line.group.is_some())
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

    pub fn clear(&mut self) {
        self.first += self.lines.len() as u64;
        self.lines.clear();
        self.bytes = 0;
        self.depth = 0;
        self.changes += 1;
    }

    fn push(&mut self, line: Line, limits: Limits) {
        if limits.collapses
            && let Some(last) = self.lines.back_mut()
            && last.repeats(&line)
        {
            last.count += 1;
            last.version += 1;
            return;
        }
        self.bytes += line.text.len();
        let parts = line.text.split('\n');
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
    }

    /// The program goes on with a line. Text of another stream starts a new one.
    fn go_on<'a>(&mut self, text: &'a str, stream: &str, limits: Limits) -> &'a str {
        let last = self.lines.back();
        if last.is_none_or(|l| !l.is_open || l.stream.as_deref() != Some(stream)) {
            return text;
        }
        let mut line = self.lines.pop_back().unwrap();
        self.bytes -= line.text.len();
        let (part, rest) = text.split_once('\n').unwrap_or((text, ""));
        line.is_open = !text.contains('\n');
        let joined = format!("{}{part}", line.text);
        let whole = if line.is_open {
            &joined
        } else {
            joined.strip_suffix('\r').unwrap_or(&joined)
        };
        line.text = SharedString::from(cut(whole).to_owned());
        line.version += 1;
        self.push(line, limits);
        rest
    }

    pub fn append(&mut self, output: &Output, limits: Limits) {
        self.changes += 1;
        let mut text = output.text.as_str();
        if output.is_answer() {
            let line = Line {
                text: SharedString::from(cut(text).to_owned()),
                depth: self.depth,
                expression: output.expression.clone(),
                is_answer: true,
                ..Line::default()
            };
            return self.push(line, limits);
        }
        if let Some(group @ (Group::Start | Group::StartCollapsed)) = output.group {
            let line = Line {
                text: SharedString::from(cut(text.trim_end()).to_owned()),
                depth: self.depth,
                group: Some(group == Group::Start),
                ..Line::default()
            };
            self.push(line, limits);
            self.depth += 1;
            return;
        }
        if output.group == Some(Group::End) {
            self.depth = self.depth.saturating_sub(1);
        } else if let Some(stream) = &output.stream {
            text = self.go_on(text, stream, limits);
        }
        for part in text.split_inclusive('\n') {
            let whole = part.strip_suffix('\n');
            let line = whole.map_or(part, |line| line.strip_suffix('\r').unwrap_or(line));
            let line = Line {
                text: SharedString::from(cut(line).to_owned()),
                depth: self.depth,
                stream: output.stream.clone(),
                is_open: output.stream.is_some() && whole.is_none(),
                ..Line::default()
            };
            self.push(line, limits);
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
            let shows = line.is_answer || filter.shows(&line.text);
            hidden =
                (line.group == Some(false) || line.group.is_some() && !shows).then_some(line.depth);
            if shows {
                rows.push(Row {
                    id,
                    version: line.version,
                });
            }
        }
        rows
    }

    pub fn open_group(&mut self, id: u64, open: bool) -> bool {
        let line = id
            .checked_sub(self.first)
            .and_then(|at| self.lines.get_mut(at as usize));
        let Some(line) = line.filter(|line| line.group == Some(!open)) else {
            return false;
        };
        line.group = Some(open);
        line.version += 1;
        self.changes += 1;
        true
    }

    pub fn close_groups(&mut self) {
        let groups = self.lines.iter_mut().filter(|l| l.group == Some(true));
        for line in groups {
            line.group = Some(false);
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
            ..Output::default()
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
        rows.map(|row| log.get(row.id).unwrap().text.to_string())
            .collect()
    }

    #[test]
    fn text_in_pieces_becomes_whole_lines() {
        let mut log = Transcript::default();
        for part in ["on", "e\r", "\ntwo\n\nth", "ree"] {
            log.append(&program(part), ALL);
        }
        assert_eq!(texts(&log), [("one", 1), ("two", 1), ("", 1), ("three", 1)]);
        let error = Output {
            stream: Some("stderr".into()),
            ..program("oh")
        };
        log.append(&error, ALL);
        log.append(&program("four"), ALL);
        assert_eq!(texts(&log)[3..], [("three", 1), ("oh", 1), ("four", 1)]);
    }

    #[test]
    fn a_line_that_repeats_shows_a_number() {
        let mut log = Transcript::default();
        log.append(&program("tick\ntick\nti"), Limits::default());
        log.append(&program("ck\ntock\n"), Limits::default());
        assert_eq!(texts(&log), [("tick", 3), ("tock", 1)]);
        // Dots of a progress bar are one line and not a number of dots.
        for _ in 0..3 {
            log.append(&program("."), Limits::default());
        }
        assert_eq!(texts(&log)[2..], [("...", 1)]);
        for _ in 0..2 {
            let answer = Output {
                text: "7".into(),
                expression: Some("seven".into()),
                ..Output::default()
            };
            log.append(&answer, Limits::default());
        }
        assert_eq!(texts(&log)[3..], [("7", 1), ("7", 1)]);
    }

    #[test]
    fn old_lines_go_and_numbers_stay() {
        let mut log = Transcript::default();
        let limits = Limits { lines: 3, ..ALL };
        log.append(&program("a\nb\nc\nd\n"), limits);
        assert_eq!(texts(&log), [("b", 1), ("c", 1), ("d", 1)]);
        assert!(log.get(0).is_none());
        assert_eq!(log.get(1).unwrap().text, "b");
        log.clear();
        log.append(&program("e\n"), limits);
        assert_eq!(log.get(4).unwrap().text, "e");
        log.append(&program(&"🐈".repeat(MAX_LINE / 4 + 1)), limits);
        assert_eq!(log.lines.back().unwrap().text.len(), MAX_LINE);
    }

    #[test]
    fn groups_open_and_close() {
        let mut log = Transcript::default();
        log.append(&group("outer\n", Group::Start), ALL);
        log.append(&program("one\n"), ALL);
        log.append(&group("inner", Group::StartCollapsed), ALL);
        log.append(&program("two\n"), ALL);
        log.append(&group("", Group::End), ALL);
        log.append(&program("three\n"), ALL);
        log.append(&group("done\n", Group::End), ALL);
        assert_eq!(shown(&log, ""), ["outer", "one", "inner", "three", "done"]);
        assert!(log.open_group(2, true));
        assert!(!log.open_group(1, true));
        assert_eq!(shown(&log, "").len(), 6);
        assert_eq!(log.get(3).unwrap().depth, 2);
        log.close_groups();
        assert_eq!(shown(&log, ""), ["outer", "done"]);
        log.open_group(0, true);
        assert_eq!(shown(&log, "!outer"), ["done"]);
    }

    #[test]
    fn a_filter_leaves_what_the_user_typed() {
        let mut log = Transcript::default();
        log.append(&program("alpha\nbeta\n"), ALL);
        let typed = Output {
            text: "> x".into(),
            input: true,
            ..Output::default()
        };
        log.append(&typed, ALL);
        assert_eq!(shown(&log, "alp"), ["alpha", "> x"]);
        assert_eq!(shown(&log, "!alp"), ["beta", "> x"]);
    }
}
