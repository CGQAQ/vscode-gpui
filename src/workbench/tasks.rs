//! Keep reviewed task graphs separate, including nested requests from debug
//! launches. Picker and toolbar callbacks refer to stable run keys, never rows.
mod commands;
mod configure;
pub(super) use commands::*;
pub(super) use configure::automatic::{FolderMenu, MANAGE};
mod view;
pub(super) use configure::{CONFIGURE, Config, DEFAULT_BUILD, DEFAULT_TEST, Source, Target};

use super::*;
use host::tasks::{Review, TaskEvent};

const MAX_ENDED: usize = 16;
const MAX_LINES: usize = 2_000;
const MAX_LINE_BYTES: usize = 4096;
const MAX_BYTES: usize = 1024 * 1024;

enum Phase {
    Review(u64, Box<Review>),
    Resolving(u64),
    Starting,
    Running,
    Restarting,
    Stopping,
    Cancelled,
    Failed(&'static str),
    Exited(Option<i32>),
}

impl Phase {
    fn busy(&self) -> bool {
        !matches!(self, Self::Cancelled | Self::Failed(_) | Self::Exited(_))
    }

    fn label(&self) -> String {
        let text = match self {
            Self::Review(..) => "Awaiting review",
            Self::Resolving(_) => "Waiting for command…",
            Self::Starting => "Starting…",
            Self::Running => "Running",
            Self::Restarting => "Restarting…",
            Self::Stopping => "Stopping…",
            Self::Cancelled => "Cancelled",
            Self::Failed(message) => message,
            Self::Exited(Some(code)) => {
                return phrase(&format!("Exited with code {code}")).into_owned();
            }
            Self::Exited(None) => "Stopped",
        };
        say(text).to_owned()
    }
}

struct Run {
    key: u64,
    id: String,
    name: String,
    source: String,
    phase: Phase,
    repeatable: bool,
    lines: VecDeque<String>,
    bytes: usize,
    scroll: UniformListScrollHandle,
}

impl Run {
    fn reviewing(&self) -> Option<u64> {
        if let Phase::Review(id, _) = self.phase {
            Some(id)
        } else {
            None
        }
    }

    fn approve(&mut self) {
        self.phase = match &self.phase {
            Phase::Review(id, review) if review.input_command => Phase::Resolving(*id),
            _ => Phase::Starting,
        };
    }

    // Bound both long individual lines and aggregate memory across output
    // histories. Stream chunks may split a line or a CRLF sequence.
    fn append(&mut self, text: &str) {
        if self.lines.is_empty() {
            self.lines.push_back(String::new());
        }
        for c in text.chars() {
            if c == '\n' {
                self.lines.push_back(String::new());
            } else if !c.is_control() || c == '\t' {
                let line = self.lines.back_mut().unwrap();
                if line.len() < MAX_LINE_BYTES {
                    line.push(c);
                    self.bytes += c.len_utf8();
                    if line.len() >= MAX_LINE_BYTES {
                        line.push('…');
                        self.bytes += '…'.len_utf8();
                    }
                }
            }
            while self.lines.len() > MAX_LINES || self.bytes > MAX_BYTES {
                self.bytes -= self.lines.pop_front().unwrap().len();
            }
        }
        self.scroll.scroll_to_bottom();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Show,
    Running,
    Stop,
    Restart,
}

pub(super) struct Menu {
    pub action: Action,
    pub items: Vec<(u64, String, String)>,
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        match self.action {
            Action::Show => "Select Task Output",
            Action::Running => "Show Running Tasks",
            Action::Stop => "Select a Task to Terminate",
            Action::Restart => "Select a Task to Restart",
        }
    }
}

#[derive(Default)]
pub(super) struct Tasks {
    items: Vec<Run>,
    selected: Option<u64>,
    next: u64,
    discovery: u64,
    folder: configure::automatic::FolderTasks,
    /// The notifications of the system, which the checks don't show.
    #[cfg(feature = "smoke")]
    pub told: Vec<String>,
}

impl Tasks {
    fn current(&self) -> Option<&Run> {
        self.items.iter().find(|r| Some(r.key) == self.selected)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Run> {
        self.items.iter_mut().find(|r| r.id == id)
    }

    fn insert(&mut self, id: String, name: String, source: String, phase: Phase) {
        self.add(id, name, source, phase);
        if self.reviewing().is_none() {
            self.selected = Some(self.next);
        }
    }

    /// Adds a run without showing it.
    fn add(&mut self, id: String, name: String, source: String, phase: Phase) {
        self.next += 1;
        self.items.push(Run {
            key: self.next,
            id,
            name,
            source,
            phase,
            repeatable: false,
            lines: VecDeque::new(),
            bytes: 0,
            scroll: UniformListScrollHandle::default(),
        });
    }

    fn review(&mut self, id: u64, review: Box<Review>) -> bool {
        // Debug configuration commands have request IDs but no task run.
        let run = review.run.clone().unwrap_or_else(|| format!("input-{id}"));
        if let Some(item) = self.find_mut(&run) {
            if !matches!(item.phase, Phase::Starting) {
                return false;
            }
            item.name.clone_from(&review.name);
            item.source.clone_from(&review.source);
            item.phase = Phase::Review(id, review);
        } else {
            self.insert(
                run,
                review.name.clone(),
                review.source.clone(),
                Phase::Review(id, review),
            );
        }
        self.next_review();
        true
    }

    fn next_review(&mut self) {
        if self.reviewing().is_none()
            && let Some(first) = self
                .items
                .iter()
                .filter_map(|r| Some((r.reviewing()?, r.key)))
                .min()
        {
            self.selected = Some(first.1);
        }
    }

    fn answer(&mut self, id: u64, approved: bool) -> bool {
        let Some(item) = self
            .items
            .iter_mut()
            .find(|r| Some(r.key) == self.selected && r.reviewing() == Some(id))
        else {
            return false;
        };
        match approved {
            true => item.approve(),
            false => item.phase = Phase::Cancelled,
        }
        self.next_review();
        self.trim();
        true
    }

    /// Lets one go on that needs no answer from the user.
    fn accept(&mut self, id: u64) {
        let mut items = self.items.iter_mut();
        if let Some(item) = items.find(|run| run.reviewing() == Some(id)) {
            item.approve();
        }
        self.next_review();
        self.trim();
    }

    fn trim(&mut self) {
        let mut excess = self
            .items
            .iter()
            .filter(|r| !r.phase.busy())
            .count()
            .saturating_sub(MAX_ENDED);
        self.items.retain(|r| {
            if excess > 0 && !r.phase.busy() && Some(r.key) != self.selected {
                excess -= 1;
                false
            } else {
                true
            }
        });
    }

    fn input_done(&mut self, id: u64, ok: bool) {
        let Some(i) = self.items.iter().position(|r| {
            matches!(r.phase, Phase::Resolving(current) if current == id)
                || r.reviewing() == Some(id)
        }) else {
            return;
        };
        if ok {
            // The command only supplied an input. No execution has been approved.
            let removed = self.items.remove(i);
            if self.selected == Some(removed.key) {
                self.selected = self.items.last().map(|r| r.key);
            }
        } else {
            self.items[i].phase = Phase::Cancelled;
        }
        self.next_review();
        self.trim();
    }

    fn update(&mut self, event: TaskEvent) {
        match event {
            TaskEvent::Detected { .. } | TaskEvent::Log { .. } | TaskEvent::Finished { .. } => {}
            TaskEvent::FolderReviewed { token } => self.folder.finish(token),
            TaskEvent::Reveal { run } => {
                if let Some(id) = run
                    && let Some(item) = self.find_mut(&id)
                {
                    self.selected = Some(item.key);
                }
            }
            TaskEvent::InputDone { id, ok } => self.input_done(id, ok),
            TaskEvent::DismissReview { id } => self.input_done(id, false),
            TaskEvent::Started {
                run,
                name,
                repeatable,
            } => {
                let Some(item) = self.find_mut(&run) else {
                    return;
                };
                if !matches!(item.phase, Phase::Starting | Phase::Stopping) {
                    return;
                }
                item.repeatable = repeatable;
                item.name = name;
                if !matches!(item.phase, Phase::Stopping) {
                    item.phase = Phase::Running;
                }
            }
            TaskEvent::Split { run, name, source } => {
                self.add(run, name, source, Phase::Running);
                self.items.last_mut().unwrap().repeatable = true;
            }
            TaskEvent::Output { run, text } => {
                if let Some(item) = self.find_mut(&run)
                    && matches!(
                        item.phase,
                        Phase::Running | Phase::Stopping | Phase::Restarting
                    )
                {
                    item.append(&text);
                }
            }
            TaskEvent::Ended {
                run,
                code,
                error,
                cancelled,
            } => {
                let Some(item) = self.find_mut(&run) else {
                    return;
                };
                if !item.phase.busy() {
                    return;
                }
                item.phase = if cancelled {
                    Phase::Cancelled
                } else if let Some(error) = error {
                    item.append(&error);
                    Phase::Failed("Failed")
                } else {
                    Phase::Exited(code)
                };
                self.next_review();
                self.trim();
            }
        }
    }

    fn menu(&self, action: Action) -> Menu {
        let items = self
            .items
            .iter()
            .rev()
            .filter(|r| match action {
                Action::Show => true,
                Action::Running | Action::Stop => r.phase.busy(),
                Action::Restart => r.repeatable && matches!(r.phase, Phase::Running),
            })
            .map(|r| {
                let mark = if Some(r.key) == self.selected {
                    "✓ "
                } else {
                    ""
                };
                (
                    r.key,
                    r.name.clone(),
                    format!("{mark}#{} · {} · {}", r.key, r.phase.label(), r.source),
                )
            })
            .collect();
        Menu { action, items }
    }

    pub(super) fn label(&self) -> Option<String> {
        let run = self.current()?;
        let reviews = self
            .items
            .iter()
            .filter(|r| r.reviewing().is_some())
            .count();
        Some(if reviews > 0 {
            format!("{reviews} pending · {}", run.name)
        } else {
            format!("#{} · {}", run.key, run.name)
        })
    }

    pub(super) fn reviewing(&self) -> Option<u64> {
        self.current()?.reviewing()
    }

    pub(super) fn busy(&self) -> bool {
        self.items.iter().any(|r| r.phase.busy())
    }

    /// The names of the ones that run, for the checks.
    #[cfg(feature = "smoke")]
    pub(super) fn running(&self) -> Vec<&str> {
        let busy = self.items.iter().filter(|run| run.phase.busy());
        busy.map(|run| run.name.as_str()).collect()
    }

    pub(super) fn disconnected(&mut self) {
        self.folder.disconnect();
        for run in &mut self.items {
            run.repeatable = false;
            if run.phase.busy() {
                run.phase = Phase::Failed("Task host disconnected");
            }
        }
        self.trim();
    }

    #[cfg(feature = "smoke")]
    pub(super) fn count_running(&self) -> usize {
        self.items.iter().filter(|r| r.phase.busy()).count()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn exit_code(&self) -> Option<i32> {
        if let Phase::Exited(code) = self.current()?.phase {
            code
        } else {
            None
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn contains(&self, text: &str) -> bool {
        self.current()
            .is_some_and(|r| r.lines.iter().any(|line| line.contains(text)))
    }
}

impl Workbench {
    pub(super) fn choose_task_run(
        &mut self,
        action: Action,
        key: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trusted = self.is_trusted();
        let Some(item) = self.tasks.items.iter_mut().find(|r| r.key == key) else {
            return;
        };
        match action {
            Action::Show | Action::Running => {
                self.tasks.selected = Some(key);
                self.show_bottom(Bottom::Tasks, window, cx);
            }
            Action::Stop => {
                match item.phase {
                    Phase::Review(id, _) => {
                        item.phase = Phase::Cancelled;
                        self.reply(id, false, Value::Null);
                        self.tasks.next_review();
                        self.tasks.trim();
                    }
                    Phase::Resolving(id) => self.send(json!({"type":"cancelInput", "id":id})),
                    Phase::Starting | Phase::Running | Phase::Restarting => {
                        item.phase = Phase::Stopping;
                        let id = item.id.clone();
                        self.send(json!({"type":"task", "op":"stop", "run":id}));
                    }
                    _ => return,
                }
                cx.notify();
            }
            Action::Restart
                if item.repeatable && matches!(item.phase, Phase::Running) && trusted =>
            {
                item.phase = Phase::Restarting;
                let id = item.id.clone();
                self.send(json!({"type":"task", "op":"restart", "run":id}));
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn task_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if command == "showTasks" {
            self.show_bottom(Bottom::Tasks, window, cx);
            return;
        }
        let action = match command {
            "switchTask" => Some(Action::Show),
            "runningTasks" => Some(Action::Running),
            "stopTask" => Some(Action::Stop),
            "restartTask" => Some(Action::Restart),
            _ => None,
        };
        if let Some(action) = action {
            let menu = self.tasks.menu(action);
            if menu.items.is_empty() {
                self.message(
                    "info",
                    if action == Action::Restart {
                        "No standalone task is running."
                    } else {
                        "No matching tasks."
                    },
                    cx,
                );
            } else if menu.items.len() == 1 && action != Action::Show {
                self.choose_task_run(action, menu.items[0].0, window, cx);
            } else {
                self.pick(Picker::TaskRuns(menu), window, cx);
            }
            return;
        }
        if command == "stopTasks" {
            self.send(json!({"type":"task","op":"stopAll"}));
            return;
        }
        if !self.require_trust_in_folder(cx)
            || (self.host.is_none() && !self.start_host(window, cx))
        {
            return;
        }
        match command {
            "rerunTask" => self.send(json!({"type":"task", "op":"rerun"})),
            "restartTasks" => self.send(json!({"type":"task", "op":"restartAll"})),
            _ => {
                let group = match command {
                    "buildTask" => Some("build"),
                    "testTask" => Some("test"),
                    "cleanTask" => Some("clean"),
                    "rebuildTask" => Some("rebuild"),
                    _ => None,
                };
                self.send(json!({"type":"task", "op":"pick", "group":group}));
            }
        }
    }

    pub(super) fn review_task(
        &mut self,
        id: u64,
        review: Box<Review>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let with_folder = review.folder_token;
        if !self.is_trusted()
            || !self.check_folder_task(with_folder, cx)
            || !self.tasks.review(id, review)
        {
            self.reply(id, false, Value::Null);
            return;
        }
        // Trust is enough for a task that somebody runs, as in VS Code. One
        // that starts with the folder waits until the user has seen it.
        if with_folder.is_some() {
            self.show_bottom(Bottom::Tasks, window, cx);
        } else {
            self.tasks.accept(id);
            self.reply(id, true, json!(true));
            cx.notify();
        }
    }

    pub(super) fn answer_task(&mut self, id: u64, approved: bool, cx: &mut Context<Self>) {
        if self.tasks.reviewing() != Some(id) {
            return;
        }
        let token = self.tasks.current().and_then(|run| match &run.phase {
            Phase::Review(_, review) => review.folder_token,
            _ => None,
        });
        let approved =
            approved && self.require_trust_in_folder(cx) && self.check_folder_task(token, cx);
        if self.tasks.answer(id, approved) {
            self.reply(id, approved, json!(approved));
            cx.notify();
        }
    }

    fn task_finished(&mut self, text: String, w: &Window, cx: &mut Context<Self>) {
        if !self.is_in_use(w) {
            front::alert(text.clone(), w, cx);
            #[cfg(feature = "smoke")]
            self.tasks.told.push(text);
        }
    }

    pub(super) fn task_event(
        &mut self,
        event: TaskEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let TaskEvent::Detected { token, items } = event {
            return self.detected_tasks(token, items, window, cx);
        }
        if let TaskEvent::Finished { text } = event {
            return self.task_finished(text, window, cx);
        }
        let reveal = matches!(event, TaskEvent::Reveal { .. });
        let ended = matches!(event, TaskEvent::Ended { .. });
        if let TaskEvent::Ended {
            code,
            error,
            cancelled: false,
            ..
        } = &event
        {
            let done = *code == Some(0) && error.is_none();
            self.signal(
                if done {
                    signals::Signal::TaskCompleted
                } else {
                    signals::Signal::TaskFailed
                },
                cx,
            );
        }
        self.log_task(&event);
        self.tasks.update(event);
        if reveal {
            self.show_bottom(Bottom::Tasks, window, cx);
        }
        if ended {
            self.workspace.refresh();
            self.refresh_git(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review(run: &str, input: bool) -> Box<Review> {
        serde_json::from_value(json!({
            "name":"Compile","source":"project","command":["compile"],"cwd":"/project",
            "environment":[], "run":run, "inputCommand":input
        }))
        .unwrap()
    }

    fn started(id: &str) -> TaskEvent {
        TaskEvent::Started {
            run: id.into(),
            name: "Compile".into(),
            repeatable: true,
        }
    }

    #[test]
    fn a_task_that_goes_on_gets_a_row_and_leaves_the_shown_one() {
        let mut tasks = Tasks::default();
        tasks.review(1, review("build", false));
        assert!(tasks.answer(1, true));
        tasks.update(started("build"));
        let shown = tasks.selected;
        tasks.update(TaskEvent::Split {
            run: "watch".into(),
            name: "Watch".into(),
            source: "project".into(),
        });
        tasks.update(ended("build"));
        assert_eq!(tasks.selected, shown);
        assert!(tasks.busy());
        tasks.update(TaskEvent::Output {
            run: "watch".into(),
            text: "again".into(),
        });
        let rows = |tasks: &Tasks, action| tasks.menu(action).items.len();
        assert_eq!(rows(&tasks, Action::Running), 1);
        assert_eq!(rows(&tasks, Action::Restart), 1);
        assert_eq!(tasks.items[1].lines, ["again"]);
        let note = tasks.note(&ended("watch")).unwrap().1;
        assert_eq!(note, "#2 Watch ended.");
        tasks.update(ended("watch"));
        assert!(!tasks.busy());
    }

    fn ended(id: &str) -> TaskEvent {
        TaskEvent::Ended {
            run: id.into(),
            code: Some(0),
            error: None,
            cancelled: false,
        }
    }

    #[test]
    fn independent_reviews_and_stale_clicks_cannot_replace_the_selected_command() {
        let mut tasks = Tasks::default();
        assert!(tasks.review(1, review("a", false)));
        assert!(tasks.review(2, review("b", false)));
        assert!(!tasks.review(3, review("b", false)));
        assert_eq!(tasks.reviewing(), Some(1));
        assert!(!tasks.answer(2, true));
        assert!(tasks.answer(1, true));
        assert_eq!(tasks.reviewing(), Some(2));
        assert!(!tasks.answer(1, true));
        tasks.update(started("a"));
        assert!(tasks.answer(2, false));
        tasks.update(started("b"));
        assert_eq!(tasks.menu(Action::Running).items.len(), 1);
        assert!(matches!(tasks.current().unwrap().phase, Phase::Cancelled));
        tasks.update(ended("a"));
        assert!(!tasks.busy());
    }

    #[test]
    fn later_dependency_and_input_responses_are_scoped_to_their_run() {
        let mut tasks = Tasks::default();
        assert!(tasks.review(5, review("a", true)));
        assert!(tasks.answer(5, true));
        assert!(tasks.review(6, review("b", false)));
        tasks.update(TaskEvent::InputDone { id: 5, ok: true });
        assert_eq!(tasks.reviewing(), Some(6));
        assert!(tasks.answer(6, true));
        assert!(tasks.review(7, review("a", false)));
        assert!(tasks.review(8, review("b", false)));
        tasks.update(TaskEvent::DismissReview { id: 6 });
        tasks.update(TaskEvent::DismissReview { id: 7 });
        assert_eq!(tasks.reviewing(), Some(8));
        assert!(tasks.answer(8, true));
        tasks.update(started("b"));
        tasks.disconnected();
        assert!(tasks.menu(Action::Restart).items.is_empty());
        assert!(!tasks.busy());
    }

    #[test]
    fn runs_that_need_no_answer_leave_the_open_review_alone() {
        let mut tasks = Tasks::default();
        assert!(tasks.review(1, review("folder", false)));
        assert!(tasks.review(2, review("a", true)));
        tasks.accept(2);
        assert!(matches!(
            tasks.find_mut("a").unwrap().phase,
            Phase::Resolving(2)
        ));
        tasks.update(TaskEvent::InputDone { id: 2, ok: true });
        assert!(tasks.review(3, review("a", false)));
        tasks.accept(3);
        tasks.update(started("a"));
        assert!(matches!(tasks.find_mut("a").unwrap().phase, Phase::Running));
        assert_eq!(tasks.reviewing(), Some(1));
        assert!(tasks.answer(1, true));
        assert!(tasks.review(4, review("b", false)));
        tasks.accept(4);
        assert_eq!(tasks.label().unwrap(), "#4 · Compile");
    }

    #[test]
    fn preserves_stream_boundaries_and_bounds_task_output() {
        let mut tasks = Tasks::default();
        tasks.insert("a".into(), "Task".into(), String::new(), Phase::Running);
        let run = tasks.find_mut("a").unwrap();
        run.append("hello ");
        run.append("🌍\r");
        run.append("\nnext line");
        assert_eq!(run.lines, ["hello 🌍", "next line"]);
        run.append(&"😀".repeat(MAX_LINE_BYTES));
        assert!(run.lines[1].ends_with('…'));
        assert!(run.lines[1].len() < MAX_LINE_BYTES + 8);
        run.append(&"\n".repeat(MAX_LINES));
        run.append("end");
        assert_eq!(run.lines.len(), MAX_LINES);
        assert_eq!(run.lines.back().unwrap(), "end");
        run.append(&("x".repeat(MAX_LINE_BYTES) + "\n").repeat(MAX_BYTES / MAX_LINE_BYTES + 4));
        assert!(run.bytes <= MAX_BYTES);
        assert_eq!(run.bytes, run.lines.iter().map(String::len).sum::<usize>());
    }

    #[test]
    fn finished_logs_are_bounded_without_evicting_live_runs_or_accepting_late_output() {
        let mut tasks = Tasks::default();
        tasks.insert(
            "active".into(),
            "Same".into(),
            String::new(),
            Phase::Running,
        );
        for i in 0..MAX_ENDED + 3 {
            let run = i.to_string();
            tasks.insert(run.clone(), "Same".into(), String::new(), Phase::Running);
            tasks.update(TaskEvent::Output {
                run: run.clone(),
                text: run.clone(),
            });
            tasks.update(ended(&run));
            tasks.update(TaskEvent::Output {
                run,
                text: "late".into(),
            });
        }
        assert_eq!(tasks.items.len(), MAX_ENDED + 1);
        assert!(tasks.busy());
        assert!(tasks.find_mut("0").is_none());
        assert_eq!(
            tasks.current().unwrap().lines[0],
            (MAX_ENDED + 2).to_string()
        );
        tasks.update(TaskEvent::Reveal {
            run: Some("active".into()),
        });
        assert!(tasks.current().unwrap().lines.is_empty());
    }
}
