//! Results of test runs. The extension host sends only what is new. All of it
//! is kept here, so that the Test Results view and the peek can show old runs.
mod commands;
mod log;
mod peek;
mod tree;
mod viewer;

use super::*;
use host::testing::{Failure, Message, Place, RunPatch, State, Task};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

pub(super) use commands::{Act, RowAction, handles, needs_peek, needs_run, spots_of};
pub(super) use peek::{CODE, FRAME, HEADER, Peek};
pub(super) use tree::{Kind, Tree, worst};
pub(super) use viewer::{Body, Snippet, Viewer};

/// What was written for a line, by the task, the file and the line.
type Located = BTreeMap<(usize, PathBuf, usize), Rc<str>>;

pub(super) struct Test {
    pub menu: Option<usize>,
    pub id: String,
    pub label: String,
    pub parents: Vec<String>,
    pub at: Option<Place>,
    pub can_run: bool,
    pub can_debug: bool,
    pub states: Vec<State>,
    pub failures: Vec<Failure>,
    /// The parts of the output of a task that this test wrote.
    output: Vec<(usize, std::ops::Range<usize>)>,
    pub located: Located,
}

impl Test {
    pub fn state(&self, task: usize) -> State {
        self.states.get(task).copied().unwrap_or_default()
    }

    pub fn failed(&self) -> bool {
        let bad = |state: &State| matches!(state, State::Failed | State::Errored);
        self.states.iter().any(bad)
    }

    /// Whether it says something about a task.
    fn wrote(&self, task: usize) -> bool {
        self.printed(task) || self.failures.iter().any(|failure| failure.task == task)
    }

    pub fn printed(&self, task: usize) -> bool {
        self.output.iter().any(|(of, _)| *of == task)
    }

    /// The last message of the tasks that failed, with its place among the
    /// failures. A test that has only output shows that.
    fn last_error(&self) -> Option<(usize, Option<usize>)> {
        let failed = |task: usize| matches!(self.state(task), State::Failed | State::Errored);
        let known = |place: &Option<Place>| place.is_some() || self.at.is_some();
        let messages = self.failures.iter().enumerate();
        let last = messages
            .filter(|(_, failure)| failed(failure.task) && known(&failure.location))
            .max_by_key(|(ix, failure)| (failure.task, *ix));
        last.map(|(ix, failure)| (failure.task, Some(ix)))
            .or_else(|| {
                let mut tasks = 0..self.states.len();
                let task = tasks.find(|task| failed(*task) && self.printed(*task))?;
                self.at.is_some().then_some((task, None))
            })
    }
}

pub(super) struct Run {
    pub menu: Option<usize>,
    pub id: String,
    order: u64,
    pub name: String,
    pub running: bool,
    pub continuous: bool,
    pub quiet: bool,
    pub tasks: Vec<Task>,
    pub tests: Vec<Test>,
    logs: Vec<log::Log>,
    index: HashMap<String, usize>,
    /// What no test has written.
    pub located: Located,
}

impl Run {
    pub fn test(&self, id: &str) -> Option<&Test> {
        self.tests.get(*self.index.get(id)?)
    }

    pub fn failed(&self) -> bool {
        self.tests.iter().any(Test::failed)
    }

    fn apply(&mut self, patch: RunPatch) -> Vec<Subject> {
        self.menu = patch.menu;
        self.order = patch.order;
        self.name = patch.name;
        self.running = patch.running;
        self.continuous = patch.continuous;
        self.quiet = patch.quiet;
        self.tasks = patch.tasks;
        self.logs.resize_with(self.tasks.len(), Default::default);
        for part in patch.output {
            if let Some(log) = self.logs.get_mut(part.task) {
                log.push(&part.text);
            }
            if let Some(at) = &part.at {
                let line = (part.task, at.name().to_owned(), at.start.line);
                let text = || viewer::plain(&part.text).into();
                self.located.entry(line).or_insert_with(text);
            }
        }
        let mut failed = Vec::new();
        for test in patch.tests {
            let ix = *self.index.entry(test.id.clone()).or_insert_with(|| {
                self.tests.push(Test {
                    menu: None,
                    id: test.id.clone(),
                    label: String::new(),
                    parents: Vec::new(),
                    at: None,
                    can_run: false,
                    can_debug: false,
                    states: Vec::new(),
                    failures: Vec::new(),
                    output: Vec::new(),
                    located: Located::new(),
                });
                self.tests.len() - 1
            });
            let own = &mut self.tests[ix];
            own.menu = test.menu;
            let before = own.failed();
            own.label = test.label;
            own.parents = test.parents;
            own.at = test.at;
            own.can_run = test.run;
            own.can_debug = test.debug;
            own.states = test.states;
            for message in test.messages {
                match message {
                    Message::Output { task, from, to, at } => {
                        if let (Some(at), Some(log)) = (at, self.logs.get(task)) {
                            let line = (task, at.name().to_owned(), at.start.line);
                            own.located
                                .insert(line, viewer::plain(log.part(&(from..to))).into());
                        }
                        match own.output.last_mut() {
                            // Lines often come one by one.
                            Some((of, range)) if *of == task && range.end == from => range.end = to,
                            _ => own.output.push((task, from..to)),
                        }
                    }
                    Message::Error(mut failure) => {
                        failure.title = viewer::title(&failure);
                        own.failures.push(*failure);
                    }
                }
            }
            if own.failed() && !before {
                failed.push(Subject {
                    run: self.id.clone(),
                    task: own.failures.last().map_or(0, |failure| failure.task),
                    test: Some(own.id.clone()),
                    message: own.failures.len().checked_sub(1),
                });
            }
        }
        failed
    }
}

/// What a result view shows: the output of a task, that of a test, or one of
/// the messages of a test.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Subject {
    pub run: String,
    pub task: usize,
    pub test: Option<String>,
    pub message: Option<usize>,
}

/// Which of the views of results.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Spot {
    Panel,
    Peek,
}

/// Kept with the window.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Memory {
    /// Whether the peek has the tree of results beside it.
    pub history: bool,
    /// The part of the width that the tree doesn't have.
    pub split: f32,
    pub filter: String,
    pub fuzzy: bool,
    /// Whether what tests write is shown behind its lines.
    pub inline_output: bool,
    /// How the Test Coverage view is sorted.
    pub coverage_order: coverage::Order,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            history: false,
            split: 0.5,
            filter: String::new(),
            fuzzy: false,
            inline_output: true,
            coverage_order: Default::default(),
        }
    }
}

/// The newest one comes first, and those that still run before all others.
#[derive(Default)]
pub(super) struct Runs(Vec<Run>);

impl std::ops::Deref for Runs {
    type Target = [Run];
    fn deref(&self) -> &[Run] {
        &self.0
    }
}

pub(super) struct Results {
    pub runs: Runs,
    /// Counts what the extension host has said about them.
    pub changes: u64,
    pub tree: Tree,
    pub viewer: Viewer,
    pub peek: Option<Peek>,
    pub memory: Memory,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// Where a result and its tree were drawn last.
    pub area: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

/// What changed with the last message of the extension host.
#[derive(Default)]
pub(super) struct News {
    started: Vec<String>,
    failed: Vec<Subject>,
}

impl Results {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            runs: Runs::default(),
            changes: 0,
            tree: Tree::default(),
            viewer: Viewer::default(),
            peek: None,
            memory: Memory::default(),
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            area: Default::default(),
        }
    }

    pub fn view(&self, spot: Spot) -> Option<(&Viewer, &Tree)> {
        match spot {
            Spot::Panel => Some((&self.viewer, &self.tree)),
            Spot::Peek => self.peek.as_ref().map(|peek| (&peek.viewer, &peek.tree)),
        }
    }

    fn view_mut(&mut self, spot: Spot) -> Option<(&mut Viewer, &mut Tree, &[Run])> {
        match spot {
            Spot::Panel => Some((&mut self.viewer, &mut self.tree, &self.runs)),
            Spot::Peek => {
                (self.peek.as_mut()).map(|peek| (&mut peek.viewer, &mut peek.tree, &*self.runs))
            }
        }
    }
}

impl Runs {
    pub fn run(&self, id: &str) -> Option<&Run> {
        self.iter().find(|run| run.id == id)
    }

    /// The one whose tasks are at the top of the tree.
    pub fn newest(&self) -> Option<&Run> {
        self.iter().find(|run| !run.tasks.is_empty())
    }

    pub fn failure(&self, subject: &Subject) -> Option<&Failure> {
        let test = self.run(&subject.run)?.test(subject.test.as_ref()?)?;
        test.failures.get(subject.message?)
    }

    pub fn test(&self, subject: &Subject) -> Option<&Test> {
        self.run(&subject.run)?.test(subject.test.as_ref()?)
    }

    fn valid(&self, subject: &Subject) -> bool {
        self.run(&subject.run).is_some_and(|run| {
            subject.task < run.tasks.len()
                && (subject.test.as_ref()).is_none_or(|test| run.test(test).is_some())
        })
    }

    /// The text without the parts that are too old to be kept.
    pub fn text(&self, subject: &Subject) -> Option<Cow<'_, str>> {
        if subject.message.is_some() {
            return Some(self.failure(subject)?.text.as_str().into());
        }
        let run = self.run(&subject.run)?;
        let log = run.logs.get(subject.task)?;
        let Some(test) = &subject.test else {
            return Some(log.since(0).into());
        };
        let own = run.test(test)?.output.iter();
        let parts = own.filter(|(task, _)| *task == subject.task);
        Some(parts.map(|(_, range)| log.part(range)).collect())
    }

    /// Where the output of a task ends, to go on from there.
    fn written(&self, subject: &Subject) -> Option<&log::Log> {
        if subject.test.is_some() {
            return None;
        }
        self.run(&subject.run)?.logs.get(subject.task)
    }

    pub(super) fn apply(&mut self, patches: Vec<RunPatch>, removed: &[String]) -> News {
        let mut news = News::default();
        for patch in patches {
            let ix = match self.iter().position(|run| run.id == patch.id) {
                Some(ix) => ix,
                None => {
                    self.0.push(Run {
                        menu: None,
                        id: patch.id.clone(),
                        order: 0,
                        name: String::new(),
                        running: false,
                        continuous: false,
                        quiet: false,
                        tasks: Vec::new(),
                        tests: Vec::new(),
                        logs: Vec::new(),
                        index: HashMap::new(),
                        located: Located::new(),
                    });
                    self.len() - 1
                }
            };
            let run = &mut self.0[ix];
            let empty = run.tasks.is_empty();
            news.failed.extend(run.apply(patch));
            // Only then there is something to show.
            if empty && !run.tasks.is_empty() {
                news.started.push(run.id.clone());
            }
        }
        self.0.retain(|run| !removed.contains(&run.id));
        self.0
            .sort_by_key(|run| std::cmp::Reverse((run.running, run.order)));
        news
    }

    /// Messages of the newest run, in the order of its tests.
    fn messages(&self) -> Vec<Subject> {
        let Some(run) = self.newest() else {
            return Vec::new();
        };
        (0..run.tasks.len())
            .flat_map(|task| run.tests.iter().map(move |test| (task, test)))
            .flat_map(|(task, test)| {
                let own = test.failures.iter().enumerate();
                own.filter(move |(_, failure)| failure.task == task)
                    .map(move |(message, _)| Subject {
                        run: run.id.clone(),
                        task,
                        test: Some(test.id.clone()),
                        message: Some(message),
                    })
            })
            .collect()
    }

    pub fn several_messages(&self) -> bool {
        self.messages().len() > 1
    }

    /// The message after or before the shown one. It goes around at the end.
    fn step(&self, from: Option<&Subject>, back: bool) -> Option<Subject> {
        let all = self.messages();
        let at = from.and_then(|from| all.iter().position(|subject| subject == from));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => all.len().checked_sub(1)?,
            (Some(at), false) => (at + 1) % all.len(),
            (Some(at), true) => (at + all.len() - 1) % all.len(),
        };
        all.get(next).cloned()
    }

    /// The last message about a test, in the newest run that has the test.
    pub fn last_message(&self, test: &str) -> Option<Subject> {
        let run = self.iter().find(|run| run.test(test).is_some())?;
        let failures = &run.test(test)?.failures;
        Some(Subject {
            run: run.id.clone(),
            task: failures.last()?.task,
            test: Some(test.to_owned()),
            message: Some(failures.len() - 1),
        })
    }

    /// Why a test failed, or the first test of a group that did, in the newest
    /// run that says how it went.
    fn first_error(&self, id: &str) -> Option<Subject> {
        let below =
            |test: &Test| (test.id.strip_prefix(id)).is_some_and(|rest| rest.starts_with('\0'));
        let ran = |test: &Test| test.states.iter().any(|state| *state != State::Unset);
        let run = self.iter().find(|run| {
            let mut tests = run.tests.iter();
            tests.any(|test| (test.id == id || below(test)) && ran(test))
        })?;
        let error = |test: &Test| {
            let (task, message) = test.last_error()?;
            Some(Subject {
                run: run.id.clone(),
                task,
                test: Some(test.id.clone()),
                message,
            })
        };
        let own = run.test(id).and_then(error);
        own.or_else(|| run.tests.iter().filter(|test| below(test)).find_map(error))
    }

    /// Everything the newest or shown run wrote, for checks.
    #[cfg(feature = "smoke")]
    pub fn all_text(&self, run: Option<&str>) -> String {
        let run = match run {
            Some(id) => self.run(id),
            None => self.newest(),
        };
        let Some(run) = run else {
            return String::new();
        };
        let mut text = String::new();
        for (task, log) in run.tasks.iter().zip(&run.logs) {
            text += &format!("{}\n{}\n", task.name, log.since(0));
        }
        for test in &run.tests {
            for failure in &test.failures {
                text += &format!("{}: {}\n", test.label, failure.text);
                if let Some(expected) = &failure.expected {
                    text += &format!("Expected: {expected}\n");
                }
                if let Some(actual) = &failure.actual {
                    text += &format!("Actual: {actual}\n");
                }
            }
        }
        text
    }
}

impl Workbench {
    #[cfg(feature = "smoke")]
    pub(super) fn test_log(&self) -> String {
        let past = self.testing.historical.as_ref();
        self.results
            .runs
            .all_text(past.map(|past| past.id.as_str()))
    }

    /// The extension host has stopped, and its runs with it.
    pub(super) fn clear_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_test_peek(window, cx);
        self.results.runs = Runs::default();
        self.results.changes += 1;
        self.results.tree = Tree::default();
        self.results.viewer.clear();
        self.leave_empty_results();
    }

    /// Without runs there is no such view in the panel.
    fn leave_empty_results(&mut self) {
        if self.results.runs.is_empty() {
            self.leave_tab(Bottom::TestResults);
        }
    }

    pub(super) fn update_results(
        &mut self,
        runs: Vec<RunPatch>,
        removed: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let news = self.results.runs.apply(runs, &removed);
        self.results.changes += 1;
        self.results.tree.rebuild(&self.results.runs);
        let newest = news.started.last().cloned();
        if let Some(id) = &newest {
            // The peek would show something that is no longer true.
            self.close_test_peek(window, cx);
            let subject = Subject {
                run: id.clone(),
                task: 0,
                test: None,
                message: None,
            };
            self.show_result(subject, Spot::Panel, window, cx);
        }
        self.sync_results(window, cx);
        self.open_results(newest.as_deref(), &news.failed, window, cx);
        self.check_test_peek(window, cx);
        self.leave_empty_results();
        cx.notify();
    }

    /// Views come by themselves as the settings want it, and never take the
    /// focus.
    fn open_results(
        &mut self,
        started: Option<&str>,
        failed: &[Subject],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let quiet = |id: &str| self.results.runs.run(id).is_none_or(|run| run.quiet);
        let open = self
            .settings
            .get("testing.automaticallyOpenTestResults", "")
            .as_str()
            .unwrap_or("openOnTestStart")
            .to_owned();
        let started = started.is_some_and(|id| !quiet(id));
        let broke = failed.iter().any(|subject| !quiet(&subject.run));
        match open.as_str() {
            "openOnTestStart" if started => self.reveal_results(),
            "openOnTestFailure" if broke => self.reveal_results(),
            "openExplorerOnTestStart" if started => {
                let focus = window.focused(cx);
                self.show_side(Sidebar::Testing, window, cx);
                if let Some(focus) = focus {
                    window.focus(&focus, cx);
                }
            }
            _ => {}
        }
        let peek = self.settings.get("testing.automaticallyOpenPeekView", "");
        let anywhere = peek == "failureAnywhere";
        if !anywhere && peek != "failureInVisibleDocument" || self.results.peek.is_some() {
            return;
        }
        let again = self
            .settings
            .get("testing.automaticallyOpenPeekViewDuringAutoRun", "")
            == true;
        let subject = failed.iter().find(|subject| {
            let (Some(run), Some(failure)) = (
                self.results.runs.run(&subject.run),
                self.results.runs.failure(subject),
            ) else {
                return false;
            };
            let path = failure.location.as_ref().and_then(|at| at.path.as_deref());
            (again || !run.continuous)
                && path.is_some_and(|path| anywhere || self.file_visible(path))
        });
        if let Some(subject) = subject.cloned() {
            self.peek_result(subject, window, cx);
        }
    }

    fn file_visible(&self, path: &Path) -> bool {
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        self.index(&path).is_some_and(|ix| self.groups.visible(ix))
    }

    /// Show the panel, but leave the focus where it is.
    fn reveal_results(&mut self) {
        self.raise_tab(Bottom::TestResults);
    }
}

#[cfg(test)]
mod tests;
