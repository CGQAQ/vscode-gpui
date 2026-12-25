//! Questions before a program in a terminal is stopped, and what happens
//! when a shell ends by itself.
use super::*;
use crate::{
    terminal::End,
    workbench::{
        locale::phrase,
        notices::{
            model::{Act, Button, Level, Notice},
            text::Text,
        },
        windows::Next,
    },
};
use gpui::{App, PromptLevel};

/// About shells that do not start.
const HELP: &str = "https://aka.ms/vscode-troubleshoot-terminal-launch";

impl Workbench {
    /// Whether a shell runs a program now.
    fn is_busy(&self, id: Id, cx: &App) -> bool {
        let ignored: Vec<String> = match self.terminal_setting("ignoreProcessNames").as_array() {
            Some(names) => {
                let names = names.iter().filter_map(Value::as_str);
                names.map(str::to_owned).collect()
            }
            None => IGNORED.map(str::to_owned).into(),
        };
        let pane = self.terminals.panes.get(&id);
        pane.is_some_and(|pane| pane.terminal.read(cx).is_busy(&ignored))
    }

    /// Whether the panel goes away with its last terminal.
    pub(super) fn hides_empty_panel(&self) -> bool {
        self.terminal_setting("hideOnLastClosed") != false
    }

    fn confirms_kill(&self, place: &str) -> bool {
        let setting = self.terminal_setting("confirmOnKill");
        setting == "always" || setting.as_str().unwrap_or("editor") == place
    }

    /// Whether closing this editor would stop a program.
    pub(in crate::workbench) fn editor_is_busy(&self, page: &editor::Page, cx: &App) -> bool {
        self.confirms_kill("editor") && self.is_busy(page.terminal_id(), cx)
    }

    /// Close terminals, and ask first about those in the panel that run a
    /// program if the settings want it.
    pub(super) fn kill_terminals(&mut self, ids: Vec<Id>, w: &mut Window, cx: &mut Context<Self>) {
        let asks = self.confirms_kill("panel");
        let (busy, idle): (Vec<_>, Vec<_>) = ids
            .into_iter()
            .partition(|id| asks && self.terminals.layout.contains(*id) && self.is_busy(*id, cx));
        for id in idle {
            self.end_terminal(id, w, cx);
        }
        if busy.is_empty() {
            return;
        }
        let answer = ask(busy.len(), w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if answer.await {
                let _ = this.update_here(cx, |app, w, cx| {
                    for id in busy {
                        app.end_terminal(id, w, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// A program ended by itself. The extension host closes its own terminals.
    pub(super) fn terminal_ended(
        &mut self,
        id: Id,
        end: &End,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Id::Debug(id) = id {
            return self.debugged_ended(id, end, cx);
        }
        if let Some(problem) = &end.problem {
            if end.failed || self.terminal_setting("showExitAlert") != false {
                let help = Button {
                    label: phrase("Open Help").into_owned(),
                    act: Act::Page(HELP),
                };
                let text = Text::plain(phrase(problem).into_owned());
                self.post(Notice::new(Level::Error, text).with_buttons(vec![help]), cx);
            } else {
                self.log(problem.clone());
            }
        }
        if matches!(id, Id::Shell(_)) {
            self.remove_terminal(id, false, w, cx);
        }
    }

    /// Ask before the terminals end together with the window. If this is true,
    /// the answer decides whether the window goes.
    pub(in crate::workbench) fn asks_about_terminals(
        &mut self,
        next: &Next,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if std::mem::take(&mut self.terminals.may_end) {
            return false;
        }
        let stay = self.shells_go_on(next);
        let ids = self.terminals.panes.keys().copied();
        let ids: Vec<_> = ids
            .filter(|id| !stay || !matches!(id, Id::Shell(_)))
            .collect();
        let asks = match self.terminal_setting("confirmOnExit").as_str() {
            Some("always") => !ids.is_empty(),
            Some("hasChildProcesses") => ids.iter().any(|id| self.is_busy(*id, cx)),
            _ => false,
        };
        if !asks {
            return false;
        }
        crate::workbench::front::bring(w, cx);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        {
            self.routes.closing = true;
        }
        let answer = ask(ids.len(), w, cx);
        let next = next.clone();
        cx.spawn_in(w, async move |this, cx| {
            let leave = answer.await;
            let _ = this.update_here(cx, |app, w, cx| {
                #[cfg(any(target_os = "macos", target_os = "linux", windows))]
                {
                    app.routes.closing = false;
                }
                if !leave {
                    return windows::stay(cx);
                }
                app.terminals.may_end = true;
                let ready = app.ready_to_leave(&next, w, cx);
                app.terminals.may_end = false;
                if ready {
                    app.go(next, w, cx);
                }
            });
        })
        .detach();
        true
    }
}

/// Prompts run these, and Git Bash runs itself.
pub(super) const IGNORED: [&str; 4] = ["starship", "oh-my-posh", "bash", "zsh"];

fn ask(
    count: usize,
    w: &mut Window,
    cx: &mut Context<Workbench>,
) -> impl Future<Output = bool> + use<> {
    let question = match count {
        1 => "Do you want to terminate the active terminal session?".to_owned(),
        _ => format!("Do you want to terminate the {count} active terminal sessions?"),
    };
    let buttons = ["Terminate", "Cancel"];
    let answer = w.ask(PromptLevel::Warning, &question, None, &buttons, cx);
    async move { answer.await == Ok(0) }
}
