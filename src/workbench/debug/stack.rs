//! The call stack: the chosen row, its keys and its text.
use super::*;
use gpui::KeyDownEvent;

const COPY: &str = "debug.copyStackTrace";
pub(crate) const COLLAPSE: &str = "callStack.collapse";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum StackRow {
    Thread(i64),
    Frame(i64),
    /// Frames that do not matter, by the first of them.
    Quiet(i64),
    /// Load more frames of the thread.
    More,
}

/// The commands that move into a part of Run and Debug, with its view.
const PARTS: [(&str, Inner); 4] = [
    (
        "workbench.debug.action.focusVariablesView",
        Inner::Variables,
    ),
    (
        "workbench.debug.action.focusCallStackView",
        Inner::CallStack,
    ),
    (
        "workbench.debug.action.focusBreakpointsView",
        Inner::Breakpoints,
    ),
    ("workbench.debug.action.focusWatchView", Inner::Watch),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, COPY | COLLAPSE) || is_part(id)
}

pub(super) fn is_part(id: &str) -> bool {
    id == scripts::FOCUS || PARTS.iter().any(|(part, _)| *part == id)
}

impl Debugger {
    pub(in crate::workbench) fn stack_rows(&self) -> Vec<StackRow> {
        self.stack_rows_with(|thread| self.shows_frames(thread))
    }

    /// The same with the frames of a closed thread.
    pub(super) fn all_stack_rows(&self) -> Vec<StackRow> {
        self.stack_rows_with(|thread| self.thread_id == Some(thread))
    }

    fn stack_rows_with(&self, is_open: impl Fn(i64) -> bool) -> Vec<StackRow> {
        let frames = || {
            let frames = self.frame_parts().into_iter().map(|part| match part {
                FramePart::One(ix) => StackRow::Frame(self.frames[ix].id),
                FramePart::Quiet(group) => StackRow::Quiet(self.frames[group.start].id),
            });
            frames.chain(self.more_frames.then_some(StackRow::More))
        };
        if self.threads.len() < 2 {
            return frames().collect();
        }
        let mut rows = vec![];
        for thread in &self.threads {
            rows.push(StackRow::Thread(thread.id));
            if is_open(thread.id) {
                rows.extend(frames());
            }
        }
        rows
    }

    /// Whether the frames of a thread are below it.
    pub(in crate::workbench) fn shows_frames(&self, thread: i64) -> bool {
        self.thread_id == Some(thread) && self.closed_thread != Some(thread)
    }

    /// Close or open the thread that has the frames. False if it was so.
    pub(super) fn close_thread(&mut self, close: bool) -> bool {
        let closed = self.thread_id.filter(|_| close && self.threads.len() > 1);
        let changed = closed != self.closed_thread;
        self.closed_thread = closed;
        // The chosen row went into the thread.
        if let Some(id) = closed
            && !matches!(self.stack.chosen, None | Some(StackRow::Thread(_)))
        {
            self.stack.chosen = Some(StackRow::Thread(id));
        }
        changed
    }

    /// One line for each frame, like Code - OSS writes them.
    fn stack_text(&self) -> String {
        let lines = self.frames.iter().map(|frame| self.frame_text(frame));
        let end = if cfg!(windows) { "\r\n" } else { "\n" };
        lines.collect::<Vec<_>>().join(end)
    }

    pub(super) fn frame_text(&self, frame: &Frame) -> String {
        let source = match (&frame.path, &frame.source_name) {
            (Some(path), _) => crate::remote::label(path),
            (None, Some(name)) => name.clone(),
            (None, None) => return frame.name.clone(),
        };
        format!("{} ({source}:{})", frame.name, frame.line)
    }

    /// The view that has the focus, by the name that extensions know.
    pub(in crate::workbench) fn focused_view(&self, window: &Window) -> Option<&'static str> {
        let views = [
            (
                self.values.list.is_focused(window),
                "workbench.debug.variablesView",
            ),
            (
                self.watch.list.is_focused(window),
                "workbench.debug.watchExpressionsView",
            ),
            (
                self.stack.is_focused(window),
                "workbench.debug.callStackView",
            ),
            (
                self.list.is_focused(window),
                "workbench.debug.breakPointsView",
            ),
            (
                self.scripts.list.is_focused(window),
                "workbench.debug.loadedScriptsView",
            ),
        ];
        let mut views = views.into_iter();
        views.find(|(is_focused, _)| *is_focused).map(|(_, id)| id)
    }

    /// What Code - OSS calls the kind of the chosen row in Watch, Call Stack
    /// and Loaded Scripts.
    pub(in crate::workbench) fn chosen_types(&self) -> [&'static str; 3] {
        let watched = match self.watch.list.chosen.as_ref().map(Vec::len) {
            None => "",
            Some(1) => "expression",
            Some(_) => "variable",
        };
        let called = match self.stack.chosen {
            Some(StackRow::Thread(_)) => "thread",
            Some(StackRow::Frame(_)) => "stackFrame",
            _ => "",
        };
        [watched, called, self.scripts.chosen_type()]
    }
}

impl Workbench {
    pub(in crate::workbench) fn choose_stack_row(
        &mut self,
        row: StackRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.debug.stack.chosen = Some(row);
        if let Some(focus) = &self.debug.stack.focus {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn open_stack_row(
        &mut self,
        row: &StackRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match row {
            StackRow::Thread(id) => {
                let mut threads = self.debug.threads.iter();
                if threads.any(|thread| thread.id == *id && thread.paused) {
                    self.debug_thread_action("thread", *id, self.debug.thread_revision);
                }
            }
            StackRow::Frame(id) => self.select_debug_frame(*id),
            StackRow::Quiet(id) => {
                self.debug.show_frames(*id);
                self.debug.stack.chosen = Some(StackRow::Frame(*id));
                cx.notify();
            }
            StackRow::More => self.debug_action("callStackMore", window, cx),
        }
    }

    /// The arrow of a thread. The frames are known for one thread only, so
    /// another one becomes that.
    pub(in crate::workbench) fn toggle_thread(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.debug.thread_id == Some(id) {
            self.debug.close_thread(self.debug.shows_frames(id));
            cx.notify();
        } else {
            self.open_stack_row(&StackRow::Thread(id), window, cx);
        }
    }

    pub(in crate::workbench) fn stack_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.debug.stack.is_focused(window) {
            return;
        }
        let list = list_commands::List::Stack;
        if event.keystroke.modifiers != Default::default() {
            if self.type_to(list, event, cx) {
                cx.stop_propagation();
            }
            return;
        }
        let typing = self.seeks_in(list);
        let rows = self.debug.shown_stack();
        let chosen = self.debug.stack.chosen.as_ref();
        let at = rows.iter().position(|row| Some(row) == chosen);
        let key = event.keystroke.key.as_str();
        let is_open = |id: &i64| self.debug.shows_frames(*id);
        if let Some(StackRow::Thread(id)) = self.debug.stack.chosen
            && ((key == "space" && !typing)
                || (key == "right" && !is_open(&id))
                || (key == "left" && is_open(&id)))
        {
            self.toggle_thread(id, window, cx);
        } else if key == "enter" || key == "space" && !typing {
            if let Some(at) = at {
                self.open_stack_row(&rows[at], window, cx);
            }
        } else if matches!(key, "left" | "right") {
            let next = match (key, at) {
                ("right", Some(at)) if matches!(rows[at], StackRow::Thread(_)) => at + 1,
                ("left", Some(at)) => {
                    let is_thread = |row: &StackRow| matches!(row, StackRow::Thread(_));
                    rows[..at].iter().rposition(is_thread).unwrap_or(at)
                }
                _ => return,
            };
            if let Some(row) = rows.get(next) {
                self.debug.stack.chosen = Some(row.clone());
                self.debug.stack.reveal.set(true);
                cx.notify();
            }
        } else if tree_find::moves(key) {
            if let Some(next) = tree_find::step(self.stops(list), rows.len(), at, key) {
                self.debug.go_in(list, next);
                cx.notify();
            }
        } else if !self.type_to(list, event, cx) {
            return;
        }
        cx.stop_propagation();
    }

    pub(super) fn stack_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, inner)) = PARTS.iter().find(|(part, _)| *part == id) {
            self.present_view(inner.view(), false, window, cx);
        } else if id == scripts::FOCUS {
            self.focus_scripts(window, cx);
        } else if id == COLLAPSE {
            self.debug.close_thread(true);
            cx.notify();
        } else if !self.debug.frames.is_empty() {
            self.copy_text(self.debug.stack_text(), cx);
        }
    }

    /// Loaded Scripts always stays in Run and Debug.
    fn focus_scripts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_side(Sidebar::Debug, window, cx);
        if !self.runs_programs() {
            return;
        }
        self.debug.collapsed[scripts::SECTION] = false;
        self.watch_scripts();
        self.enter_debug_list(scripts::SECTION);
        if let Some(focus) = self.debug.scripts.list.focus.clone() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// A list gets the keyboard. One of its rows is chosen then.
    pub(in crate::workbench) fn enter_debug_list(&mut self, section: usize) {
        match section {
            0 | 3 => {
                let pane = match section {
                    0 => values::Pane::Variables,
                    _ => values::Pane::Watch,
                };
                let rows = self.debug.shown_values(pane).into_iter();
                let mut trails = rows.map(|row| row.trail);
                let chosen = &self.debug.tree(pane).list.chosen;
                let first = trails.next();
                let is_known =
                    first == *chosen || trails.any(|trail| Some(&trail) == chosen.as_ref());
                if !is_known {
                    self.debug.tree_mut(pane).list.chosen = first;
                }
                self.debug.last_pane = pane;
                self.debug.tree(pane).list.reveal.set(true);
            }
            1 => {
                let rows = self.debug.shown_stack();
                let list = &mut self.debug.stack;
                if !list.chosen.as_ref().is_some_and(|row| rows.contains(row)) {
                    list.chosen = rows.into_iter().next();
                }
                list.reveal.set(true);
            }
            scripts::SECTION => {
                let rows = self.debug.scripts.shown();
                let mut keys = rows.into_iter().map(|row| row.key);
                let chosen = self.debug.scripts.list.chosen.clone();
                let first = keys.next();
                let is_known = chosen == first || keys.any(|key| Some(key) == chosen);
                let list = &mut self.debug.scripts.list;
                list.chosen = if is_known { chosen } else { first };
                list.reveal.set(true);
            }
            welcome::SECTION => {}
            _ => {
                let rows = self.debug.shown_points();
                let list = &mut self.debug.list;
                if !list.chosen.as_ref().is_some_and(|row| rows.contains(row)) {
                    list.chosen = rows.into_iter().next();
                }
                list.reveal.set(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: i64, name: &str, path: Option<&str>, source: Option<&str>) -> Frame {
        Frame {
            source_name: source.map(str::to_owned),
            id,
            name: name.into(),
            path: path.map(Into::into),
            line: 4,
            column: 1,
            ..Default::default()
        }
    }

    fn thread(id: i64) -> host::debug::Thread {
        host::debug::Thread {
            id,
            name: format!("Thread {id}"),
            paused: true,
            reason: None,
            menu: None,
        }
    }

    #[test]
    fn the_text_names_each_frame_with_its_place() {
        let debug = Debugger {
            frames: vec![
                frame(1, "add", Some("a.js"), None),
                frame(2, "eval", None, Some("made.js")),
                frame(3, "native", None, None),
            ],
            ..Default::default()
        };
        let lines = ["add (a.js:4)", "eval (made.js:4)", "native"];
        let text = debug.stack_text().replace("\r\n", "\n");
        assert_eq!(text, lines.join("\n"));
    }

    #[test]
    fn frames_stand_below_the_thread_that_they_belong_to() {
        let mut debug = Debugger {
            frames: vec![frame(1, "add", None, None)],
            more_frames: true,
            threads: vec![thread(8)],
            thread_id: Some(8),
            ..Default::default()
        };
        assert_eq!(debug.stack_rows(), [StackRow::Frame(1), StackRow::More]);
        debug.threads.insert(0, thread(7));
        debug.threads.push(thread(9));
        assert_eq!(
            debug.stack_rows(),
            [
                StackRow::Thread(7),
                StackRow::Thread(8),
                StackRow::Frame(1),
                StackRow::More,
                StackRow::Thread(9)
            ]
        );
    }

    #[test]
    fn a_thread_closes_until_its_program_stops_again() {
        let mut debug = Debugger {
            frames: vec![frame(1, "add", None, None)],
            threads: vec![thread(7), thread(8)],
            thread_id: Some(8),
            ..Default::default()
        };
        debug.stack.chosen = Some(StackRow::Frame(1));
        assert!(debug.shows_frames(8) && !debug.shows_frames(7));
        assert!(debug.close_thread(true) && !debug.close_thread(true));
        assert_eq!(debug.stack_rows(), [7, 8].map(StackRow::Thread));
        assert_eq!(debug.stack.chosen, Some(StackRow::Thread(8)));
        // The frames of another thread are not closed.
        debug.thread_id = Some(7);
        assert!(debug.shows_frames(7));
        assert!(debug.close_thread(false));
        // One thread has no row to close.
        debug.threads.truncate(1);
        assert!(!debug.close_thread(true) && debug.shows_frames(7));
    }
}
