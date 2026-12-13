//! An editor and the panel are mutually exclusive presentations of a pane.
//! The Terminals map keeps the entity, its input subscriptions and PTY alive
//! across moves. Only the last presentation leaving the workbench disposes it.
use super::*;
use gpui::App;

#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;

pub(in crate::workbench) const NEW: &str = "workbench.action.createTerminalEditor";
pub(in crate::workbench) const SIDE: &str = "workbench.action.createTerminalEditorSide";
pub(in crate::workbench) const TO_EDITOR: &str = "workbench.action.terminal.moveToEditor";
pub(in crate::workbench) const TO_PANEL: &str = "workbench.action.terminal.moveToTerminalPanel";
pub(in crate::workbench) const KILL: &str = "workbench.action.terminal.killEditor";

pub(in crate::workbench) struct Page {
    id: Id,
    serial: u64,
    pub title: String,
}

impl Page {
    pub fn private(&self) -> bool {
        self.id.host().is_none()
    }

    pub fn tab_id(&self) -> String {
        // Separate tab lifetimes even if the same terminal returns to the
        // editor after a menu, prompt or host close request was issued.
        format!("terminal:{}", self.serial)
    }
}

impl Workbench {
    pub(in crate::workbench) fn editor_terminal(&self, page: &Page) -> Option<&Entity<Terminal>> {
        Some(&self.terminals.panes.get(&page.id)?.terminal)
    }

    pub(super) fn editor_index_for_terminal(&self, id: Id) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Terminal(page) if page.id == id))
    }

    fn active_terminal_editor(&self) -> Option<Id> {
        let Tab::Terminal(page) = self.tabs.get(self.active)? else {
            return None;
        };
        Some(page.id)
    }

    pub(super) fn track_terminal_focus(
        &self,
        id: Id,
        term: &Entity<Terminal>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        let focus = term.focus_handle(cx);
        cx.on_focus(&focus.clone(), w, move |app, w, cx| {
            // A command may select a different view before this callback runs.
            if !focus.is_focused(w) {
                return;
            }
            if let Some(ix) = app.editor_index_for_terminal(id) {
                if !app.groups.visible(ix) {
                    return;
                }
                if app.active != ix {
                    app.activate(ix, false, w, cx);
                }
                app.terminals.panel_focused = false;
            } else if app.bottom_visible
                && app.bottom == Bottom::Terminal
                && app
                    .terminals
                    .layout
                    .visible()
                    .iter()
                    .any(|slot| slot.id == id)
            {
                app.terminals.layout.selected = Some(id);
                app.terminals.panel_focused = true;
            } else {
                return;
            }
            app.sync_terminal_selection();
            cx.notify();
        })
    }

    // Both presentations may be visible while the picker temporarily owns
    // the keyboard. Route commands back to the last selected presentation.
    pub(super) fn selected_terminal_id(&self) -> Option<Id> {
        let panel = self
            .terminals
            .layout
            .selected
            .filter(|_| self.bottom_visible && self.bottom == Bottom::Terminal);
        let editor = self.active_terminal_editor();
        if self.terminals.panel_focused {
            panel.or(editor)
        } else {
            editor.or(panel)
        }
    }

    pub(in crate::workbench) fn focused_terminal(
        &self,
        w: &Window,
        cx: &App,
    ) -> Option<&Entity<Terminal>> {
        self.active_terminal_editor()
            .and_then(|id| self.terminals.panes.get(&id))
            .map(|pane| &pane.terminal)
            .into_iter()
            .chain(self.active_terminal())
            .find(|term| term.read(cx).owns_focus(w, cx))
    }

    pub(in crate::workbench) fn new_terminal_editor(
        &mut self,
        column: Option<i32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let destination = Destination::Editor(column);
        if self.workspace.project.folders.len() > 1 {
            self.pick(Picker::TerminalFolder(destination), w, cx);
        } else {
            self.create_shell(0, destination, w, cx);
        }
    }

    pub(super) fn open_terminal_editor(
        &mut self,
        id: Id,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        self.terminals.serial += 1;
        let page = Page {
            id,
            serial: self.terminals.serial,
            title: pane.name.clone(),
        };
        self.tabs.push(Tab::Terminal(page));
        self.place_tab(self.tabs.len() - 1, placement, false, w, cx);
    }

    pub(super) fn reveal_terminal_editor(
        &mut self,
        id: Id,
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.editor_index_for_terminal(id) {
            self.place_tab(
                ix,
                host::Placement {
                    preserve_focus,
                    preview: Some(false),
                    ..Default::default()
                },
                false,
                w,
                cx,
            );
        }
    }

    pub(in crate::workbench) fn may_move_terminal(&self) -> bool {
        self.terminals
            .layout
            .selected
            .and_then(|id| self.terminals.panes.get(&id))
            .is_some_and(|pane| !pane.panel_only)
    }

    pub(super) fn terminal_to_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.terminals.layout.selected else {
            return;
        };
        if !self.may_move_terminal() {
            self.message("info", "Task and debug terminals stay in the panel.", cx);
            return;
        }
        self.terminals.layout.remove(id);
        if self.terminals.layout.selected.is_none() && self.bottom == Bottom::Terminal {
            self.bottom_visible = false;
        }
        self.open_terminal_editor(
            id,
            host::Placement {
                preview: Some(false),
                ..Default::default()
            },
            w,
            cx,
        );
    }

    pub(in crate::workbench) fn terminal_to_panel(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Terminal(page)) = self.tabs.get(ix) else {
            return;
        };
        if self.bottom_visible && self.bottom == Bottom::Tasks && self.tasks.reviewing().is_some() {
            self.message("info", "Finish reviewing the task first.", cx);
            return;
        }
        let id = page.id;
        // Attach before dropping the tab, so discard_terminal_editor can
        // distinguish a move from a close without a second ownership flag.
        self.terminals.layout.open(id, None);
        self.terminals.layout.selected = Some(id);
        // Selecting the underlying document is an intermediate layout step.
        // Avoid a spurious activeTerminal -> undefined transition on the wire.
        self.terminals.moving_to_panel = true;
        let next = self.discard_tab(ix, w, cx);
        self.activate(next, false, w, cx);
        self.terminals.moving_to_panel = false;
        self.show_bottom(Bottom::Terminal, w, cx);
    }

    pub(in crate::workbench) fn discard_terminal_editor(&mut self, page: &Page) {
        if self.terminals.layout.contains(page.id) {
            return;
        }
        if self.terminals.panes.remove(&page.id).is_some()
            && let Some(id) = page.id.host()
        {
            self.send(json!({"type":"terminal","id":id,"op":"close"}));
        }
    }

    pub(in crate::workbench) fn terminal_running(&self, page: &Page, cx: &App) -> bool {
        self.editor_terminal(page)
            .is_some_and(|term| !page.private() || term.read(cx).pid().is_some())
    }

    pub(in crate::workbench) fn confirm_terminal_close(
        &self,
        page: &Page,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.terminal_running(page, cx) {
            return false;
        }
        let serial = page.serial;
        let prompt = w.prompt(
            PromptLevel::Warning,
            "Close this terminal?",
            Some("Closing stops the terminal and discards its output. Move it into the panel to keep it running."),
            &["Cancel", "Kill Terminal"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ =
                    this.update_in(cx, |app, w, cx| {
                        if let Some(ix) = app.tabs.iter().position(
                            |tab| matches!(tab, Tab::Terminal(page) if page.serial == serial),
                        ) {
                            app.remove(ix, w, cx);
                        }
                    });
            }
        })
        .detach();
        true
    }

    pub(super) fn editor_terminal_command(
        &mut self,
        cmd: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match cmd {
            TO_EDITOR => self.terminal_to_editor(w, cx),
            TO_PANEL => self.terminal_to_panel(self.active, w, cx),
            KILL => {
                if self.active_terminal_editor().is_some() {
                    self.remove(self.active, w, cx);
                }
            }
            _ => {
                let Some(id) = self
                    .active_terminal_editor()
                    .filter(|id| self.selected_terminal_id() == Some(*id))
                else {
                    return false;
                };
                match cmd {
                    "workbench.action.terminal.kill" => self.remove(self.active, w, cx),
                    "workbench.action.terminal.split" => {
                        let folder = &self.terminals.panes[&id].folder;
                        if let Some(index) = self
                            .workspace
                            .project
                            .folders
                            .iter()
                            .position(|f| &f.path == folder)
                        {
                            self.create_shell(index, Destination::Editor(Some(-2)), w, cx);
                        } else {
                            self.new_terminal_editor(Some(-2), w, cx);
                        }
                    }
                    "workbench.action.terminal.triggerSuggest" => {
                        self.focus_editor(w, cx);
                        self.terminals.panes[&id]
                            .terminal
                            .update(cx, |term, cx| term.trigger_suggest(w, cx));
                    }
                    "workbench.action.terminal.showQuickFixes" => self.show_terminal_fixes(),
                    _ => self.terminal_find_command(cmd, w, cx),
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tab_identity_is_opaque_and_scoped_to_one_editor_lifetime() {
        let tab = |id, serial| {
            Tab::Terminal(Page {
                id,
                serial,
                title: "Local profile · Directory".into(),
            })
        };
        let private = tab(Id::Shell(777), 1);
        assert_eq!(
            private.tab_snapshot(),
            json!({
                "id":"terminal:1","kind":"terminal","title":"Terminal","dirty":false
            })
        );
        assert_ne!(private.tab_id(), tab(Id::Shell(777), 2).tab_id());
        assert_eq!(
            tab(Id::Extension(777), 3).tab_snapshot()["title"],
            "Local profile · Directory"
        );
    }

    #[test]
    fn move_removes_the_selected_split_and_reattaches_as_a_separate_panel_tab() {
        let mut layout = Layout::default();
        let left = Id::Shell(5);
        let right = Id::Extension(5);
        layout.open(left, None);
        layout.open(right, Some(left));
        layout.selected = Some(right);
        layout.remove(right);
        assert!(!layout.contains(right));
        assert!(layout.contains(left));
        assert_eq!(layout.selected, Some(left));
        assert_eq!(layout.visible()[0].width, 1.);
        layout.open(right, None);
        layout.selected = Some(right);
        assert!(layout.contains(right));
        assert_eq!(layout.groups.len(), 2);
        assert_eq!(layout.visible()[0].id, right);
        layout.remove(right);
        layout.remove(left);
        assert!(layout.selected.is_none());
        assert!(layout.groups.is_empty());
    }
}
