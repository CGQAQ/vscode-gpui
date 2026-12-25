//! Commands of the Test Results view and of the peek, and what the buttons in
//! the rows of results do.
use super::*;
use menus::MenuSpot;

const NEXT: &str = "testing.goToNextMessage";
const PREVIOUS: &str = "testing.goToPreviousMessage";
const COLLAPSE: &str = "testing.collapsePeekStack";
const OPEN: &str = "testing.openMessageInEditor";
const HISTORY: &str = "testing.toggleTestingPeekHistory";
const INLINE: &str = "testing.toggleInlineTestOutput";
const CLOSE: &str = "editor.closeTestPeek";
const PEEK: &str = "testing.openOutputPeek";
const OUTPUT: &str = "testing.showMostRecentOutput";
const LAYOUT: &str = "testing.toggleResultsViewLayout";
const RUN_STACK: &str = "testing.callStack.run";
const DEBUG_STACK: &str = "testing.callStack.debug";
const PANEL: &str = "workbench.panel.testResults";
const VIEW: &str = "workbench.panel.testResults.view.focus";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    needs_peek(id)
        || matches!(
            id,
            OPEN | HISTORY
                | INLINE
                | PEEK
                | OUTPUT
                | LAYOUT
                | RUN_STACK
                | DEBUG_STACK
                | PANEL
                | VIEW
        )
}

/// These only work while a peek is open.
pub(in crate::workbench) fn needs_peek(id: &str) -> bool {
    matches!(id, NEXT | PREVIOUS | COLLAPSE | CLOSE)
}

/// This one needs a run, whatever it says.
pub(in crate::workbench) fn needs_run(id: &str) -> bool {
    id == INLINE
}

/// What can be done with a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Act {
    Output,
    Cancel,
    Rerun,
    RerunFailed,
    DebugRun,
    DebugFailed,
    GoToTest,
    Run,
    Debug,
    GoToMessage,
}

/// What extensions add to a row. A test with one message has the menu of the
/// message as well.
pub(in crate::workbench) fn spots_of(runs: &Runs, kind: Kind) -> Vec<MenuSpot> {
    const ROW: &str = "testing/item/result";
    let in_message = |run: &Run, test: &Test, message: usize| {
        let failure = test.failures.get(message)?;
        let target = json!({"run":run.id, "message":failure.handle?});
        Some(MenuSpot::new(
            "testing/message/context",
            failure.menu,
            target,
        ))
    };
    match kind {
        Kind::Older(_) | Kind::Coverage => vec![],
        Kind::Run(run) => {
            let run = &runs[run];
            vec![MenuSpot::new(ROW, run.menu, json!({"run":run.id}))]
        }
        Kind::Task(run, task) => {
            let run = &runs[run];
            let target = json!({"run":run.id, "task":task});
            vec![MenuSpot::new(ROW, run.tasks[task].menu, target)]
        }
        Kind::Test {
            run,
            task,
            test,
            message,
        } => {
            let (run, test) = (&runs[run], &runs[run].tests[test]);
            let target = json!({"run":run.id, "task":task, "test":test.id});
            let message = message.and_then(|message| in_message(run, test, message));
            (std::iter::once(MenuSpot::new(ROW, test.menu, target)).chain(message)).collect()
        }
        Kind::Message {
            run, test, message, ..
        } => {
            let run = &runs[run];
            Vec::from_iter(in_message(run, &run.tests[test], message))
        }
    }
}

/// The menu of a row.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct RowAction {
    pub act: Act,
    pub spot: Spot,
    pub key: String,
}

impl Act {
    pub fn title(self, past: bool) -> &'static str {
        match self {
            Self::Output => "Show Result Output",
            Self::Cancel => "Cancel Test Run",
            Self::Rerun if past => "Rerun Test",
            Self::Rerun => "Rerun Last Run",
            Self::RerunFailed => "Rerun Failed Tests",
            Self::DebugRun => "Debug Last Run",
            Self::DebugFailed => "Debug Failed Tests",
            Self::GoToTest => "Go to Test",
            Self::Run => "Run Test",
            Self::Debug => "Debug Test",
            Self::GoToMessage => "Go to Error",
        }
    }
}

impl Results {
    /// The buttons of a row, in the order of VS Code.
    pub fn acts(&self, kind: Kind, spot: Spot) -> Vec<Act> {
        let mut acts = Vec::new();
        match kind {
            Kind::Older(_) | Kind::Coverage => {}
            Kind::Task(run, task) => {
                let run = &self.runs[run];
                acts.push(Act::Output);
                if run.tasks[task].running {
                    acts.push(Act::Cancel);
                } else {
                    acts.push(Act::Rerun);
                    acts.extend(run.failed().then_some(Act::RerunFailed));
                    acts.push(Act::DebugRun);
                    acts.extend(run.failed().then_some(Act::DebugFailed));
                }
            }
            Kind::Run(run) => {
                let run = &self.runs[run];
                acts.extend((run.tasks.len() == 1).then_some(Act::Output));
                acts.push(Act::Rerun);
                acts.extend(run.failed().then_some(Act::RerunFailed));
            }
            Kind::Test {
                run, task, test, ..
            }
            | Kind::Message {
                run, task, test, ..
            } => {
                let message = match kind {
                    Kind::Test { message, .. } => message,
                    Kind::Message { message, .. } => Some(message),
                    _ => None,
                };
                let test = &self.runs[run].tests[test];
                acts.extend(test.at.is_some().then_some(Act::GoToTest));
                acts.extend(test.printed(task).then_some(Act::Output));
                acts.extend(test.can_run.then_some(Act::Run));
                acts.extend(test.can_debug.then_some(Act::Debug));
                let place = message.and_then(|message| test.failures[message].location.as_ref());
                // The peek is at that place.
                let far = spot == Spot::Panel && place.is_some();
                acts.extend(far.then_some(Act::GoToMessage));
            }
        }
        acts
    }
}

impl Workbench {
    pub(in crate::workbench) fn result_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            PANEL | VIEW => self.show_bottom(Bottom::TestResults, window, cx),
            OUTPUT => {
                self.test_action("live", None, cx);
                let newest = self.results.runs.newest();
                let newest = newest.map(|run| Subject {
                    run: run.id.clone(),
                    task: 0,
                    test: None,
                    message: None,
                });
                if let Some(subject) = newest {
                    self.show_result(subject, Spot::Panel, window, cx);
                }
                self.show_bottom(Bottom::TestResults, window, cx);
            }
            PEEK => match self.message_here(cx) {
                Some(subject) => self.peek_result(subject, window, cx),
                None => self.message("info", "No test messages yet.", cx),
            },
            NEXT | PREVIOUS => {
                let Some(peek) = &self.results.peek else {
                    return;
                };
                let from = peek.viewer.subject.as_ref();
                if let Some(subject) = self.results.runs.step(from, id == PREVIOUS) {
                    self.peek_result(subject, window, cx);
                }
            }
            COLLAPSE => {
                if let Some(peek) = &mut self.results.peek {
                    for frame in &mut peek.viewer.frames {
                        frame.open = false;
                    }
                }
            }
            CLOSE => self.close_test_peek(window, cx),
            HISTORY => {
                self.results.memory.history ^= true;
            }
            INLINE => self.results.memory.inline_output ^= true,
            LAYOUT => {
                let left = self.settings.get("testing.resultsView.layout", "") == "treeLeft";
                let next = if left { "treeRight" } else { "treeLeft" };
                match self.write_preference(false, "testing.resultsView.layout", json!(next), cx) {
                    Ok(()) => self.apply_settings(cx),
                    Err(e) => self.message("error", format!("Could not save it. {e:#}"), cx),
                }
            }
            OPEN => {
                let spot = self.result_spot();
                let subject = self.results.view(spot).and_then(|v| v.0.subject.clone());
                if let Some(subject) = subject {
                    self.open_test_message(&subject, window, cx);
                }
            }
            RUN_STACK | DEBUG_STACK => self.run_stack(id, self.result_spot(), cx),
            _ => {}
        }
        cx.notify();
    }

    /// The view that commands without a place work on.
    fn result_spot(&self) -> Spot {
        if self.results.peek.is_some() {
            Spot::Peek
        } else {
            Spot::Panel
        }
    }

    pub(in crate::workbench) fn show_result(
        &mut self,
        subject: Subject,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewer = self.build_viewer(subject.clone(), spot, window, cx);
        let terminal = viewer.screen().map(|screen| screen.terminal.clone());
        if let Some((own, tree, runs)) = self.results.view_mut(spot) {
            *own = viewer;
            tree.reveal(&subject, runs);
        }
        // Until it's drawn and knows its size.
        if let Some(terminal) = terminal {
            self.fill_screen(&terminal, 80, cx);
        }
        if spot == Spot::Peek {
            self.note_peek_state();
        }
        self.scroll_to_result(spot);
        cx.notify();
    }

    fn scroll_to_result(&self, spot: Spot) {
        let Some((_, tree)) = self.results.view(spot) else {
            return;
        };
        let Some(row) = tree.position() else {
            return;
        };
        let scroll = match &self.results.peek {
            Some(peek) if spot == Spot::Peek => &peek.scroll,
            _ => &self.results.scroll,
        };
        scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    /// Choose a row by the mouse or a key.
    pub(in crate::workbench) fn pick_result(
        &mut self,
        spot: Spot,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, tree, runs)) = self.results.view_mut(spot) else {
            return;
        };
        let Some(ix) = tree.rows.iter().position(|row| row.key == key) else {
            return;
        };
        tree.selected = Some(key.to_owned());
        if tree.rows[ix].kind == Kind::Coverage {
            let id = if self.coverage.is_open() {
                coverage::CLOSE
            } else {
                coverage::OPEN
            };
            return self.coverage_command(id, window, cx);
        }
        let subject = tree.subject(ix, runs);
        let group = !matches!(tree.rows[ix].kind, Kind::Test { .. } | Kind::Message { .. });
        if group {
            tree.toggle(ix, runs);
        }
        match subject {
            // Opening a past run doesn't have to change what is shown.
            Some(subject) if !group => self.show_result(subject, spot, window, cx),
            _ => cx.notify(),
        }
    }

    /// Move the selection. Left and right close and open rows.
    pub(in crate::workbench) fn result_key(
        &mut self,
        spot: Spot,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified() {
            return false;
        }
        let Some((_, tree, runs)) = self.results.view_mut(spot) else {
            return false;
        };
        let Some(last) = tree.rows.len().checked_sub(1) else {
            return false;
        };
        let at = tree.position();
        let next = match key.key.as_str() {
            "down" => at.map_or(0, |at| (at + 1).min(last)),
            "up" => at.map_or(0, |at| at.saturating_sub(1)),
            "home" => 0,
            "end" => last,
            "left" | "right" => {
                let Some(at) = at else { return true };
                let open = key.key == "right";
                if tree.rows[at].open == Some(!open) {
                    tree.toggle(at, runs);
                    cx.notify();
                    return true;
                }
                if open {
                    (at + usize::from(tree.rows[at].open == Some(true))).min(last)
                } else {
                    let depth = tree.rows[at].depth;
                    (0..at)
                        .rev()
                        .find(|ix| tree.rows[*ix].depth < depth)
                        .unwrap_or(at)
                }
            }
            "enter" | "space" => {
                if let Some(key) = tree.selected.clone() {
                    self.pick_result(spot, &key, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        tree.selected = Some(tree.rows[next].key.clone());
        self.scroll_to_result(spot);
        cx.notify();
        true
    }

    pub(in crate::workbench) fn act_on_result(
        &mut self,
        RowAction { act, spot, key }: &RowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, tree)) = self.results.view(*spot) else {
            return;
        };
        // The rows may have changed while a menu was open.
        let Some(ix) = tree.rows.iter().position(|row| row.key == *key) else {
            return;
        };
        let Some(subject) = tree.subject(ix, &self.results.runs) else {
            return;
        };
        let run = Some(subject.run.as_str());
        match act {
            Act::Output => {
                let subject = Subject {
                    message: None,
                    ..subject
                };
                self.show_result(subject, *spot, window, cx);
            }
            Act::Cancel => self.test_action("cancel", run, cx),
            Act::Rerun => self.test_action("rerun", run, cx),
            Act::RerunFailed => self.test_action("failed", run, cx),
            Act::DebugRun => self.test_action("debugAgain", run, cx),
            Act::DebugFailed => self.test_action("debugFailed", run, cx),
            Act::Run => self.test_action("run", subject.test.as_deref(), cx),
            Act::Debug => self.test_action("debug", subject.test.as_deref(), cx),
            Act::GoToTest => {
                let place = self
                    .results
                    .runs
                    .test(&subject)
                    .and_then(|test| test.at.clone());
                self.open_test_place(place.as_ref(), window, cx);
            }
            Act::GoToMessage => {
                let failure = self.results.runs.failure(&subject);
                let place = failure.and_then(|failure| failure.location.clone());
                self.open_test_place(place.as_ref(), window, cx);
            }
        }
    }

    pub(in crate::workbench) fn open_test_place(
        &mut self,
        place: Option<&Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = place else { return };
        let Some(path) = &place.path else {
            // Only the extension host can read other places.
            if let Ok(uri) = url::Url::parse(&place.uri) {
                let plain = |part: &str| {
                    let bytes = percent_encoding::percent_decode_str(part);
                    bytes.decode_utf8_lossy().into_owned()
                };
                let uri = json!({
                    "scheme": uri.scheme(), "authority": plain(uri.authority()),
                    "path": plain(uri.path()), "query": plain(uri.query().unwrap_or_default()),
                    "fragment": plain(uri.fragment().unwrap_or_default()),
                });
                self.send(json!({"type": "command", "id": "vscode.open", "args": [uri]}));
            }
            return;
        };
        let placement = host::Placement {
            reveal: true,
            ..Default::default()
        };
        self.open_file_as(path, Some(place.start), false, placement, window, cx);
    }

    /// The code around a place of the call stack.
    pub(in crate::workbench) fn toggle_frame(
        &mut self,
        spot: Spot,
        ix: usize,
        cx: &mut Context<Self>,
    ) {
        let view = self.results.view_mut(spot);
        if let Some(frame) = view.and_then(|(viewer, ..)| viewer.frames.get_mut(ix)) {
            frame.open = !frame.open;
            cx.notify();
        }
    }

    pub(in crate::workbench) fn open_frame(
        &mut self,
        spot: Spot,
        ix: usize,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let frame = self.results.view(spot).and_then(|v| v.0.frames.get(ix));
        let mut place = frame.and_then(|frame| frame.at.clone());
        if let (Some(place), Some(line)) = (&mut place, line)
            && place.start.line != line
        {
            place.start = Pos { line, character: 0 };
        }
        self.open_test_place(place.as_ref(), window, cx);
    }

    /// Run the test of a call stack again. For the output of a task that is
    /// its run.
    pub(in crate::workbench) fn run_stack(&mut self, id: &str, spot: Spot, cx: &mut Context<Self>) {
        let subject = self.results.view(spot).and_then(|v| v.0.subject.clone());
        let Some(subject) = subject else { return };
        let (op, id) = match (&subject.test, id == DEBUG_STACK) {
            (Some(test), false) => ("run", test),
            (Some(test), true) => ("debug", test),
            (None, false) => ("rerun", &subject.run),
            (None, true) => ("debugAgain", &subject.run),
        };
        self.test_action(op, Some(id), cx);
    }

    /// Show a result in a tab of its own.
    fn open_test_message(
        &mut self,
        subject: &Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let failure = self
            .results
            .runs
            .failure(subject)
            .cloned()
            .unwrap_or_default();
        if let (Some(expected), Some(actual)) = (failure.expected, failure.actual) {
            let editor = viewer::compare(subject, expected, actual);
            self.show_diff(editor, Default::default(), window, cx);
            return;
        }
        let Some(text) = self.results.runs.text(subject) else {
            return;
        };
        let text = viewer::plain(&text).replace("\r\n", "\n");
        let title = if subject.message.is_some() {
            "Test Message"
        } else {
            "Test Output"
        };
        let saved = document::FileContents::from_disk(text, Default::default(), None);
        let ix = self.add_doc(None, saved, window, cx);
        if let Some(doc) = self.tabs[ix].doc_mut() {
            doc.title = title.into();
            doc.address = None;
        }
        self.place_tab(ix, Default::default(), window, cx);
    }
}
