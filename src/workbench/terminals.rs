//! Private shells survive a host restart. Extension and debug terminals
//! stop with the host. What extensions hear of all of them is in `told`.
use super::*;
use crate::{
    host::terminals::{Action, TerminalEvent},
    terminal::{Options, TerminalEvent as FromTerminal},
};
use base64::prelude::*;
use gpui::{Div, MouseButton, MouseDownEvent, div, px, relative, rgb};
mod chosen;
mod closing;
pub(super) mod commands;
mod debug;
mod debug_there;
pub(super) mod editor;
mod environment;
pub(in crate::workbench) mod history;
pub(super) mod keys;
mod label;
mod layout;
pub(super) mod links;
pub(super) mod list;
mod menu;
pub(super) mod moves;
mod naming;
pub(super) mod notes;
pub(super) mod offers;
pub(super) mod preferences;
pub(super) mod profiles;
pub(super) mod sessions;
pub(super) mod signs;
pub(super) mod skip;
mod start;
pub(super) mod state;
pub(super) mod suggest;
mod switch;
mod symbols;
mod there;
mod told;
mod tools;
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
    /// A new window, which shows nothing but the terminal.
    Window,
}

struct Pane {
    _focus: gpui::Subscription,
    panel_only: bool,
    face: label::Face,
    terminal: Entity<Terminal>,
    folder: PathBuf,
    /// The profile of a private shell.
    choice: Option<profiles::Selection>,
    fixes: Option<u64>,
    /// Shown as long as this runs.
    bell: Option<gpui::Task<()>>,
    /// How a task is doing, and whether it waits for the next change.
    task: Option<(host::terminals::TaskState, bool)>,
    added: environment::Added,
    told: told::Told,
    /// The extension did not show it yet.
    hidden: Option<Place>,
}

/// Where a terminal of an extension opens.
struct Place {
    editor: Option<host::Placement>,
    parent: Option<Id>,
}

pub(super) struct Terminals {
    panes: BTreeMap<Id, Pane>,
    /// Shells of this computer in a window with a folder elsewhere.
    local: std::collections::BTreeSet<Id>,
    /// What extensions add to the shells of each folder.
    environment: Vec<host::terminals::Contribution>,
    reviews: BTreeMap<u64, debug::Reservation>,
    debugged: debug_there::Debugged,
    layout: Layout,
    list: list::List,
    naming: Option<naming::Naming>,
    rest: moves::Rest,
    /// Those of the list that are dragged and have left the window.
    pub outside: Vec<Id>,
    /// The terminal whose text a key brought up.
    pub(super) hover: Option<Id>,
    pub(super) panel_focused: bool,
    serial: u64,
    moving_to_panel: bool,
    width: f32,
    /// The answer to a question was that the window can go.
    pub may_end: bool,
    /// Records a terminal now.
    tape: Option<tools::Tape>,
    /// Messages of programs that did not go away yet.
    notes: Vec<notes::Told>,
    sessions: sessions::Sessions,
    /// The active terminal as extensions know it.
    front: std::cell::Cell<Option<Id>>,
    /// The settings for new terminals that extensions know.
    usual: Value,
    telling_usual: Option<Task<()>>,
    later: there::Later,
}

impl Terminals {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            panes: Default::default(),
            local: Default::default(),
            environment: vec![],
            reviews: Default::default(),
            debugged: Default::default(),
            layout: Default::default(),
            list: list::List::new(cx),
            naming: None,
            rest: Default::default(),
            outside: vec![],
            hover: None,
            panel_focused: false,
            serial: 0,
            moving_to_panel: false,
            width: 0.,
            may_end: false,
            tape: None,
            notes: vec![],
            sessions: Default::default(),
            front: Default::default(),
            usual: json!({}),
            telling_usual: None,
            later: Default::default(),
        }
    }

    /// The processes that terminals started, with the names of the terminals.
    pub(super) fn processes(&self, cx: &gpui::App) -> BTreeMap<u32, String> {
        let panes = self.panes.values();
        panes
            .filter_map(|pane| Some((pane.terminal.read(cx).pid()?, pane.face.label.title.clone())))
            .collect()
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Entity<Terminal>> {
        self.panes.values().map(|pane| &pane.terminal)
    }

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
    let mut indices: Vec<_> = project.on_disks().map(|(index, _)| index).collect();
    if indices.is_empty() {
        indices = (0..project.folders.len()).collect();
    }
    if let Some(active) = file.and_then(|p| project.folder(p)) {
        indices.sort_by_key(|i| project.folders[*i].path != active.path);
    }
    indices
}

impl Workbench {
    pub(super) fn panel_has_fixes(&self) -> bool {
        self.selected_terminal_id() == self.terminals.layout.selected
            && self.terminal_fixes().is_some()
    }

    pub(super) fn terminal_fixes(&self) -> Option<(Id, u64)> {
        let id = self.selected_terminal_id()?;
        Some((id, self.terminals.panes.get(&id)?.fixes?))
    }

    fn show_terminal_fixes(&self) {
        if let Some((id, session)) = self.terminal_fixes() {
            self.tell_terminal(id, "showQuickFixes", json!({ "session": session }));
        }
    }

    /// The terminal in front, when it belongs to a task.
    pub(super) fn task_terminal(&self) -> Option<u64> {
        self.task_of(self.selected_terminal_id()?)
    }

    /// The number of a terminal for the host, when it belongs to a task.
    fn task_of(&self, id: Id) -> Option<u64> {
        let pane = self.terminals.panes.get(&id)?;
        id.host().filter(|_| pane.panel_only)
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
        if term.focus_handle(cx).is_focused(window) {
            if term.update(cx, |term, cx| term.details_key(key, cx)) {
                return true;
            }
            // The list comes before the search field and leaving with Tab.
            if let Some(name) = self.suggestion_key(key, window, cx) {
                term.update(cx, |term, cx| term.suggest_command(name, window, cx));
                return true;
            }
        }
        if self.terminal_tab(key, window, cx) {
            return true;
        }
        if key.key == "."
            && key.modifiers == gpui::Modifiers::secondary_key(cx)
            && term.focus_handle(cx).is_focused(window)
        {
            match self.current_terminal_id() {
                Some(id) if self.show_shell_fixes(id, window, cx) => {}
                _ => self.show_terminal_fixes(),
            }
            return true;
        }
        let Some(action) = term.read(cx).find_key(key, window, cx) else {
            return false;
        };
        term.update(cx, |term, cx| term.find_command(action, window, cx));
        true
    }

    pub(super) fn terminal_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The list has a terminal of its own while it has the keyboard.
        let list = &self.terminals.list;
        let row = list.at.filter(|_| list.focus.is_focused(window));
        let name = match command {
            "workbench.action.terminal.split" => Some("split"),
            "workbench.action.terminal.rename" => Some("rename"),
            _ => None,
        };
        if let (Some(id), Some(name)) = (row, name) {
            return self.terminal_tab_action(&list::ListAction(id, name), window, cx);
        }
        if let Some(name) = commands::name(command)
            && self.suggest_command_here(name, window, cx)
        {
            return;
        }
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
        if !self.tab_open(Bottom::Terminal) {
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
                self.settings.whole(None, &key, "")
            },
            alt,
        );
        let folders = self.workspace.project.folders.iter();
        let folders = folders.map(|folder| folder.path.clone()).collect();
        term.update(cx, |term, cx| {
            term.set_options(options, cx);
            term.set_folders(folders);
            term.set_bright_bold(enabled, cx);
            term.set_look(look, cx);
        });
        self.configure_suggestions(term, cx);
    }

    pub(super) fn configure_terminals(&mut self, cx: &mut Context<Self>) {
        for pane in self.terminals.panes.values() {
            self.configure_terminal(&pane.terminal, cx);
        }
        self.name_terminals(cx);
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
                    format!(
                        "{place}: {}",
                        self.terminals.panes[&slot.id].face.label.title
                    ),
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

    fn terminal_panes(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let visible = self.terminals.layout.visible();
        let stacked = self.stacks_terminals();
        let mut body = div()
            .flex()
            .when(stacked, |s| s.flex_col())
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
                    .role(gpui::Role::Group)
                    .aria_label(self.terminal_words(id, ""))
                    .map(|s| match stacked {
                        true => s.w_full().h(relative(slot.width)).min_h_0(),
                        false => s.h_full().w(relative(slot.width)).min_w_0(),
                    })
                    .relative()
                    .overflow_hidden()
                    .capture_any_mouse_down(cx.listener(move |this, _, w, cx| {
                        if this.terminals.layout.contains(id)
                            && this.terminals.layout.selected != Some(id)
                        {
                            this.terminals.layout.selected = Some(id);
                            this.show_bottom(Bottom::Terminal, w, cx);
                        }
                    }))
                    .when_some(
                        self.terminal_opacity(self.terminals.panes[&id].terminal.entity_id()),
                        |s, left| s.opacity(left),
                    )
                    .child(self.terminals.panes[&id].terminal.clone())
                    .children(self.terminal_wheel(cx).into_iter().flatten())
                    .children(self.terminal_pane_target(id, cx)),
            );
        }
        let mut offset = 0.;
        for (i, pair) in visible.windows(2).enumerate() {
            let left = pair[0].id;
            let right = pair[1].id;
            let start = pair[0].width;
            offset += start;
            body = body.child(
                self.sash(("terminal-split", i), !stacked, cx)
                    .absolute()
                    .occlude()
                    .flex()
                    .justify_center()
                    .map(|s| {
                        let back = px(-self.sash_size() / 2.);
                        let line = div().bg(rgb(colors.border));
                        match stacked {
                            true => (s.left_0().right_0().top(relative(offset)).mt(back))
                                .flex_col()
                                .child(line.h(px(1.)).w_full()),
                            false => (s.top_0().bottom_0().left(relative(offset)).ml(back))
                                .child(line.w(px(1.)).h_full()),
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.terminals.layout.even(left);
                                this.resizing = None;
                            } else {
                                this.resizing = Some(Resize::Terminal {
                                    left,
                                    right,
                                    start,
                                    origin: this.along_terminals(event.position),
                                });
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        div()
            .size_full()
            .pl(px(14.))
            .pb(px(4.))
            .child(body)
            .on_children_prepainted(cx.processor(
                move |this, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    let size = bounds[0].size;
                    this.terminals.width = if stacked { size.height } else { size.width }.into();
                },
            ))
    }

    /// Panes stand below each other in a panel at the side.
    pub(super) fn stacks_terminals(&self) -> bool {
        self.panel_position().vertical()
    }

    /// Where the pointer is in the direction in which the panes follow each
    /// other.
    pub(super) fn along_terminals(&self, at: gpui::Point<gpui::Pixels>) -> f32 {
        f32::from(if self.stacks_terminals() { at.y } else { at.x })
    }

    pub(super) fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.terminals.layout.selected {
            self.kill_terminals(vec![id], window, cx);
        }
    }

    fn end_terminal(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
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
    ) -> Option<Pane> {
        let pane = self.terminals.panes.remove(&id)?;
        if matches!(id, Id::Shell(_)) {
            self.tell_terminal(id, "close", json!({}));
        }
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
            self.sync_terminal_selection();
            return Some(pane);
        }
        let selected = self.terminals.layout.selected == Some(id);
        let listed = self.terminals.list.focus.is_focused(window);
        let ids: Vec<Id> = self.terminals.layout.ids().collect();
        list::leave(&mut self.terminals.list.at, id, &ids);
        self.terminals.layout.remove(id);
        // The list keeps the keyboard as long as there is one.
        let keep = listed && self.lists_terminals();
        if (selected || listed) && self.tab_open(Bottom::Terminal) {
            let transfer =
                !keep && (focus || listed || pane.terminal.read(cx).owns_focus(window, cx));
            if let Some(term) = self.active_terminal() {
                if transfer {
                    window.focus(&term.focus_handle(cx), cx);
                }
            } else {
                if self.hides_empty_panel() {
                    self.lower_tab(Bottom::Terminal);
                }
                if transfer {
                    self.focus_editor(window, cx);
                }
            }
        }
        self.sync_terminal_selection();
        cx.notify();
        Some(pane)
    }

    /// Whether a terminal ends together with the extensions.
    pub(super) fn has_extension_terminals(&self) -> bool {
        let mut ids = self.terminals.panes.keys();
        ids.any(|id| !matches!(id, Id::Shell(_)))
    }

    /// A task runs again in the place of the terminal of an earlier one.
    fn replace_terminal(
        &mut self,
        old: Id,
        new: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.terminals.layout.replace(old, new) {
            return false;
        }
        if self.terminals.list.at == Some(old) {
            self.terminals.list.at = Some(new);
        }
        let pane = self.terminals.panes.remove(&old);
        if pane.is_some_and(|pane| pane.terminal.read(cx).owns_focus(window, cx)) {
            let handle = self.terminals.panes[&new].terminal.focus_handle(cx);
            window.focus(&handle, cx);
        }
        self.sync_terminal_selection();
        cx.notify();
        true
    }

    pub(super) fn drop_extension_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminals.reviews.clear();
        self.terminals.debugged = Default::default();
        self.terminals.later = Default::default();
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
        self.forget_suggestions(cx);
    }

    pub(super) fn terminal_event(
        &mut self,
        event: TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let TerminalEvent { id, own, action } = event;
        let key = match own {
            true => Id::Shell(id),
            false => Id::Extension(id),
        };
        let pane = self.terminals.panes.get(&key);
        match action {
            Action::Open { mut config } => {
                let far = self.authority().is_some() && !config.custom;
                if !far {
                    self.usual_shell(&mut config, cx);
                    if !config.strict && !config.custom {
                        for (name, value) in self.git_env_of_terminal(window, cx) {
                            config.env.insert(name.to_owned(), Some(value));
                        }
                    }
                    self.localize(&mut config);
                }
                let replaced = config.replaces.map(Id::Extension);
                let old = replaced.and_then(|id| self.terminals.panes.get(&id));
                let old = old.map(|pane| pane.terminal.read(cx).past(usize::MAX));
                config.bare = !config.task && self.terminal_setting("inheritEnv") == false;
                let scripts = self.shell_scripts();
                let terminal = match far {
                    true => self.launch_there(&mut config, old, window, cx),
                    false => Terminal::open_extension(
                        &self.workspace.root,
                        &config,
                        scripts.as_ref(),
                        old,
                        window,
                        cx,
                    ),
                };
                let terminal = match terminal {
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
                let told = self.tell_events(key, &terminal, cx);
                let term = terminal.read(cx);
                if let Some(pid) = term.pid() {
                    self.send(json!({
                        "type": "terminal", "op": "pid", "id": id, "pid": pid,
                        "shell": term.shell().name(), "integrated": term.secret().is_some(),
                    }));
                }
                let folder = shell_folders(&self.workspace.project, Some(&config.cwd))
                    .first()
                    .copied()
                    .unwrap_or(0);
                let focus = self.track_terminal_focus(key, &terminal, window, cx);
                let place = Place {
                    editor: config.editor,
                    parent: config.parent_id.map(|id| match config.parent_own {
                        true => Id::Shell(id),
                        false => Id::Extension(id),
                    }),
                };
                let (now, later) = match config.hidden {
                    true => (None, Some(place)),
                    false => (Some(place), None),
                };
                let icon = config.icon.as_deref();
                let face = label::Face {
                    color: config.color,
                    picture: (config.picture).map(|both| host::TreeIcon::Picture(both).into()),
                    ..label::Face::new(
                        (!config.unnamed).then_some(config.name),
                        icon.or(config.task.then_some("tools")),
                    )
                };
                self.keep_terminal(
                    key,
                    Pane {
                        _focus: gpui::Subscription::join(focus, told),
                        panel_only: config.task,
                        face,
                        terminal,
                        folder: self
                            .workspace
                            .project
                            .shell_folder(folder)
                            .map_or(config.cwd, |folder| folder.path),
                        choice: None,
                        fixes: None,
                        bell: None,
                        task: None,
                        added: Default::default(),
                        told: Default::default(),
                        hidden: later,
                    },
                    cx,
                );
                let replaces = now.is_some()
                    && replaced.is_some_and(|old| self.replace_terminal(old, key, window, cx));
                if let Some(place) = now.filter(|_| !replaces) {
                    self.place_terminal(key, place, window, cx);
                }
                self.sync_terminal_selection();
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
            Action::Triggers { characters } => self.share_triggers(characters, cx),
            Action::Completions { session, items } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| {
                        term.receive_completions(session, items, window, cx)
                    });
                }
            }
            Action::QuickFixes { session } => {
                if let Some(pane) = self.terminals.panes.get_mut(&key) {
                    let new = session.is_some() && pane.fixes != session;
                    pane.fixes = session;
                    if new {
                        self.signal(signals::Signal::TerminalQuickFix, cx);
                    }
                }
            }
            Action::QuickFixInput { session, text, run } => {
                // A newer prompt, terminal input or pane switch can race a
                // picker reply on the host pipe. Never retarget the action.
                if self.terminal_fixes() == Some((key, session))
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
            Action::DataEvents { enabled, inputs } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.read(cx).enable_data_events(enabled);
                }
                self.follow_inputs(key, inputs);
            }
            Action::Size { rows, columns } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| term.limit_size(rows.zip(columns), cx));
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
            Action::Input { text, run } => {
                if let Some(Pane { terminal, .. }) = pane {
                    terminal.update(cx, |term, cx| match run {
                        true => term.run_soon(text, cx),
                        false => term.send_text(text, cx),
                    });
                }
            }
            Action::Show { .. } if pane.is_some_and(|pane| pane.hidden.is_some()) => {
                let pane = self.terminals.panes.get_mut(&key);
                if let Some(place) = pane.and_then(|pane| pane.hidden.take()) {
                    self.place_terminal(key, place, window, cx);
                }
                let event = TerminalEvent { id, own, action };
                return self.terminal_event(event, window, cx);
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
                let planning = self.tab_open(Bottom::Tasks) && self.tasks.reviewing().is_some();
                if !planning {
                    if preserve_focus && !had_focus {
                        self.raise_tab(tab);
                    } else {
                        self.show_bottom(tab, window, cx);
                    }
                }
                self.sync_terminal_selection();
            }
            Action::Hide | Action::HideTasks => {
                let tasks = matches!(action, Action::HideTasks);
                let tab = if tasks && self.tab_open(Bottom::Tasks) {
                    Bottom::Tasks
                } else {
                    Bottom::Terminal
                };
                if self.tab_open(tab)
                    && (tab == Bottom::Tasks || self.terminals.layout.selected == Some(key))
                {
                    self.lower_tab(tab);
                    self.focus_editor(window, cx);
                }
            }
            Action::Title { name } => {
                if let Some(pane) = self.terminals.panes.get_mut(&key) {
                    pane.face.name = Some(name);
                }
                self.name_terminals(cx);
                self.title(window);
            }
            Action::Status { state, waits } => {
                if let Some(pane) = self.terminals.panes.get_mut(&key) {
                    pane.task = state.map(|state| (state, waits));
                }
            }
            Action::StopTask => {
                if let Some(pane) = pane {
                    pane.terminal.update(cx, |term, cx| term.stop_task(cx));
                }
            }
            Action::Close => {
                self.remove_terminal(key, false, window, cx);
            }
        }
        Ok(())
    }
}

impl Workbench {
    fn place_terminal(
        &mut self,
        id: Id,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Place { editor, parent } = place;
        let task = self.terminals.panes[&id].panel_only;
        let beside = parent.and_then(|id| self.editor_index_for_terminal(id));
        if task || editor.is_none() && beside.is_none() {
            self.terminals.layout.open(id, parent);
            return;
        }
        let mut placement = editor.unwrap_or_else(|| host::Placement {
            column: Some(-2),
            ..Default::default()
        });
        placement.preview = Some(false);
        self.open_terminal_editor(id, placement, window, cx);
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
