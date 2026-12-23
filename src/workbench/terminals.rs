//! Private shells survive a host restart. Extension and debug terminals
//! stop with the host. Only extension-owned terminals expose data or input.
use super::*;
use crate::{
    host::terminals::{Action, TerminalEvent},
    terminal::{Options, TerminalEvent as FromTerminal},
};
use base64::prelude::*;
use gpui::{Div, MouseButton, MouseDownEvent, div, px, relative, rgb};
pub(super) mod commands;
mod debug;
pub(super) mod editor;
mod history;
pub(super) mod keys;
mod layout;
mod menu;
pub(super) mod profiles;
pub(super) mod skip;
mod variables;
pub(super) use layout::Id;

pub(super) const ZOOM_IN: &str = "workbench.action.terminal.fontZoomIn";
pub(super) const ZOOM_OUT: &str = "workbench.action.terminal.fontZoomOut";
pub(super) const ZOOM_RESET: &str = "workbench.action.terminal.fontZoomReset";
use layout::Layout;

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Panel(Option<Id>),
    Editor(Option<i32>),
}

struct Pane {
    _focus: gpui::Subscription,
    panel_only: bool,
    name: String,
    terminal: Entity<Terminal>,
    folder: PathBuf,
    fixes: Option<u64>,
    /// Shown as long as this runs.
    bell: Option<gpui::Task<()>>,
}

#[derive(Default)]
pub(super) struct Terminals {
    panes: BTreeMap<Id, Pane>,
    reviews: BTreeMap<u64, debug::Reservation>,
    layout: Layout,
    pub(super) panel_focused: bool,
    serial: u64,
    moving_to_panel: bool,
    width: f32,
}

impl Terminals {
    pub(super) fn resize(&mut self, left: Id, right: Id, start: f32, delta: f32) {
        let width = self.width.max(1.);
        self.layout
            .resize(left, right, start + delta / width, 100. / width);
    }

    #[cfg(feature = "smoke")]
    pub(super) fn rings(&self) -> bool {
        self.panes.values().any(|pane| pane.bell.is_some())
    }

    #[cfg(feature = "smoke")]
    pub(super) fn visible(&self) -> Vec<Entity<Terminal>> {
        self.layout
            .visible()
            .iter()
            .map(|slot| self.panes[&slot.id].terminal.clone())
            .collect()
    }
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
            self.pick(Picker::TerminalFolder(Destination::Panel(None)), window, cx);
        } else {
            self.open_shell(0, window, cx);
        }
    }

    pub(super) fn open_shell(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.create_shell(index, Destination::Panel(None), window, cx);
    }

    pub(super) fn panel_has_fixes(&self) -> bool {
        self.selected_terminal_id() == self.terminals.layout.selected
            && self.terminal_fixes().is_some()
    }

    pub(super) fn terminal_fixes(&self) -> Option<(u64, u64)> {
        let id = self.selected_terminal_id()?;
        Some((id.host()?, self.terminals.panes.get(&id)?.fixes?))
    }

    fn show_terminal_fixes(&self) {
        if let Some((id, session)) = self.terminal_fixes() {
            self.send(json!({"type":"terminal","op":"showQuickFixes","id":id,"session":session}));
        }
    }

    pub(super) fn terminal_key(
        &self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        let Some(term) = self.focused_terminal(window, cx) else {
            return false;
        };
        if term.focus_handle(cx).is_focused(window)
            && matches!(
                key.key.as_str(),
                "space" | "tab" | "enter" | "up" | "down" | "pageup" | "pagedown" | "escape"
            )
            && term.update(cx, |term, cx| term.suggestion_key(key, window, cx))
        {
            return true;
        }
        if self.terminal_tab(key, window, cx) {
            return true;
        }
        if key.key == "."
            && key.modifiers == gpui::Modifiers::secondary_key(cx)
            && term.focus_handle(cx).is_focused(window)
        {
            self.show_terminal_fixes();
            return true;
        }
        let Some(action) = term.read(cx).find_key(key, window, cx) else {
            return false;
        };
        term.update(cx, |term, cx| term.find_command(action, window, cx));
        true
    }

    pub(super) fn split_panel_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.terminals.layout.selected else {
            return self.new_shell(window, cx);
        };
        if self.workspace.project.is_empty() {
            return self.create_shell(0, Destination::Panel(Some(id)), window, cx);
        }
        let path = &self.terminals.panes[&id].folder;
        if let Some(index) = self
            .workspace
            .project
            .folders
            .iter()
            .position(|f| &f.path == path)
        {
            return self.create_shell(index, Destination::Panel(Some(id)), window, cx);
        }
        self.pick(
            Picker::TerminalFolder(Destination::Panel(Some(id))),
            window,
            cx,
        );
    }

    pub(super) fn terminal_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.run_terminal_command(command, &Value::Null, window, cx)
            || self.editor_terminal_command(command, window, cx)
        {
            return;
        }
        if command == "workbench.action.terminal.split" {
            return self.split_panel_terminal(window, cx);
        }
        if self.terminals.layout.selected.is_none() {
            return;
        }
        match command {
            "workbench.action.terminal.unsplit" => self.terminals.layout.unsplit(),
            "workbench.action.terminal.focusNextPane" => self.terminals.layout.focus(false),
            "workbench.action.terminal.focusPreviousPane" => self.terminals.layout.focus(true),
            "workbench.action.terminal.kill" => return self.close_terminal(window, cx),
            "workbench.action.terminal.triggerSuggest" => {
                self.show_bottom(Bottom::Terminal, window, cx);
                if let Some(term) = self.active_terminal() {
                    term.update(cx, |term, cx| term.trigger_suggest(window, cx));
                }
                return;
            }
            "workbench.action.terminal.showQuickFixes" => {
                if self.terminal_fixes().is_some() {
                    self.show_bottom(Bottom::Terminal, window, cx);
                    self.show_terminal_fixes();
                } else {
                    self.message("info", "No terminal quick fixes available.", cx);
                }
                return;
            }
            _ => return self.terminal_find_command(command, window, cx),
        }
        self.show_bottom(Bottom::Terminal, window, cx);
    }

    fn terminal_find_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = command.strip_prefix("workbench.action.terminal.") else {
            return;
        };
        if !matches!(
            action,
            "focusFind"
                | "findNext"
                | "findPrevious"
                | "hideFind"
                | "toggleFindCaseSensitive"
                | "toggleFindWholeWord"
                | "toggleFindRegex"
        ) {
            return;
        }
        if let Some(id) = self.selected_terminal_id()
            && self.editor_index_for_terminal(id).is_some()
        {
            self.terminals.panes[&id]
                .terminal
                .update(cx, |term, cx| term.find_command(action, window, cx));
            return;
        }
        if !self.bottom_visible || self.bottom != Bottom::Terminal {
            if action == "hideFind" {
                return;
            }
            self.show_bottom(Bottom::Terminal, window, cx);
        }
        if let Some(term) = self.active_terminal() {
            term.update(cx, |term, cx| term.find_command(action, window, cx));
        }
    }

    pub(super) fn configure_terminal(&self, term: &Entity<Terminal>, cx: &mut Context<Self>) {
        let enabled = self
            .settings
            .get("terminal.integrated.drawBoldTextInBrightColors", "")
            != false;
        let look = self.settings.terminal_look(cx);
        let alt = self.settings.get("editor.multiCursorModifier", "") != "ctrlCmd";
        let options = Options::read(
            |key| {
                let key = format!("terminal.integrated.{key}");
                self.settings.get(&key, "").clone()
            },
            alt,
        );
        term.update(cx, |term, cx| {
            term.set_options(options);
            term.set_bright_bold(enabled, cx);
            term.set_look(look, cx);
        });
    }

    pub(super) fn configure_terminals(&self, cx: &mut Context<Self>) {
        for pane in self.terminals.panes.values() {
            self.configure_terminal(&pane.terminal, cx);
        }
    }

    pub(super) fn create_shell(
        &mut self,
        index: usize,
        destination: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = self.launch_shell(index, destination, None, None, window, cx) {
            self.message("error", format!("Could not start terminal. {e}"), cx);
        }
    }

    /// A shell that starts in any folder. Its workspace folder has the say
    /// about the profile and the environment.
    pub(super) fn shell_at(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let root = project.folder(folder).map(|root| root.path.clone());
        let index = root
            .and_then(|root| project.folders.iter().position(|f| f.path == root))
            .unwrap_or(0);
        let target = Destination::Panel(None);
        if let Err(e) = self.launch_shell(index, target, None, Some(folder), window, cx) {
            self.message("error", format!("Could not start terminal. {e}"), cx);
        }
    }

    /// All terminals in the order of the panel, then those in editors.
    pub(super) fn terminal_names(&self) -> Vec<(Id, String)> {
        let mut names = vec![];
        for (group, slots) in self.terminals.layout.groups.iter().enumerate() {
            for (ix, slot) in slots.iter().enumerate() {
                let place = match slots.len() {
                    1 => format!("{}", group + 1),
                    _ => format!("{}.{}", group + 1, ix + 1),
                };
                names.push((
                    slot.id,
                    format!("{place}: {}", self.terminals.panes[&slot.id].name),
                ));
            }
        }
        let editors = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Terminal(page) => Some((page.terminal_id(), tab.title().to_owned())),
            _ => None,
        });
        names.extend(editors);
        names
    }

    pub(super) fn go_to_terminal(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.layout.contains(id) {
            self.terminals.layout.selected = Some(id);
            self.show_bottom(Bottom::Terminal, w, cx);
        } else {
            self.reveal_terminal_editor(id, false, w, cx);
        }
    }

    pub(super) fn active_terminal(&self) -> Option<&Entity<Terminal>> {
        let id = self.terminals.layout.selected?;
        Some(&self.terminals.panes.get(&id)?.terminal)
    }

    /// What the wheel does over a terminal.
    pub(super) fn terminal_wheel(&self, cx: &Context<Self>) -> [Option<gpui::AnyElement>; 2] {
        let area = self.motion.area(self.settings.terminal_wheel());
        let zooms = self.settings.get("terminal.integrated.mouseWheelZoom", "") == true;
        let zoom = zooms.then(|| {
            let owner = cx.weak_entity();
            typography::wheel_zoom(self.wheel_rest.clone(), move |steps, cx| {
                let _ = owner.update(cx, |app, cx| app.zoom_terminals(Some(steps), cx));
            })
            .into_any_element()
        });
        [Some(area.into_any_element()), zoom]
    }

    pub(super) fn terminal_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let visible = self.terminals.layout.visible();
        let mut body = div()
            .flex()
            .relative()
            .size_full()
            .overflow_hidden()
            .when(visible.len() > 1, |el| el.key_context("SplitTerminal"));
        for slot in visible {
            let id = slot.id;
            body = body.child(
                div()
                    .id((
                        "terminal-pane",
                        self.terminals.panes[&id].terminal.entity_id().as_u64(),
                    ))
                    .h_full()
                    .w(relative(slot.width))
                    .min_w_0()
                    .overflow_hidden()
                    .capture_any_mouse_down(cx.listener(move |this, _, w, cx| {
                        if this.terminals.layout.contains(id)
                            && this.terminals.layout.selected != Some(id)
                        {
                            this.terminals.layout.selected = Some(id);
                            this.show_bottom(Bottom::Terminal, w, cx);
                        }
                    }))
                    .child(self.terminals.panes[&id].terminal.clone())
                    .children(self.terminal_wheel(cx).into_iter().flatten()),
            );
        }
        let mut offset = 0.;
        for (i, pair) in visible.windows(2).enumerate() {
            let left = pair[0].id;
            let right = pair[1].id;
            let start = pair[0].width;
            let half = (start + pair[1].width) / 2.;
            offset += start;
            body = body.child(
                div()
                    .id(("terminal-split", i))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(offset))
                    .ml(px(-2.))
                    .w(px(5.))
                    .occlude()
                    .cursor_col_resize()
                    .flex()
                    .justify_center()
                    .child(div().w(px(1.)).h_full().bg(rgb(colors.border)))
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.terminals.layout.resize(left, right, half, 0.);
                                this.resizing = None;
                            } else {
                                this.resizing = Some(Resize::Terminal {
                                    left,
                                    right,
                                    start,
                                    origin: f32::from(event.position.x),
                                });
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        div()
            .size_full()
            .px(px(14.))
            .pb(px(4.))
            .child(body)
            .on_children_prepainted(cx.processor(
                |this, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    this.terminals.width = f32::from(bounds[0].size.width);
                },
            ))
    }

    pub(super) fn terminal_tabs(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let mut tabs = div()
            .id("terminal-tabs")
            .flex()
            .gap(px(3.))
            .overflow_x_scroll();
        if self.workspace.project.multi()
            || self
                .terminals
                .panes
                .keys()
                .any(|id| !matches!(id, Id::Shell(_)))
            || self.terminals.panes.len() > 1
            || self
                .terminals
                .panes
                .values()
                .any(|pane| pane.bell.is_some())
        {
            for group in &self.terminals.layout.groups {
                for (n, slot) in group.iter().enumerate() {
                    let id = slot.id;
                    let pane = &self.terminals.panes[&id];
                    let selected = self.terminals.layout.selected == Some(id);
                    let name = if n == 0 {
                        pane.name.clone()
                    } else {
                        format!("└ {}", pane.name)
                    };
                    tabs = tabs.child(
                        div()
                            .id(("terminal-tab", pane.terminal.entity_id().as_u64()))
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
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .when(pane.bell.is_some(), |el| {
                                el.child(super::view::icon(icons::BELL, 14., colors.text))
                            })
                            .child(div().truncate().child(name))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if this.terminals.layout.contains(id) {
                                    this.terminals.layout.selected = Some(id);
                                    this.show_bottom(Bottom::Terminal, w, cx);
                                }
                            })),
                    );
                }
            }
        }
        div().flex().min_w_0().child(tabs)
    }

    pub(super) fn sync_terminal_selection(&self) {
        if self.terminals.moving_to_panel
            || !self.terminals.panes.keys().any(|id| id.host().is_some())
        {
            return;
        }
        let id = self.selected_terminal_id().and_then(Id::host);
        self.send(json!({"type":"terminal","op":"select","id":id}));
    }

    pub(super) fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.terminals.layout.selected {
            self.kill_terminal(id, window, cx);
        }
    }

    fn kill_terminal(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = id.host() {
            self.send(json!({"type":"terminal","id":host,"op":"close"}));
            // Keep the task subscription alive through the native exit event.
            // The host will close the pane after acknowledging termination.
            if self.terminals.panes[&id].terminal.read(cx).process_task() {
                return;
            }
        }
        self.remove_terminal(id, true, window, cx);
    }

    fn remove_terminal(
        &mut self,
        id: Id,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.terminals.panes.remove(&id) else {
            return;
        };
        if matches!(id, Id::Debug(_)) {
            // A focused editor or an outstanding draw may retain the Entity.
            // Stop the process now rather than waiting for the final reference.
            pane.terminal.update(cx, |term, cx| term.stop_task(cx));
        }
        if let Some(ix) = self.editor_index_for_terminal(id) {
            // The host already disposed this instance. Removing the editor
            // must not send a second close or focus an unrelated editor.
            let keep = window
                .focused(cx)
                .filter(|_| !pane.terminal.read(cx).owns_focus(window, cx));
            self.remove(ix, window, cx);
            if let Some(handle) = keep {
                window.focus(&handle, cx);
            }
            return;
        }
        let selected = self.terminals.layout.selected == Some(id);
        self.terminals.layout.remove(id);
        if selected && self.bottom_visible && self.bottom == Bottom::Terminal {
            let transfer = focus || pane.terminal.read(cx).owns_focus(window, cx);
            if let Some(term) = self.active_terminal() {
                if transfer {
                    window.focus(&term.focus_handle(cx), cx);
                }
            } else {
                self.bottom_visible = false;
                if transfer {
                    self.focus_editor(window, cx);
                }
            }
            self.sync_terminal_selection();
        }
        cx.notify();
    }

    pub(super) fn drop_extension_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminals.reviews.clear();
        let ids: Vec<_> = self
            .terminals
            .panes
            .keys()
            .filter(|id| !matches!(id, Id::Shell(_)))
            .copied()
            .collect();
        for id in ids {
            self.remove_terminal(id, false, window, cx);
        }
    }

    pub(super) fn terminal_event(
        &mut self,
        event: TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let TerminalEvent { id, action } = event;
        let key = Id::Extension(id);
        let pane = self.terminals.panes.get(&key);
        match action {
            Action::Open { config } => {
                let terminal = match Terminal::open_extension(
                    &self.workspace.root,
                    &config,
                    window,
                    cx,
                ) {
                    Ok(terminal) => terminal,
                    Err(error) => {
                        self.send(json!({"type":"terminal","op":"exit","id":id,"code":1, "error":error.to_string()}));
                        return Err(error);
                    }
                };
                self.configure_terminal(&terminal, cx);
                if config.link_provider {
                    terminal.update(cx, |term, cx| term.enable_links(true, cx));
                }
                if let Some(options) = config.completions {
                    terminal.update(cx, |term, cx| {
                        term.set_completion_providers(Some(options), cx)
                    });
                }
                let track_input = config.quick_fixes;
                cx.subscribe(&terminal, move |this, terminal, event, cx| {
                    if this.terminals.panes.get(&key).is_none_or(|p| p.terminal != terminal) { return; }
                    let message = match event {
                        FromTerminal::Complete { session, command_line, cursor_index, trigger } => json!({"type":"terminal","op":"complete","id":id,"session":session,"commandLine":command_line,"cursorIndex":cursor_index,"trigger":trigger}),
                        FromTerminal::CancelCompletion { session } => json!({"type":"terminal","op":"cancelCompletion","id":id,"session":session}),
                        FromTerminal::Links { session, line } => json!({"type":"terminal","op":"links","id":id,"session":session,"line":line}),
                        FromTerminal::ActivateLink { session, link } => json!({"type":"terminal","op":"activateLink","id":id,"session":session,"link":link}),
                        FromTerminal::ShellInput if track_input => {
                            if let Some(pane) = this.terminals.panes.get_mut(&key) && pane.fixes.take().is_some() {
                                cx.notify();
                            }
                            json!({"type":"terminal","op":"shellInput","id":id})
                        }
                        FromTerminal::ShellInput => return,
                        FromTerminal::ShellOutput(data) => json!({"type":"terminal","op":"shellOutput","id":id,"data":BASE64_STANDARD.encode(data)}),
                        FromTerminal::Input(text) => json!({"type":"terminal","op":"input","id":id,"text":text}),
                        FromTerminal::Resize { rows, columns } => json!({"type":"terminal","op":"resize","id":id,"rows":rows,"columns":columns}),
                        FromTerminal::Exit(code) => json!({"type":"terminal","op":"exit","id":id,"code":code}),
                    };
                    this.send(message);
                }).detach();
                if let Some(pid) = terminal.read(cx).pid() {
                    self.send(json!({"type":"terminal","op":"pid","id":id,"pid":pid}));
                }
                let folder = shell_folders(&self.workspace.project, Some(&config.cwd))
                    .first()
                    .copied()
                    .unwrap_or(0);
                let _focus = self.track_terminal_focus(key, &terminal, window, cx);
                self.terminals.panes.insert(
                    key,
                    Pane {
                        _focus,
                        panel_only: config.task,
                        name: config.name,
                        terminal,
                        folder: self
                            .workspace
                            .project
                            .shell_folder(folder)
                            .map_or(config.cwd, |folder| folder.path),
                        fixes: None,
                        bell: None,
                    },
                );
                let parent = config.parent_id.map(Id::Extension);
                let parent_editor = parent.and_then(|id| self.editor_index_for_terminal(id));
                if !config.task && (config.editor.is_some() || parent_editor.is_some()) {
                    let mut placement = config.editor.unwrap_or_else(|| host::Placement {
                        column: Some(-2),
                        ..Default::default()
                    });
                    placement.preview = Some(false);
                    self.open_terminal_editor(key, placement, window, cx);
                } else {
                    self.terminals.layout.open(key, parent);
                }
            }
            Action::Find { command } => {
                if self.selected_terminal_id() == Some(key) {
                    self.terminal_find_command(&command, window, cx);
                }
            }
            Action::CompletionProviders { options } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.set_completion_providers(options, cx));
                }
            }
            Action::TriggerSuggest => {
                if self.selected_terminal_id() == Some(key)
                    && let Some(Pane { terminal, .. }) = pane
                {
                    terminal.update(cx, |term, cx| term.trigger_suggest(window, cx));
                }
            }
            Action::Completions { session, items } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| {
                        term.receive_completions(session, items, window, cx)
                    });
                }
            }
            Action::QuickFixes { session } => {
                if let Some(pane) = self.terminals.panes.get_mut(&key) {
                    pane.fixes = session;
                }
            }
            Action::QuickFixInput { session, text, run } => {
                // A newer prompt, terminal input or pane switch can race a
                // picker reply on the host pipe. Never retarget the action.
                if self.terminal_fixes() == Some((id, session))
                    && let Some(input) = quick_fix_input(text, run)
                    && let Some(pane) = self.terminals.panes.get_mut(&key)
                {
                    pane.fixes = None;
                    pane.terminal
                        .update(cx, |term, cx| term.send_text(input, cx));
                    if self.editor_index_for_terminal(key).is_some() {
                        self.focus_editor(window, cx);
                    } else {
                        self.show_bottom(Bottom::Terminal, window, cx);
                    }
                }
            }
            Action::LinkProvider { enabled } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.enable_links(enabled, cx));
                }
            }
            Action::DataEvents { enabled } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.read(cx).enable_data_events(enabled);
                }
            }
            Action::Links { session, links } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.accept_links(session, links, cx));
                }
            }
            Action::Data { text } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.write_data(&text, cx));
                }
            }
            Action::Input { text } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.send_text(text, cx));
                }
            }
            Action::Show { preserve_focus } if self.editor_index_for_terminal(key).is_some() => {
                self.reveal_terminal_editor(key, preserve_focus, window, cx);
            }
            Action::Show { preserve_focus } | Action::ShowTasks { preserve_focus } => {
                let had_focus = self
                    .active_terminal()
                    .is_some_and(|term| term.read(cx).owns_focus(window, cx));
                let tab = if matches!(action, Action::ShowTasks { .. }) {
                    Bottom::Tasks
                } else if pane.is_some() {
                    self.terminals.layout.selected = Some(key);
                    self.terminals.panel_focused = true;
                    Bottom::Terminal
                } else {
                    return Ok(());
                };
                // Another approved task can start while a second plan is
                // awaiting review. Never let its terminal obscure that plan.
                if self.bottom_visible
                    && self.bottom == Bottom::Tasks
                    && self.tasks.reviewing().is_some()
                {
                    self.sync_terminal_selection();
                } else if preserve_focus && !had_focus {
                    self.bottom_visible = true;
                    self.bottom = tab;
                    self.sync_terminal_selection();
                } else {
                    self.show_bottom(tab, window, cx);
                }
            }
            Action::Hide | Action::HideTasks => {
                if (matches!(action, Action::HideTasks) && self.bottom == Bottom::Tasks)
                    || (self.bottom == Bottom::Terminal
                        && self.terminals.layout.selected == Some(key))
                {
                    self.bottom_visible = false;
                    self.focus_editor(window, cx);
                    self.sync_terminal_selection();
                }
            }
            Action::Title { name } => {
                if let Some(pane) = self.terminals.panes.get_mut(&key) {
                    pane.name = name.clone();
                }
                if let Some(ix) = self.editor_index_for_terminal(key)
                    && let Tab::Terminal(page) = &mut self.tabs[ix]
                {
                    page.title = name;
                    self.title(window);
                    cx.notify();
                }
            }
            Action::StopTask => {
                if let Some(pane) = pane {
                    pane.terminal.update(cx, |term, cx| term.stop_task(cx));
                }
            }
            Action::Close => self.remove_terminal(key, false, window, cx),
        }
        Ok(())
    }
}

fn quick_fix_input(mut text: String, run: bool) -> Option<String> {
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    if run {
        text.push('\r');
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_quick_fix_input_only_submits_an_explicit_run() {
        assert_eq!(
            quick_fix_input("echo ok".into(), false).as_deref(),
            Some("echo ok")
        );
        assert_eq!(
            quick_fix_input("echo ok".into(), true).as_deref(),
            Some("echo ok\r")
        );
        for text in ["", " ", "echo ok\nother", "echo ok\r", "a\x1b[B", "a\0"] {
            assert_eq!(quick_fix_input(text.into(), false), None);
            assert_eq!(quick_fix_input(text.into(), true), None);
        }
    }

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
