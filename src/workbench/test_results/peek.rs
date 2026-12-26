//! A result below the line that it is about.
use super::*;
use crate::workbench::peek::{follow, followed};
use gpui::App;
use gpui_kit::component::input::RangeDecorationCollection;

pub(in crate::workbench) struct Peek {
    pub viewer: Viewer,
    pub tree: Tree,
    pub scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
    pub editor: Entity<EditorState>,
    at: Pos,
    /// It follows the line of the message.
    anchor: RangeDecorationCollection,
    /// The state of the test when it was opened.
    state: State,
}

impl Peek {
    pub fn line(&self, cx: &App) -> usize {
        let text = self.editor.read(cx).text();
        followed(&self.anchor, self.at, text, cx).line
    }
}

pub(in crate::workbench) const HEADER: f32 = 30.;
pub(in crate::workbench) const FRAME: f32 = 24.;
pub(in crate::workbench) const CODE: f32 = 19.;

/// How high the content wants to be.
fn wanted(viewer: &Viewer, look: &crate::terminal::Look, text: &str) -> f32 {
    let frames = viewer.frames.iter().map(|frame| {
        let lines = if frame.open {
            frame.lines.len().max(1)
        } else {
            0
        };
        FRAME + CODE * lines as f32
    });
    let lines = |text: &str| text.lines().count().max(1);
    let body = match &viewer.body {
        Some(Body::Message(screen)) => look.height(screen.rows + usize::from(screen.more > 0)),
        Some(Body::Output(_)) => look.height(lines(text)),
        // Changed lines are below each other in a narrow comparison.
        Some(Body::Compare(_)) => CODE * (lines(text) + 2) as f32 + 28.,
        Some(Body::Markdown(source)) => CODE * lines(source) as f32 + 16.,
        _ => CODE + 16.,
    };
    let title = if viewer.frames.is_empty() { 0. } else { FRAME };
    HEADER + title + body + frames.sum::<f32>()
}

impl Workbench {
    /// The line that has the peek below it, and how many rows it takes.
    pub(in crate::workbench) fn test_peek_rows(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<(usize, usize)> {
        let peek = (self.results.peek.as_ref()).filter(|peek| peek.editor == *editor)?;
        let state = editor.read(cx);
        let line = peek.line(cx);
        let height = state.line_height().map_or(20., f32::from).max(1.);
        let subject = peek.viewer.subject.as_ref();
        let text = match subject.and_then(|subject| self.results.runs.failure(subject)) {
            Some(failure) => {
                let sides = [&failure.expected, &failure.actual].map(|side| side.as_deref());
                let [expected, actual] = sides.map(Option::unwrap_or_default);
                Cow::Owned(format!("{}\n{}", expected.trim_end(), actual.trim_end()))
            }
            None => subject
                .and_then(|subject| self.results.runs.text(subject))
                .unwrap_or_default(),
        };
        let wanted = wanted(&peek.viewer, &self.settings.terminal_look(cx), &text) + 3.;
        let rows = (wanted / height).ceil() as usize;
        // No more than half of the editor, so that the code stays in sight.
        let seen = f32::from(state.input_bounds().size.height) / height;
        let most = (seen / 2.).floor().max(10.) as usize;
        let least = if self.results.memory.history { 10 } else { 4 };
        Some((line, rows.clamp(least.min(most), most)))
    }

    /// Show a message below its line. Without a place it's in the panel.
    pub(in crate::workbench) fn peek_result(
        &mut self,
        subject: Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = (self.results.runs.failure(&subject))
            .and_then(|failure| failure.location.clone())
            .or_else(|| self.results.runs.test(&subject)?.at.clone());
        let target = place.and_then(|place| Some((place.path?, place.start)));
        let Some((path, at)) = target else {
            if self.results.peek.is_some() {
                return self.show_result(subject, Spot::Peek, window, cx);
            }
            self.show_result(subject, Spot::Panel, window, cx);
            return self.reveal_results();
        };
        let later = subject.clone();
        if self.goes_later(&path, window, cx, move |app, w, cx| {
            app.peek_result(later, w, cx);
        }) {
            return;
        }
        self.close_test_peek(window, cx);
        let placement = host::Placement {
            reveal: true,
            ..Default::default()
        };
        let Some(ix) = self.open_file_as(&path, Some(at), false, placement, window, cx) else {
            return;
        };
        let Some(editor) = self.tabs.get(ix).and_then(Tab::editor).cloned() else {
            return;
        };
        self.close_peek(window, cx);
        self.close_quick_diff(window, cx);
        let test = self.results.runs.test(&subject);
        let state = test.map_or(State::Unset, |test| test.state(subject.task));
        self.results.peek = Some(Peek {
            viewer: Viewer::default(),
            tree: Tree::default(),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            anchor: follow(&editor, at, cx),
            editor: editor.clone(),
            at,
            state,
        });
        self.motion.show_cursor(&editor);
        self.show_result(subject, Spot::Peek, window, cx);
    }

    /// The last message about a test. False if there is none.
    pub(in crate::workbench) fn peek_test(
        &mut self,
        test: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(subject) = self.results.runs.last_message(test) else {
            return false;
        };
        self.peek_result(subject, window, cx);
        true
    }

    /// The same for a test or a group, in the way of an extension.
    pub(in crate::workbench) fn peek_first_error(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(subject) = self.results.runs.first_error(id) else {
            return false;
        };
        self.peek_result(subject, window, cx);
        true
    }

    pub(in crate::workbench) fn close_test_peek(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(peek) = self.results.peek.take() {
            peek.anchor.dispose(cx);
            if peek.focus.contains_focused(window, cx) {
                self.focus_editor(window, cx);
            }
            cx.notify();
        }
    }

    /// Another view opens below a line of this tab.
    pub(in crate::workbench) fn close_test_peek_in(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.tabs.get(ix).and_then(Tab::editor);
        let peek = self.results.peek.as_ref().map(|peek| &peek.editor);
        if editor.is_some() && peek == editor {
            self.close_test_peek(window, cx);
        }
    }

    /// The peek goes away when its test runs again or when its editor does.
    pub(super) fn check_test_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = &self.results.peek else {
            return;
        };
        let subject = peek.viewer.subject.as_ref();
        let test = subject.and_then(|subject| Some((subject, self.results.runs.test(subject)?)));
        let changed = test.is_some_and(|(subject, test)| test.state(subject.task) != peek.state);
        if changed || self.editor_index(&peek.editor).is_none() {
            self.close_test_peek(window, cx);
        }
    }

    /// Another message in the open peek has its own state to watch.
    pub(super) fn note_peek_state(&mut self) {
        let subject = (self.results.peek.as_ref()).and_then(|peek| peek.viewer.subject.clone());
        let Some(subject) = subject else {
            return;
        };
        let test = self.results.runs.test(&subject);
        let state = test.map_or(State::Unset, |test| test.state(subject.task));
        if let Some(peek) = &mut self.results.peek {
            peek.state = state;
        }
    }

    /// The message to show when no test was chosen: the closest one in the
    /// file, or else any.
    pub(super) fn message_here(&self, cx: &App) -> Option<Subject> {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let here = doc.and_then(|doc| Some((doc.path.clone()?, doc.current_selection(cx).1)));
        let all = self.results.runs.messages();
        if let Some((path, at)) = here {
            let distance = |subject: &Subject| {
                let place = self.results.runs.failure(subject)?.location.as_ref()?;
                let own = place.path.as_ref()?;
                let own = workspace::canonicalize(own).unwrap_or_else(|_| own.clone());
                (own == path).then(|| place.start.line.abs_diff(at.line))
            };
            let near = all
                .iter()
                .filter_map(|subject| Some((distance(subject)?, subject)))
                .min_by_key(|(distance, _)| *distance);
            if let Some((_, subject)) = near {
                return Some(subject.clone());
            }
        }
        all.into_iter().next().or_else(|| {
            let runs = self.results.runs.iter();
            runs.flat_map(|run| &run.tests)
                .find_map(|test| self.results.runs.last_message(&test.id))
        })
    }

    pub(in crate::workbench) fn test_peek_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(peek) = &self.results.peek else {
            return false;
        };
        if key.key != "escape" || key.modifiers.modified() || self.picker.is_some() {
            return false;
        }
        let near = peek.focus.contains_focused(window, cx)
            || peek.editor.focus_handle(cx).is_focused(window);
        // The first Escape is for what the editor itself has open.
        let one = peek.editor.read(cx).selections().len() == 1;
        if near && one {
            self.close_test_peek(window, cx);
        }
        near && one
    }
}
