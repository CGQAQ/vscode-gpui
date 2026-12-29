//! Commands around tasks: the files with the tasks of the user and the
//! workspace, the log, and the task of the terminal in front.
use super::*;

pub(in crate::workbench) const USER: &str = "workbench.action.tasks.openUserTasks";
pub(in crate::workbench) const WORKSPACE: &str = "workbench.action.tasks.openWorkspaceFileTasks";
pub(in crate::workbench) const LOG: &str = "workbench.action.tasks.showLog";
pub(in crate::workbench) const RERUN: &str = "workbench.action.tasks.rerunForActiveTerminal";

/// Keys that work in the terminal of a task only.
pub(in crate::workbench) const KEYS: [(&str, &str); 1] = [(RERUN, "ctrl-shift-r")];

/// The log in Output.
const CHANNEL: (&str, &str) = ("tasks", "Tasks");

/// The file of the user before it has any tasks.
pub(in crate::workbench) const EMPTY: &str = r#"{
    // You can run these tasks in every folder. An example:
    // { "label": "Greet", "type": "shell", "command": "echo Hello" }
    "version": "2.0.0",
    "tasks": [
    ]
}
"#;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    [USER, WORKSPACE, LOG, RERUN].contains(&id)
}

impl Tasks {
    /// What an event says in the log.
    pub(super) fn note(&self, event: &TaskEvent) -> Option<(usize, String)> {
        let number = |id: &str| {
            let run = self.items.iter().find(|run| run.id == id)?;
            Some((run.key, run.name.as_str()))
        };
        Some(match event {
            TaskEvent::Log { level, text } => {
                let level = match level.as_str() {
                    "error" => output::ERROR,
                    "warning" => output::WARNING,
                    _ => output::INFO,
                };
                (level, text.clone())
            }
            TaskEvent::Started { run, name, .. } => {
                (output::INFO, format!("#{} {name} started.", number(run)?.0))
            }
            TaskEvent::Split { name, .. } => (output::INFO, format!("{name} goes on.")),
            TaskEvent::Ended {
                run,
                code,
                error,
                cancelled,
            } => {
                let (key, name) = number(run)?;
                let (level, end) = match (cancelled, error, code) {
                    (true, ..) => (output::INFO, "was cancelled.".to_owned()),
                    (_, Some(error), _) => (output::ERROR, format!("failed. {error}")),
                    (_, _, Some(code)) if *code != 0 => {
                        (output::ERROR, format!("ended with exit code {code}."))
                    }
                    _ => (output::INFO, "ended.".to_owned()),
                };
                (level, format!("#{key} {name} {end}"))
            }
            _ => return None,
        })
    }
}

impl Workbench {
    pub(in crate::workbench) fn task_file_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            USER => self.open_preference_file("tasks", w, cx),
            WORKSPACE => self.open_workspace_tasks(w, cx),
            LOG => {
                self.channels.begin(CHANNEL);
                self.choose_output(Some(CHANNEL.0.to_owned()), false, w, cx);
            }
            RERUN => self.rerun_task(self.task_terminal(), cx),
            _ => {}
        }
    }

    /// Run the task of a terminal again.
    pub(in crate::workbench) fn rerun_task(
        &mut self,
        terminal: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let Some(terminal) = terminal else {
            return self.message("info", "The active terminal has no task.", cx);
        };
        if self.require_trust_in_folder(cx) {
            self.send(json!({"type":"task","op":"rerunTerminal","terminal":terminal}));
        }
    }

    pub(super) fn log_task(&mut self, event: &TaskEvent) {
        if let Some((level, text)) = self.tasks.note(event) {
            self.channels.say_in(CHANNEL, level, &text);
        }
    }

    /// Whether the palette lists a command now.
    pub(in crate::workbench) fn task_command_listed(&self, id: &str) -> bool {
        match id {
            WORKSPACE => self.workspace.project.file.is_some(),
            RERUN => self.task_terminal().is_some(),
            _ => true,
        }
    }

    /// Names of the state of the tasks for the conditions of shortcuts.
    pub(in crate::workbench) fn task_context(&self) -> [(&'static str, bool); 2] {
        [
            ("taskRunning", self.tasks.busy()),
            ("taskTerminalActive", self.task_terminal().is_some()),
        ]
    }

    pub(in crate::workbench) fn task_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = gpui::Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        };
        if key.key != "r"
            || key.modifiers != modifiers
            || self.picker.is_some()
            || self.focused_terminal(w, cx).is_none()
            || self.task_terminal().is_none()
        {
            return false;
        }
        self.task_file_command(RERUN, w, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_says_how_runs_begin_and_end() {
        let mut tasks = Tasks::default();
        let event = |value: Value| serde_json::from_value::<TaskEvent>(value).unwrap();
        let started = event(json!({"op":"started","run":"a","name":"Build"}));
        assert!(tasks.note(&started).is_none());
        tasks.items.push(Run {
            id: "a".into(),
            key: 3,
            name: "Build".into(),
            source: String::new(),
            phase: Phase::Running,
            repeatable: true,
            lines: Default::default(),
            bytes: 0,
            scroll: Default::default(),
        });
        let note = |value: Value| tasks.note(&event(value)).unwrap();
        assert_eq!(tasks.note(&started).unwrap().1, "#3 Build started.");
        let end = |code: Value, error: Value, cancelled: bool| {
            note(json!({"op":"ended","run":"a","code":code,"error":error,"cancelled":cancelled}))
        };
        let (none, info, error) = (Value::Null, output::INFO, output::ERROR);
        let text = |text: &str| format!("#3 Build {text}");
        assert_eq!(end(json!(0), none.clone(), false), (info, text("ended.")));
        assert_eq!(
            end(json!(2), none.clone(), false),
            (error, text("ended with exit code 2."))
        );
        assert_eq!(
            end(none.clone(), json!("No such file"), false),
            (error, text("failed. No such file"))
        );
        assert_eq!(end(json!(1), none, true), (info, text("was cancelled.")));
        let broken = note(json!({"op":"log","level":"warning","text":"Invalid JSONC"}));
        assert_eq!(broken, (output::WARNING, "Invalid JSONC".to_owned()));
    }

    #[test]
    fn an_empty_file_of_the_user_can_be_read() {
        let data = crate::jsonc::jsonc(EMPTY).unwrap();
        assert_eq!(data, json!({"version":"2.0.0","tasks":[]}));
    }
}
