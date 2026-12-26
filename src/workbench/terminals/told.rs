//! What extensions hear of the terminals of a window. VS Code tells them of
//! all, also of those that someone opened: when one comes and goes, its name
//! and size, what is selected in it, and its commands. The output only goes to
//! the extension host while an extension wants it.
use super::*;
use gpui::{App, Subscription};

/// What the extension host knows of a terminal.
#[derive(Default)]
pub(super) struct Told {
    /// Someone typed something.
    used: bool,
    /// The host wants to hear of every input, not only of the first.
    inputs: bool,
    selection: Option<crate::terminal::Selected>,
}

impl Id {
    /// The number of a terminal, and whether it is a shell of the window and
    /// not a terminal of an extension. The debugger keeps its own to itself.
    pub(super) fn address(self) -> Option<(u64, bool)> {
        match self {
            Self::Extension(id) => Some((id, false)),
            Self::Shell(id) => Some((id, true)),
            Self::Debug(_) => None,
        }
    }
}

impl Workbench {
    pub(super) fn tell_terminal(&self, id: Id, op: &str, mut data: Value) {
        if self.is_local_shell(id) {
            return;
        }
        if let Some((number, own)) = id.address() {
            data["type"] = json!("terminal");
            data["op"] = json!(op);
            data["id"] = json!(number);
            if own {
                data["own"] = json!(true);
            }
            self.send(data);
        }
    }

    /// The variables that a shell gets stay here. Some let Git ask for passwords.
    /// What it reports itself is for all.
    pub(super) fn introduce_shell(&self, id: Id, cx: &App) {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.read(cx);
        let (rows, columns) = term.grid();
        let path = Some(term.path()).filter(|path| !path.as_os_str().is_empty());
        let start = term.first_folder().filter(|start| *start != pane.folder);
        let data = json!({
            "name": pane.face.label.title, "path": path, "args": term.args(), "cwd": start,
            "shell": term.shell().name(), "pid": term.number(), "secret": term.secret(),
            "env": term.variables(), "rows": rows, "columns": columns,
        });
        self.tell_terminal(id, "shellOpened", data);
    }

    /// A new host doesn't know the shells that were there before it.
    pub(in crate::workbench) fn greet_shells(&mut self, cx: &App) {
        let ids: Vec<Id> = self.shells().map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(pane) = self.terminals.panes.get_mut(&id) {
                pane.told = Default::default();
            }
            let term = self.terminals.panes[&id].terminal.read(cx);
            term.enable_data_events(false);
            self.introduce_shell(id, cx);
            if term.has_prompts() && !term.is_far() && !self.is_local_shell(id) {
                let shell = term.shell().name();
                self.send(json!({"type": "terminal", "op": "shellReady", "shell": shell}));
            }
        }
        self.terminals.front.set(None);
        self.sync_terminal_selection();
    }

    /// The terminal that is in front, or was the last time one was.
    pub(in crate::workbench) fn sync_terminal_selection(&self) {
        if self.terminals.moving_to_panel {
            return;
        }
        // It stays active while the panel is hidden or a file is in front.
        let last = self.terminals.front.get();
        let last = last.filter(|id| self.terminals.panes.contains_key(id));
        let front = self.selected_terminal_id().or(last);
        let front = front.or_else(|| self.current_terminal_id());
        let front = front.filter(|id| id.address().is_some() && !self.is_local_shell(*id));
        if self.terminals.front.replace(front) == front {
            return;
        }
        match front {
            Some(id) => self.tell_terminal(id, "select", json!({})),
            None => self.send(json!({"type": "terminal", "op": "select", "id": null})),
        }
    }

    /// Pass on what happens in a terminal.
    pub(super) fn tell_events(
        &self,
        id: Id,
        term: &Entity<Terminal>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let events = cx.subscribe(term, move |app, term, event, cx| {
            let known = app.terminals.panes.get(&id);
            if known.is_some_and(|pane| pane.terminal == term) {
                app.tell_event(id, event, cx);
            }
        });
        let changes = cx.observe(term, move |app, term, cx| {
            app.tell_selected(id, &term, cx);
        });
        Subscription::join(events, changes)
    }

    fn tell_event(&mut self, id: Id, event: &FromTerminal, cx: &mut Context<Self>) {
        let (op, data) = match event {
            FromTerminal::Links { session, line } => {
                ("links", json!({"session": session, "line": line}))
            }
            FromTerminal::ActivateLink { session, link } => {
                ("activateLink", json!({"session": session, "link": link}))
            }
            FromTerminal::ShellInput => return self.tell_input(id, cx),
            FromTerminal::ShellOutput(data) => {
                ("shellOutput", json!({"data": BASE64_STANDARD.encode(data)}))
            }
            FromTerminal::Input(text) => ("input", json!({"text": text})),
            FromTerminal::Complete {
                session,
                command_line,
                cursor_index,
                explicit,
            } if id.host().is_some() => (
                "complete",
                json!({
                    "session": session, "commandLine": command_line,
                    "cursorIndex": cursor_index, "explicit": explicit,
                }),
            ),
            FromTerminal::CancelCompletion { session } if id.host().is_some() => {
                ("cancelCompletion", json!({"session": session}))
            }
            FromTerminal::Resize {
                rows,
                columns,
                room,
            } => (
                "resize",
                json!({"rows": rows, "columns": columns, "room": {"rows": room.0, "columns": room.1}}),
            ),
            FromTerminal::Exit(code) => ("exit", json!({"code": code})),
            FromTerminal::Ready
            | FromTerminal::Complete { .. }
            | FromTerminal::CancelCompletion { .. } => return,
        };
        self.tell_terminal(id, op, data);
    }

    /// Never what was typed.
    fn tell_input(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(pane) = self.terminals.panes.get_mut(&id) else {
            return;
        };
        if pane.told.inputs && pane.fixes.take().is_some() {
            cx.notify();
        }
        let first = !std::mem::replace(&mut pane.told.used, true);
        if first || pane.told.inputs {
            self.tell_terminal(id, "shellInput", json!({}));
        }
    }

    fn tell_selected(&mut self, id: Id, term: &Entity<Terminal>, cx: &App) {
        let term = term.read(cx);
        let Some(pane) = self.terminals.panes.get_mut(&id) else {
            return;
        };
        // It is complete when the mouse button is up.
        if let Some(now) = term.settled_selection()
            && pane.told.selection != now
        {
            // Empty rows are a selection, too.
            let text = now
                .is_some()
                .then(|| term.selected_text().unwrap_or_default());
            pane.told.selection = now;
            self.tell_terminal(id, "selection", json!({"text": text}));
        }
    }

    pub(super) fn follow_inputs(&mut self, id: Id, all: bool) {
        if let Some(pane) = self.terminals.panes.get_mut(&id) {
            pane.told.inputs = all;
        }
    }

    /// A terminal of an extension that names no shell has the usual profile. All
    /// of them, and those of tasks, have the variables of the user.
    pub(super) fn usual_shell(
        &mut self,
        config: &mut host::terminals::Launch,
        cx: &mut Context<Self>,
    ) {
        if config.custom {
            return;
        }
        let project = &self.workspace.project;
        let folder = shell_folders(project, Some(&config.cwd)).first().copied();
        let Some(root) = project.shell_folder(folder.unwrap_or(0)) else {
            return;
        };
        if config.shell.is_some() || config.task {
            if !config.strict
                && let Err(error) = self.usual_variables(&root.path, &mut config.env, cx)
            {
                self.log(format!("Could not use the terminal environment. {error}"));
            }
            return;
        }
        let (face, command) = match self.shell_for_extension(&root.path, &mut config.env, cx) {
            Ok(found) => found,
            Err(error) => return self.log(format!("Could not use the terminal profile. {error}")),
        };
        config.icon = config.icon.take().or(face.icon);
        config.color = config.color.take().or(face.color);
        if command.is_default_prog() {
            return;
        }
        let mut words = command.get_argv().iter().map(PathBuf::from);
        config.shell = words.next();
        let words = words.map(|word| word.to_string_lossy().into_owned());
        config.args = words.collect();
    }
}
