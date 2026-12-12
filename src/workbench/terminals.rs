//! Keep the user's local terminal alive while switching to extension sessions.
use super::*;
use crate::{
    host::terminals::{Action, TerminalEvent},
    terminal::TerminalEvent as FromTerminal,
};
use gpui::{Div, div, px, rgb};

#[derive(Default)]
pub(super) struct Terminals {
    selected: Option<u64>,
    sessions: BTreeMap<u64, (String, Entity<Terminal>)>,
}

impl Workbench {
    pub(super) fn active_terminal(&self) -> Option<&Entity<Terminal>> {
        if let Some(id) = self.terminals.selected {
            return self
                .terminals
                .sessions
                .get(&id)
                .map(|(_, terminal)| terminal);
        }
        self.terminal.as_ref()
    }

    pub(super) fn terminal_tabs(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let mut tabs = div()
            .id("terminal-tabs")
            .flex()
            .gap(px(3.))
            .overflow_x_scroll();
        if !self.terminals.sessions.is_empty() {
            let items = std::iter::once((None, "Shell")).chain(
                self.terminals
                    .sessions
                    .iter()
                    .map(|(id, (name, _))| (Some(*id), name.as_str())),
            );
            for (id, name) in items {
                tabs = tabs.child(
                    div()
                        .id(("terminal-tab", id.unwrap_or_default()))
                        .rounded(px(3.))
                        .px(px(6.))
                        .py(px(3.))
                        .max_w(px(150.))
                        .truncate()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .when(self.terminals.selected == id, |s| {
                            s.bg(rgb(colors.selected))
                        })
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .child(name.to_owned())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.terminals.selected = id;
                            this.show_bottom(Bottom::Terminal, w, cx);
                        })),
                );
            }
        }
        div().flex().min_w_0().child(tabs)
    }

    pub(super) fn sync_terminal_selection(&self) {
        if self.terminals.sessions.is_empty() {
            return;
        }
        let visible = self.bottom_visible && self.bottom == Bottom::Terminal;
        let id = if visible {
            self.terminals.selected
        } else {
            None
        };
        self.send(json!({"type":"terminal","op":"select","id":id}));
    }

    pub(super) fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.terminals.selected {
            self.send(json!({"type":"terminal","id":id,"op":"close"}));
            self.terminals.sessions.remove(&id);
        } else {
            self.terminal = None;
        }
        self.terminals.selected = self.terminals.sessions.keys().next().copied();
        if let Some(term) = self.active_terminal() {
            window.focus(&term.focus_handle(cx), cx);
        } else {
            self.bottom_visible = false;
            self.focus_editor(window, cx);
        }
        self.sync_terminal_selection();
        cx.notify();
    }

    pub(super) fn drop_extension_terminals(&mut self) {
        if self.terminals.selected.is_some()
            && self.bottom == Bottom::Terminal
            && self.terminal.is_none()
        {
            self.bottom_visible = false;
        }
        self.terminals = Terminals::default();
    }

    pub(super) fn terminal_event(
        &mut self,
        event: TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let TerminalEvent { id, action } = event;
        let pane = self.terminals.sessions.get(&id);
        match action {
            Action::Open { config } => {
                let terminal =
                    match Terminal::open_extension(&self.workspace.root, &config, window, cx) {
                        Ok(terminal) => terminal,
                        Err(error) => {
                            self.send(json!({"type":"terminal","op":"exit","id":id,"code":1}));
                            return Err(error);
                        }
                    };
                if config.link_provider {
                    terminal.update(cx, |term, cx| term.enable_links(true, cx));
                }
                cx.subscribe(&terminal, move |this, terminal, event, _| {
                    if this.terminals.sessions.get(&id).is_none_or(|(_, term)| *term != terminal) { return; }
                    this.send(match event {
                        FromTerminal::Links { session, line } => json!({"type":"terminal","op":"links","id":id,"session":session,"line":line}),
                        FromTerminal::ActivateLink { session, link } => json!({"type":"terminal","op":"activateLink","id":id,"session":session,"link":link}),
                        FromTerminal::Input(text) => json!({"type":"terminal","op":"input","id":id,"text":text}),
                        FromTerminal::Resize { rows, columns } => json!({"type":"terminal","op":"resize","id":id,"rows":rows,"columns":columns}),
                        FromTerminal::Exit(code) => json!({"type":"terminal","op":"exit","id":id,"code":code}),
                    });
                }).detach();
                if let Some(pid) = terminal.read(cx).pid() {
                    self.send(json!({"type":"terminal","op":"pid","id":id,"pid":pid}));
                }
                self.terminals.sessions.insert(id, (config.name, terminal));
            }
            Action::LinkProvider { enabled } => {
                if let Some((_, terminal)) = pane {
                    terminal.update(cx, |term, cx| term.enable_links(enabled, cx));
                }
            }
            Action::Links { session, links } => {
                if let Some((_, terminal)) = pane {
                    terminal.update(cx, |term, cx| term.accept_links(session, links, cx));
                }
            }
            Action::Data { text } => {
                if let Some((_, terminal)) = pane {
                    terminal.update(cx, |term, cx| term.write_data(&text, cx));
                }
            }
            Action::Input { text } => {
                if let Some((_, terminal)) = pane {
                    terminal.update(cx, |term, cx| term.send_text(text, cx));
                }
            }
            Action::Show { preserve_focus } | Action::ShowTasks { preserve_focus } => {
                let tab = if matches!(action, Action::ShowTasks { .. }) {
                    Bottom::Tasks
                } else if pane.is_some() {
                    self.terminals.selected = Some(id);
                    Bottom::Terminal
                } else {
                    return Ok(());
                };
                if preserve_focus {
                    self.bottom_visible = true;
                    self.bottom = tab;
                    self.sync_terminal_selection();
                } else {
                    self.show_bottom(tab, window, cx);
                }
            }
            Action::Hide | Action::HideTasks => {
                if (matches!(action, Action::HideTasks) && self.bottom == Bottom::Tasks)
                    || (self.bottom == Bottom::Terminal && self.terminals.selected == Some(id))
                {
                    self.bottom_visible = false;
                    self.focus_editor(window, cx);
                    self.sync_terminal_selection();
                }
            }
            Action::Title { name } => {
                if let Some((label, _)) = self.terminals.sessions.get_mut(&id) {
                    *label = name;
                }
            }
            Action::Close => {
                self.terminals.sessions.remove(&id);
                if self.terminals.selected == Some(id) {
                    self.terminals.selected = self.terminals.sessions.keys().next().copied();
                    if self.bottom_visible && self.bottom == Bottom::Terminal {
                        if self.active_terminal().is_none() {
                            self.bottom_visible = false;
                            self.focus_editor(window, cx);
                        }
                        self.sync_terminal_selection();
                    }
                }
            }
        }
        Ok(())
    }
}
