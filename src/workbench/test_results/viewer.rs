//! What the chosen result says: text with colours, Markdown or a comparison.
use super::*;
use crate::terminal::{Terminal, TerminalEvent};
use crate::workbench::locale::say;
use diff::{DiffEditor, Prepared};
use gpui::{App, ScrollHandle, Subscription};

/// Longer messages are cut. The editor shows all of them.
const MOST: usize = 400;
/// A frame shows the lines around its own.
const AROUND: usize = 2;

/// Text of a program, with its colours. It can be selected and searched.
pub(in crate::workbench) struct Screen {
    pub terminal: Entity<Terminal>,
    /// How many rows the text of a message needs.
    pub rows: usize,
    /// Lines that are left out at the end.
    pub more: usize,
    /// The part of the output that is there already.
    written: usize,
    _resized: Subscription,
}

pub(in crate::workbench) enum Body {
    Notice(&'static str),
    Output(Screen),
    Message(Screen),
    Markdown(String),
    Compare(Box<DiffEditor>),
}

/// A place of the call stack, with the source around it.
pub(in crate::workbench) struct Snippet {
    pub label: String,
    pub at: Option<Place>,
    pub open: bool,
    /// The first line has this number, starting at 0.
    pub first: usize,
    pub lines: Vec<String>,
}

#[derive(Default)]
pub(in crate::workbench) struct Viewer {
    pub subject: Option<Subject>,
    pub body: Option<Body>,
    pub frames: Vec<Snippet>,
    pub scroll: ScrollHandle,
}

/// Lone line feeds would leave the next line where the last one ended.
fn returns(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn clip(text: &str) -> (&str, usize) {
    let text = text.trim_end();
    match text.match_indices('\n').nth(MOST - 1) {
        Some((at, _)) => (&text[..at], text[at + 1..].lines().count()),
        None => (text, 0),
    }
}

/// How many rows a text takes, with long lines continued on the next row.
fn rows(text: &str, columns: u16) -> usize {
    let mut parser = vt100::Parser::new(MOST as u16 * 4, columns.max(2), 0);
    parser.process(returns(text).as_bytes());
    usize::from(parser.screen().cursor_position().0) + 1
}

/// The text without codes for colours, for an editor.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&rest[..at]);
        let code = &rest[at + 1..];
        let end = match code.chars().next() {
            Some('[') => code[1..]
                .find(|c: char| ('@'..='~').contains(&c))
                .map(|end| end + 2),
            Some(']') => match (code.find('\x07'), code.find("\x1b\\")) {
                (Some(bell), Some(end)) if bell > end => Some(end + 2),
                (Some(bell), _) => Some(bell + 1),
                (None, end) => end.map(|end| end + 2),
            },
            Some(c) => Some(c.len_utf8()),
            None => None,
        };
        rest = end.map_or("", |end| &code[end..]);
    }
    out + rest
}

/// What the reader of Markdown sees of it, line by line.
fn read(node: &markdown::mdast::Node, lines: &mut Vec<String>) {
    use markdown::mdast::Node::{Blockquote, List, ListItem, Root};
    match node {
        Root(_) | List(_) | ListItem(_) | Blockquote(_) => {
            for child in node.children().into_iter().flatten() {
                read(child, lines);
            }
        }
        _ => lines.extend(node.to_string().lines().map(str::to_owned)),
    }
}

pub(super) fn title(failure: &Failure) -> (String, usize) {
    let mut lines = Vec::new();
    match markdown::to_mdast(&failure.text, &Default::default()) {
        Ok(root) if failure.markdown => read(&root, &mut lines),
        _ => lines.extend(plain(failure.text.trim_end()).lines().map(str::to_owned)),
    }
    let first = lines.first().map_or("", |line| line.trim());
    (first.to_owned(), lines.len().saturating_sub(1))
}

pub(super) fn snippet(frame: &host::testing::Frame, text: Option<&str>) -> Snippet {
    let line = frame.at.as_ref().map_or(0, |at| at.start.line);
    let first = line.saturating_sub(AROUND);
    let lines = text.map_or(Vec::new(), |text| {
        let around = text.lines().skip(first).take(line - first + AROUND + 1);
        around.map(str::to_owned).collect()
    });
    // The file may be shorter than it was.
    let lines = if lines.len() > line - first {
        lines
    } else {
        Vec::new()
    };
    Snippet {
        label: frame.label.clone(),
        at: frame.at.clone(),
        open: true,
        first,
        lines,
    }
}

impl Viewer {
    pub fn screen(&self) -> Option<&Screen> {
        match self.body.as_ref()? {
            Body::Output(screen) | Body::Message(screen) => Some(screen),
            _ => None,
        }
    }

    fn screen_mut(&mut self) -> Option<&mut Screen> {
        match self.body.as_mut()? {
            Body::Output(screen) | Body::Message(screen) => Some(screen),
            _ => None,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Workbench {
    fn result_screen(&self, w: &mut Window, cx: &mut Context<Self>) -> Option<Screen> {
        let launch = json!({
            "name": "", "cwd": "", "custom": true, "args": [], "env": {}, "strict": false,
        });
        let launch = serde_json::from_value(launch).ok()?;
        let root = self.workspace.project.root();
        let terminal = Terminal::open_extension(&root, &launch, None, None, w, cx).ok()?;
        self.configure_terminal(&terminal, cx);
        let resized = cx.subscribe(&terminal, |app, terminal, event: &TerminalEvent, cx| {
            if let TerminalEvent::Resize { columns, .. } = event {
                app.fill_screen(&terminal, *columns, cx);
            }
        });
        Some(Screen {
            terminal,
            rows: 1,
            more: 0,
            written: 0,
            _resized: resized,
        })
    }

    /// A terminal doesn't break its lines again when it gets another size.
    pub(super) fn fill_screen(
        &mut self,
        terminal: &Entity<Terminal>,
        columns: u16,
        cx: &mut Context<Self>,
    ) {
        for spot in [Spot::Panel, Spot::Peek] {
            let Some((viewer, _)) = self.results.view(spot) else {
                continue;
            };
            let Some(subject) = viewer
                .subject
                .clone()
                .filter(|_| viewer.screen().is_some_and(|s| s.terminal == *terminal))
            else {
                continue;
            };
            let text = self
                .results
                .runs
                .text(&subject)
                .unwrap_or_default()
                .into_owned();
            let written = self.results.runs.written(&subject).map_or(0, log::Log::end);
            let Some((viewer, ..)) = self.results.view_mut(spot) else {
                continue;
            };
            let message = matches!(viewer.body, Some(Body::Message(_)));
            let Some(screen) = viewer.screen_mut() else {
                continue;
            };
            screen.written = written;
            let mut text = text.as_str();
            if message {
                (text, screen.more) = clip(text);
                screen.rows = rows(text, columns);
            }
            let text = format!("\x1bc\x1b[?25l{}", returns(text));
            terminal.update(cx, |terminal, cx| terminal.write_data(&text, cx));
            cx.notify();
        }
    }

    /// Text of a file, with changes that aren't saved.
    fn source_text(&self, place: &Place, cx: &App) -> Option<String> {
        let path = place.path.as_ref()?;
        let path = workspace::canonicalize(path).ok()?;
        if let Some(doc) = self.index(&path).and_then(|ix| self.tabs[ix].doc()) {
            return Some(doc.editor.read(cx).text().to_string());
        }
        if crate::remote::is(&path) {
            return Some(self.debug.known.borrow_mut().text(&path)?.join("\n"));
        }
        let size = std::fs::metadata(&path).ok()?.len();
        if size > 4 << 20 {
            return None;
        }
        std::fs::read_to_string(&path).ok()
    }

    /// The places of a message, each with the lines around it.
    fn result_frames(&self, failure: &Failure, spot: Spot, cx: &App) -> Vec<Snippet> {
        // The peek is at the place of the message already.
        let own = failure.location.as_ref().filter(|_| spot == Spot::Peek);
        let known = |frame: &&host::testing::Frame| {
            (own.zip(frame.at.as_ref()))
                .is_some_and(|(own, at)| own.uri == at.uri && own.start.line == at.start.line)
        };
        let skip = usize::from(failure.stack.first().is_some_and(|frame| known(&frame)));
        (failure.stack.iter().skip(skip))
            .map(|frame| {
                let text = frame.at.as_ref().and_then(|at| self.source_text(at, cx));
                snippet(frame, text.as_deref())
            })
            .collect()
    }

    /// The lines of files on another computer come later.
    pub(in crate::workbench) fn fill_result_frames(&mut self, cx: &App) {
        for spot in [Spot::Panel, Spot::Peek] {
            let subject = self.results.view(spot).and_then(|(viewer, ..)| {
                let some = viewer.frames.iter().any(|frame| frame.lines.is_empty());
                viewer.subject.clone().filter(|_| some)
            });
            let failure = subject.and_then(|subject| self.results.runs.failure(&subject));
            let Some(new) = failure.map(|failure| self.result_frames(failure, spot, cx)) else {
                continue;
            };
            if let Some((viewer, ..)) = self.results.view_mut(spot) {
                for (frame, new) in viewer.frames.iter_mut().zip(new) {
                    frame.lines = new.lines;
                }
            }
        }
    }

    pub(super) fn build_viewer(
        &self,
        subject: Subject,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Viewer {
        let mut frames = Vec::new();
        let body = if let Some(failure) = self.results.runs.failure(&subject) {
            frames = self.result_frames(failure, spot, cx);
            match (&failure.expected, &failure.actual) {
                (Some(expected), Some(actual)) => {
                    let editor = compare(&subject, expected.clone(), actual.clone());
                    Some(Body::Compare(Box::new(editor)))
                }
                _ if failure.markdown => Some(Body::Markdown(failure.text.clone())),
                _ => self.result_screen(window, cx).map(Body::Message),
            }
        } else if self
            .results
            .runs
            .text(&subject)
            .is_none_or(|text| text.is_empty())
        {
            Some(Body::Notice(if subject.test.is_some() {
                "The test case did not report any output."
            } else {
                say("The test run did not record any output.")
            }))
        } else {
            self.result_screen(window, cx).map(Body::Output)
        };
        Viewer {
            subject: Some(subject),
            body,
            frames,
            scroll: ScrollHandle::new(),
        }
    }

    /// Bring both views up to date with what the runs wrote.
    pub(super) fn sync_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for spot in [Spot::Panel, Spot::Peek] {
            let Some((viewer, _)) = self.results.view(spot) else {
                continue;
            };
            let Some(subject) = viewer.subject.clone() else {
                continue;
            };
            if !self.results.runs.valid(&subject) {
                self.leave_result(spot, window, cx);
                continue;
            }
            let notice = matches!(viewer.body, Some(Body::Notice(_)));
            if notice
                && !self
                    .results
                    .runs
                    .text(&subject)
                    .unwrap_or_default()
                    .is_empty()
            {
                let viewer = self.build_viewer(subject, spot, window, cx);
                if let Some((own, ..)) = self.results.view_mut(spot) {
                    *own = viewer;
                }
                continue;
            }
            let Some(screen) = viewer.screen() else {
                continue;
            };
            let Some(log) = self.results.runs.written(&subject) else {
                continue;
            };
            if log.end() > screen.written {
                let text = returns(log.since(screen.written));
                let (end, terminal) = (log.end(), screen.terminal.clone());
                terminal.update(cx, |terminal, cx| terminal.write_data(&text, cx));
                if let Some(screen) =
                    (self.results.view_mut(spot)).and_then(|(viewer, ..)| viewer.screen_mut())
                {
                    screen.written = end;
                }
            }
        }
        if let Some(peek) = &mut self.results.peek {
            peek.tree.rebuild(&self.results.runs);
        }
    }

    /// The shown result is gone: go on with the newest run.
    fn leave_result(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        if spot == Spot::Peek {
            return self.close_test_peek(window, cx);
        }
        self.results.viewer.clear();
        self.results.tree.selected = None;
        let newest = self.results.runs.newest();
        if let Some(run) = newest {
            let subject = Subject {
                run: run.id.clone(),
                task: 0,
                test: None,
                message: None,
            };
            self.show_result(subject, Spot::Panel, window, cx);
        }
    }

    pub(in crate::workbench) fn configure_results(&self, cx: &mut Context<Self>) {
        for spot in [Spot::Panel, Spot::Peek] {
            let view = self.results.view(spot);
            if let Some(screen) = view.and_then(|(viewer, _)| viewer.screen()) {
                self.configure_terminal(&screen.terminal, cx);
            }
        }
    }
}

pub(super) fn compare(subject: &Subject, expected: String, actual: String) -> DiffEditor {
    let [old, new] = compared(subject);
    let prepared = Prepared::new(expected, actual);
    let mut editor = DiffEditor::new("Expected ↔ Actual".into(), old, new, prepared);
    editor.merge_labels = Some((say("Expected").into(), say("Actual").into()));
    editor
}

/// Names for the two sides of a comparison, the same for the same message.
pub(super) fn compared(subject: &Subject) -> [String; 2] {
    let test = subject.test.as_deref().unwrap_or_default();
    let name = |side| {
        let mut uri = url::Url::parse("vscode-test-data:/result").unwrap();
        uri.set_path(&format!("{}/{test}", subject.run));
        let message = subject.message.unwrap_or_default();
        uri.set_query(Some(&format!("{side}{}-{message}", subject.task)));
        uri.to_string()
    };
    [name("expected"), name("actual")]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::testing::Frame;

    #[test]
    fn long_messages_are_cut_and_long_lines_take_several_rows() {
        assert_eq!(clip("one\ntwo\n\n"), ("one\ntwo", 0));
        let long = "x\n".repeat(MOST + 3);
        let (kept, more) = clip(&long);
        assert_eq!((kept.lines().count(), more), (MOST, 3));
        assert_eq!(rows("one\ntwo", 20), 2);
        assert_eq!(rows(&"x".repeat(41), 20), 3);
        assert_eq!(rows("\x1b[31mred\x1b[0m\nplain", 5), 2);
        assert_eq!(returns("a\nb\r\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn an_editor_gets_the_text_without_colours() {
        assert_eq!(plain("\x1b[1;31mfailed\x1b[0m é"), "failed é");
        assert_eq!(plain("\x1b]8;;http://x\x07link\x1b]8;;\x1b\\."), "link.");
        assert_eq!(plain("open \x1b[3"), "open ");
        assert_eq!(plain("plain"), "plain");
    }

    #[test]
    fn the_title_is_what_a_reader_sees_first() {
        let title = |text: &str, markdown| {
            let failure = Failure {
                text: text.into(),
                markdown,
                ..Default::default()
            };
            title(&failure)
        };
        assert_eq!(title("\x1b[31mNo\x1b[0m\n at x\n", false), ("No".into(), 1));
        assert_eq!(title("", false), (String::new(), 0));
        assert_eq!(title("*a*", false), ("*a*".into(), 0));
        let list = "Use **join** instead.\n\n- `one`\n- `two`";
        assert_eq!(title(list, true), ("Use join instead.".into(), 2));
        assert_eq!(title("# Title\n> quoted", true), ("Title".into(), 1));
    }

    #[test]
    fn a_frame_shows_the_lines_around_it() {
        let frame = |line| Frame {
            label: "run".into(),
            at: Some(Place {
                uri: "file:///a.js".into(),
                path: Some("/a.js".into()),
                start: Pos { line, character: 0 },
                end: Pos { line, character: 0 },
            }),
            rough: false,
        };
        let text = "0\n1\n2\n3\n4\n5\n";
        let seen = snippet(&frame(3), Some(text));
        assert_eq!((seen.first, seen.lines.concat().as_str()), (1, "12345"));
        let seen = snippet(&frame(0), Some(text));
        assert_eq!((seen.first, seen.lines.concat().as_str()), (0, "012"));
        // A line that is no longer there, and a file that isn't.
        assert!(snippet(&frame(9), Some(text)).lines.is_empty());
        assert!(snippet(&frame(1), None).lines.is_empty());
    }
}
