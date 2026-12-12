//! Only extension sessions have IDs visible to the host. Private shells stay
//! alive when the host restarts or a workspace switches to Restricted Mode.
use super::*;
use crate::{
    host::terminals::{Action, TerminalEvent},
    terminal::TerminalEvent as FromTerminal,
};
use base64::prelude::*;
use gpui::{Div, div, px, rgb};

#[derive(Default)]
pub(super) struct Terminals {
    shells: Vec<(String, Entity<Terminal>)>,
    shell: usize,
    selected: Option<u64>,
    sessions: BTreeMap<u64, (String, Entity<Terminal>)>,
}

// The picker's filtered results must still refer to the original project
// indices. Prefer the active editor's most specific enclosing root.
pub(super) fn shell_folders(project: &workspace::Project, file: Option<&Path>) -> Vec<usize> {
    let mut indices: Vec<_> = (0..project.folders.len()).collect();
    if let Some(active) = file.and_then(|p| project.folder(p)) {
        indices.sort_by_key(|i| project.folders[*i].path != active.path);
    }
    indices
}

impl Workbench {
    pub(super) fn new_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.project.folders.len() > 1 {
            self.pick(Picker::TerminalFolder, window, cx);
        } else {
            self.open_shell(0, window, cx);
        }
    }

    pub(super) fn open_shell(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.workspace.project.folders.get(index) else {
            return;
        };
        let terminal = match Terminal::open(&folder.path, window, cx) {
            Ok(terminal) => terminal,
            Err(error) => return self.message("error", error.to_string(), cx),
        };
        let label = if self.workspace.project.multi() {
            folder.name.clone()
        } else {
            "Shell".into()
        };
        self.terminals.shell = self.terminals.shells.len();
        self.terminals.shells.push((label, terminal));
        self.terminals.selected = None;
        self.show_bottom(Bottom::Terminal, window, cx);
    }

    pub(super) fn active_terminal(&self) -> Option<&Entity<Terminal>> {
        if let Some(id) = self.terminals.selected {
            return self
                .terminals
                .sessions
                .get(&id)
                .map(|(_, terminal)| terminal);
        }
        self.terminals
            .shells
            .get(self.terminals.shell)
            .map(|(_, terminal)| terminal)
    }

    pub(super) fn terminal_tabs(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let mut tabs = div()
            .id("terminal-tabs")
            .flex()
            .gap(px(3.))
            .overflow_x_scroll();
        if self.workspace.project.multi()
            || !self.terminals.sessions.is_empty()
            || self.terminals.shells.len() > 1
        {
            let shells = self
                .terminals
                .shells
                .iter()
                .enumerate()
                .map(|(index, (name, _))| (None, index, name));
            let extensions = self
                .terminals
                .sessions
                .iter()
                .map(|(id, (name, _))| (Some(*id), 0, name));
            for (id, index, name) in shells.chain(extensions) {
                let selected = self.terminals.selected == id
                    && (id.is_some() || self.terminals.shell == index);
                tabs = tabs.child(
                    div()
                        .id(id.map_or(("shell-tab", index as u64), |id| ("terminal-tab", id)))
                        .rounded(px(3.))
                        .px(px(6.))
                        .py(px(3.))
                        .max_w(px(150.))
                        .truncate()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .when(selected, |s| s.bg(rgb(colors.selected)))
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .child(name.to_owned())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.terminals.selected = id;
                            if id.is_none() {
                                this.terminals.shell = index;
                            }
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
            self.terminals.selected = self.terminals.sessions.keys().next().copied();
        } else if !self.terminals.shells.is_empty() {
            self.terminals.shells.remove(self.terminals.shell);
            self.terminals.shell = self
                .terminals
                .shell
                .min(self.terminals.shells.len().saturating_sub(1));
            if self.terminals.shells.is_empty() {
                self.terminals.selected = self.terminals.sessions.keys().next().copied();
            }
        }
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
            && self.terminals.shells.is_empty()
        {
            self.bottom_visible = false;
        }
        self.terminals.sessions.clear();
        self.terminals.selected = None;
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
                        FromTerminal::ShellOutput(data) => json!({"type":"terminal","op":"shellOutput","id":id,"data":BASE64_STANDARD.encode(data)}),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_picker_prefers_innermost_root_without_changing_original_indices() -> anyhow::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let top = workspace::canonicalize(temp.path())?;
        let child = top.join("child");
        let other = top.join("other");
        std::fs::create_dir(&child)?;
        std::fs::create_dir(&other)?;
        let project = workspace::Project::open(vec![top, other, child.clone()])?;
        assert_eq!(shell_folders(&project, None), [0, 1, 2]);
        let order = shell_folders(&project, Some(&child.join("src/main.rs")));
        assert_eq!(order, [2, 0, 1]);
        assert_eq!(project.folders[order[0]].path, child);
        Ok(())
    }
}
