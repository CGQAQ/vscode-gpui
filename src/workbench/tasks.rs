//! A local task must have its exact launch plan reviewed in this workbench.
//! There is deliberately no command or key binding that approves a task.
mod view;

use super::*;
use host::tasks::{Review, TaskEvent};

const MAX_LINES: usize = 2_000;
const MAX_LINE_BYTES: usize = 4096;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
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

#[derive(Default)]
pub(super) struct Tasks {
    phase: Phase,
    repeatable: bool,
    name: String,
    lines: VecDeque<String>,
    scroll: UniformListScrollHandle,
}

impl Tasks {
    pub(super) fn reviewing(&self) -> Option<u64> {
        match self.phase {
            Phase::Review(id, _) => Some(id),
            _ => None,
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn input_command(&self) -> bool {
        matches!(&self.phase, Phase::Review(_, review) if review.input_command)
    }

    pub(super) fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Review(..)
                | Phase::Resolving(_)
                | Phase::Starting
                | Phase::Running
                | Phase::Restarting
                | Phase::Stopping
        )
    }

    pub(super) fn disconnected(&mut self) {
        self.repeatable = false;
        if self.busy() {
            self.phase = Phase::Failed("Task host disconnected");
        }
    }

    // Chunks can end in the middle of a line or CRLF sequence. Keep a bounded
    // tail so a long-running compiler cannot grow the native panel indefinitely.
    fn append(&mut self, text: &str) {
        if self.lines.is_empty() {
            self.lines.push_back(String::new());
        }
        for c in text.chars() {
            if c == '\n' {
                if self.lines.len() == MAX_LINES {
                    self.lines.pop_front();
                }
                self.lines.push_back(String::new());
                continue;
            }
            if c.is_control() && c != '\t' {
                continue;
            }
            let line = self.lines.back_mut().unwrap();
            if line.len() < MAX_LINE_BYTES {
                line.push(c);
                if line.len() >= MAX_LINE_BYTES {
                    line.push('…');
                }
            }
        }
        self.scroll.scroll_to_bottom();
    }

    #[cfg(feature = "smoke")]
    pub(super) fn exit_code(&self) -> Option<i32> {
        if let Phase::Exited(code) = self.phase {
            code
        } else {
            None
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn contains(&self, text: &str) -> bool {
        self.lines.iter().any(|line| line.contains(text))
    }
}

impl Workbench {
    pub(super) fn task_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if command == "stopTask" {
            if let Some(id) = self.tasks.reviewing() {
                self.answer_task(id, false, cx);
            } else if let Phase::Resolving(id) = self.tasks.phase {
                self.send(json!({"type":"cancelInput", "id":id}));
            } else if self.tasks.busy() {
                self.send(json!({"type":"task", "op":"stop"}));
                self.tasks.phase = Phase::Stopping;
                cx.notify();
            } else {
                self.message("info", "No task is running.", cx);
            }
            return;
        }
        if command == "restartTask" {
            if self.tasks.repeatable
                && matches!(self.tasks.phase, Phase::Running)
                && self.require_trust(cx)
            {
                self.send(json!({"type":"task", "op":"restart"}));
                self.tasks.phase = Phase::Restarting;
                cx.notify();
            } else {
                self.message("info", "No standalone task is running.", cx);
            }
            return;
        }
        if self.tasks.busy() || command == "showTasks" {
            self.show_bottom(Bottom::Tasks, window, cx);
            return;
        }
        if !self.require_trust(cx) || (self.host.is_none() && !self.start_host(window, cx)) {
            return;
        }
        if command == "rerunTask" {
            self.send(json!({"type":"task", "op":"rerun"}));
            return;
        }
        let group = match command {
            "buildTask" => Some("build"),
            "testTask" => Some("test"),
            _ => None,
        };
        self.send(json!({"type":"task", "op":"pick", "group":group}));
    }

    pub(super) fn review_task(
        &mut self,
        id: u64,
        review: Box<Review>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tasks.busy() || !self.trust.trusted {
            self.reply(id, false, Value::Null);
            return;
        }
        self.tasks = Tasks {
            name: review.name.clone(),
            phase: Phase::Review(id, review),
            ..Default::default()
        };
        self.show_bottom(Bottom::Tasks, window, cx);
    }

    pub(super) fn answer_task(&mut self, id: u64, approved: bool, cx: &mut Context<Self>) {
        if self.tasks.reviewing() != Some(id) {
            return;
        }
        let approved = approved && self.require_trust(cx);
        self.tasks.phase = match &self.tasks.phase {
            Phase::Review(_, _) if !approved => Phase::Cancelled,
            Phase::Review(_, review) if review.input_command => Phase::Resolving(id),
            Phase::Review(_, review) if review.more => Phase::Idle,
            _ => Phase::Starting,
        };
        self.reply(id, approved, json!(approved));
        cx.notify();
    }

    pub(super) fn task_event(
        &mut self,
        event: TaskEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tasks = &mut self.tasks;
        match event {
            TaskEvent::Reveal => return self.show_bottom(Bottom::Tasks, window, cx),
            TaskEvent::InputDone { id, ok } => {
                if matches!(tasks.phase, Phase::Resolving(current) if current == id) {
                    tasks.phase = if ok { Phase::Idle } else { Phase::Cancelled };
                }
            }
            TaskEvent::DismissReview { id } => {
                if tasks.reviewing() == Some(id)
                    || matches!(tasks.phase, Phase::Resolving(current) if current == id)
                {
                    tasks.phase = Phase::Cancelled;
                }
            }
            TaskEvent::Started { name, repeatable } => {
                tasks.repeatable = repeatable;
                tasks.name = name;
                tasks.phase = Phase::Running;
            }
            TaskEvent::Output { text } => tasks.append(&text),
            TaskEvent::Ended {
                code,
                error,
                cancelled,
            } => {
                tasks.phase = if cancelled {
                    Phase::Cancelled
                } else if let Some(error) = error {
                    tasks.append(&error);
                    Phase::Failed("Failed")
                } else {
                    Phase::Exited(code)
                };
                self.workspace.refresh();
                self.refresh_git(cx);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_stream_boundaries_and_bounds_task_output() {
        let mut tasks = Tasks::default();
        tasks.append("hello ");
        tasks.append("🌍\r");
        tasks.append("\nnext line");
        assert_eq!(tasks.lines, ["hello 🌍", "next line"]);
        tasks.append(&"😀".repeat(MAX_LINE_BYTES));
        assert!(tasks.lines[1].ends_with('…'));
        assert!(tasks.lines[1].len() < MAX_LINE_BYTES + 8);
        tasks.append(&"\n".repeat(MAX_LINES));
        tasks.append("end");
        assert_eq!(tasks.lines.len(), MAX_LINES);
        assert_eq!(tasks.lines.back().unwrap(), "end");
    }
}
