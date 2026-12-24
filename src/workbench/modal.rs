//! A group of editors above the others. Settings, keyboard shortcuts and other
//! pages that someone needs for a moment open there, and Escape closes it.
//! A video can use its place too, while its tab stays where it is.
use super::*;
use gpui::{App, Keystroke, Pixels, WeakFocusHandle};
use menus::pressed::Found;

mod memory;
mod trail;
pub(super) use memory::{Edge, Frame, Hold, Room};

pub(super) const SETTING: &str = "workbench.editor.useModal";
pub(super) const EXTENSIONS: &str = "extensions.allowOpenInModalEditor";

pub(super) const CLOSE: &str = "workbench.action.closeModalEditor";
pub(super) const TO_MAIN: &str = "workbench.action.moveModalEditorToMain";
pub(super) const TO_WINDOW: &str = "workbench.action.moveModalEditorToWindow";
pub(super) const MAXIMIZE: &str = "workbench.action.toggleModalEditorMaximized";
pub(super) const NEXT: &str = "workbench.action.navigateModalEditorNext";
pub(super) const PREVIOUS: &str = "workbench.action.navigateModalEditorPrevious";

/// The column of an editor that asks for the group above.
pub(super) const GROUP: i32 = -4;

/// Closing works like this too, but Escape does other things first.
pub(crate) const KEYS: [(&str, &str); 3] =
    [(CLOSE, "escape"), (PREVIOUS, "alt-up"), (NEXT, "alt-down")];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, CLOSE | TO_MAIN | TO_WINDOW | MAXIMIZE | NEXT | PREVIOUS)
}

/// Which editors open above the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mode {
    Off,
    /// Settings and other pages.
    Some,
    All,
}

impl Mode {
    /// Workflows with these pages need them beside other editors.
    fn read(value: &Value, tested: bool) -> Self {
        match value.as_str() {
            Some("off") => Self::Off,
            Some("all") => Self::All,
            Some("some") => Self::Some,
            _ if tested => Self::Off,
            _ => Self::Some,
        }
    }
}

/// Shortcuts of the window that work above the editors as well. The others
/// would change something that is behind.
const ALLOWED: [&str; 36] = [
    CLOSE,
    TO_MAIN,
    TO_WINDOW,
    MAXIMIZE,
    NEXT,
    PREVIOUS,
    "workbench.action.quit",
    "workbench.action.reloadWindow",
    "workbench.action.toggleFullScreen",
    "workbench.action.gotoSymbol",
    "workbench.action.gotoLine",
    "workbench.action.zoomIn",
    "workbench.action.zoomOut",
    "workbench.action.zoomReset",
    "workbench.action.files.save",
    "workbench.action.files.saveAll",
    "workbench.action.files.revert",
    "workbench.action.closeActiveEditor",
    "workbench.action.closeAllEditors",
    "workbench.action.closeEditorsInGroup",
    "workbench.action.closeUnmodifiedEditors",
    "workbench.action.openSettings",
    "workbench.action.openSettings2",
    "workbench.action.openSettingsJson",
    "workbench.action.openGlobalSettings",
    "workbench.action.openApplicationSettingsJson",
    "workbench.action.openRawDefaultSettings",
    "workbench.action.openWorkspaceSettings",
    "workbench.action.openWorkspaceSettingsFile",
    "workbench.action.openFolderSettings",
    "workbench.action.openFolderSettingsFile",
    "workbench.action.openAccessibilitySettings",
    "workbench.action.configureLanguageBasedSettings",
    "workbench.action.openGlobalKeybindings",
    "workbench.action.openDefaultKeybindingsFile",
    "workbench.action.openGlobalKeybindingsFile",
];

fn blocked(id: &str) -> bool {
    id.starts_with("workbench.") && !ALLOWED.contains(&id)
}

pub(super) struct Modal {
    /// Around everything in the box. Tab stays inside it.
    pub focus: gpui::FocusHandle,
    memory: memory::Memory,
    hold: Option<Hold>,
    /// The list that an extension was opened from.
    trail: Option<trail::Trail>,
    /// The tab of a video that is shown large.
    video: Option<String>,
    open: bool,
    previous: Option<WeakFocusHandle>,
    /// An editor is closing, so the next one was not opened by anyone.
    closing: bool,
}

impl Modal {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            focus: cx.focus_handle(),
            memory: memory::Memory::load(),
            hold: None,
            trail: None,
            video: None,
            open: false,
            previous: None,
            closing: false,
        }
    }
}

impl Workbench {
    pub(super) fn modal_mode(&self) -> Mode {
        let tested = cfg!(feature = "smoke") && services::smoke_test();
        Mode::read(self.settings.get(SETTING, ""), tested)
    }

    /// The editor above the others.
    pub(super) fn modal_tab(&self) -> Option<usize> {
        self.modal_video()
            .or_else(|| self.groups.selected(self.groups.above()?))
    }

    pub(super) fn modal_video(&self) -> Option<usize> {
        let id = self.modal.video.as_ref()?;
        self.tabs.iter().position(|tab| tab.tab_id() == *id)
    }

    pub(super) fn modal_frame(&self, room: Room) -> Frame {
        match self.modal.hold {
            Some(hold) => hold.frame,
            None => self.modal.memory.frame(room),
        }
    }

    pub(super) fn modal_maximized(&self) -> bool {
        self.modal.memory.maximized
    }

    /// Whether a new editor opens above the others.
    fn goes_above(&self, ix: usize, column: Option<i32>) -> bool {
        let mode = self.modal_mode();
        if mode == Mode::Off || self.detached_tab(ix) {
            return false;
        }
        let page = match &self.tabs[ix] {
            Tab::Settings(_) | Tab::Shortcuts(_) | Tab::Profiles(_) | Tab::Carousel(_) => true,
            Tab::Tool(page) => page.kind == developer::tool::Kind::Running,
            Tab::Extension(_) => self.settings.get(EXTENSIONS, "") == true,
            _ => false,
        };
        page || match column {
            Some(GROUP) => true,
            Some(column) if self.groups.above() == usize::try_from(column).ok() => {
                mode == Mode::All
            }
            Some(-2 | 0..) => false,
            _ => mode == Mode::All,
        }
    }

    /// The parts behind the box stay as they are, like a maximized panel.
    pub(super) fn stays_above(&self, ix: usize) -> bool {
        if ix >= self.tabs.len() {
            return false;
        }
        (self.modal.open && self.modal.closing)
            || match self.groups.group_of(ix) {
                Some(group) => self.groups.is_above(group),
                None => self.goes_above(ix, None),
            }
    }

    /// Whether a file opens above, even if another group has it already.
    pub(super) fn asks_for_modal(&self, placement: &host::Placement) -> bool {
        let anywhere = !placement.reveal
            && !matches!(placement.column, Some(-2 | 0..))
            && self.settings.get("workbench.editor.revealIfOpen", "") != true;
        match self.modal_mode() {
            Mode::Off => false,
            Mode::Some => placement.column == Some(GROUP),
            Mode::All => placement.column == Some(GROUP) || anywhere,
        }
    }

    /// Choose between the group above and the grid, before a new editor gets
    /// its place in the focused group.
    pub(super) fn choose_part(
        &mut self,
        ix: usize,
        column: &mut Option<i32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ix >= self.tabs.len() || self.groups.group_of(ix).is_some() {
            return;
        }
        if self.goes_above(ix, *column) {
            self.open_modal(w, cx);
            self.groups.focus_above();
            *column = None;
        } else {
            let above = self.groups.above();
            if above.is_some() && above == column.and_then(|column| usize::try_from(column).ok()) {
                *column = None;
            }
            if above.is_some() {
                self.groups.focus_grid();
            }
        }
    }

    fn open_modal(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.modal.open {
            return;
        }
        self.modal.open = true;
        // The editors get the focus back by themselves.
        self.modal.previous = (self.focused_part(w, cx))
            .filter(|part| *part != parts::Part::Editor)
            .and_then(|_| w.focused(cx))
            .map(|focus| focus.downgrade());
    }

    /// An editor was shown, maybe because the one above has closed.
    pub(super) fn settle_modal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.modal.open {
            return;
        }
        let video = self.modal_video();
        if self.modal.video.is_some() && video != Some(self.active) {
            self.modal.video = None;
            self.tell_video(false, cx);
        }
        let above = self.groups.above();
        if above.is_none() && self.modal.video.is_none() {
            self.modal.open = false;
            self.modal.hold = None;
            self.modal.trail = None;
            self.parts.previous = self.modal.previous.take();
            self.focus_previous(w, cx);
        } else if above.is_some()
            && !self.groups.above_focused()
            && !self.modal.closing
            && self.modal_mode() != Mode::All
        {
            // Someone opened an editor behind it. The caller still knows the
            // tabs by their numbers.
            cx.defer_here(w, |app, w, cx| {
                if !app.groups.above_focused() {
                    app.close_modal(w, cx);
                }
            });
        }
    }

    /// Show the editor that is left after another one has closed.
    pub(super) fn activate_next(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let closing = std::mem::replace(&mut self.modal.closing, true);
        self.activate(ix, w, cx);
        self.modal.closing = closing;
    }

    fn close_modal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.video.take().is_some() {
            self.tell_video(false, cx);
            self.settle_modal(w, cx);
            self.focus_editor(w, cx);
            cx.notify();
        } else if let Some(group) = self.groups.above() {
            let tabs = self.groups.indices(group).to_vec();
            self.close_all(&tabs, &[], w, cx);
        }
    }

    pub(super) fn modal_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.offers_modal(id) {
            return;
        }
        match id {
            CLOSE => self.close_modal(w, cx),
            MAXIMIZE => {
                self.modal.memory.maximized = !self.modal.memory.maximized;
                self.keep_modal(cx);
            }
            TO_MAIN => self.leave_modal(w, cx),
            TO_WINDOW => {
                let Some(group) = self.groups.above() else {
                    return;
                };
                let tabs = self.groups.indices(group).to_vec();
                if tabs.iter().all(|&ix| self.roams(ix)) {
                    self.modal.previous = None;
                    let look = self.look_near(w, false, cx);
                    return self.tabs_to_new_window(tabs, look, w, cx);
                }
                let Some(ix) = self.modal_tab() else { return };
                if !self.detachable_file(ix) {
                    let text = "This editor can't open in another window yet.";
                    return self.message("info", text, cx);
                }
                let id = self.tabs[ix].tab_id();
                self.leave_modal(w, cx);
                if let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) {
                    self.window_editor(detached::MOVE, ix, w, cx);
                }
            }
            NEXT => self.follow_trail(true, w, cx),
            PREVIOUS => self.follow_trail(false, w, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Whether a command of the box above the editors has something to do.
    pub(super) fn offers_modal(&self, id: &str) -> bool {
        match id {
            CLOSE | MAXIMIZE => self.modal_tab().is_some(),
            TO_MAIN | TO_WINDOW => self.groups.above().is_some(),
            NEXT | PREVIOUS => self.modal_trail().is_some(),
            _ => false,
        }
    }

    /// The other way to edit the same settings.
    pub(super) fn modal_switch(&self) -> Option<(&'static str, &'static str)> {
        let tab = &self.tabs[self.modal_tab()?];
        let shows = |key| {
            let file = self.profiles.file(key).ok();
            tab.path().is_some_and(|path| file.as_deref() == Some(path))
        };
        match tab {
            Tab::Settings(_) => Some((settings::keys::JSON, "Open Settings (JSON)")),
            Tab::Shortcuts(_) => Some(("keybindings", "Open Keyboard Shortcuts (JSON)")),
            Tab::Doc(_) if shows(profiles::Part::Keys) => {
                Some((menus::shortcuts::OPEN, "Open Keyboard Shortcuts"))
            }
            Tab::Doc(_)
                if tab
                    .path()
                    .is_some_and(|path| path.ends_with("settings.json")) =>
            {
                Some(("settings", "Open Settings (UI)"))
            }
            _ => None,
        }
    }

    pub(super) fn is_large_video(&self, tab: &Tab) -> bool {
        (self.modal.video.as_ref()).is_some_and(|id| *id == tab.tab_id())
    }

    fn leave_modal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.above() else {
            return;
        };
        self.modal.previous = None;
        let target = self.groups.home();
        self.merge_group(group, target, w, cx);
    }

    /// Commands for groups beside each other mean nothing above them.
    pub(super) fn modal_refuses(&self, id: &str) -> bool {
        self.groups.above_focused()
            && (group_sizing::handles(id)
                || group_navigation::handles(id)
                || linked::is_split(id)
                || group_merge::handles(id) && id != group_merge::FOCUS
                || (id.starts_with("group.")
                    && !matches!(
                        id,
                        "group.keep" | "group.pin" | "group.unpin" | closing::SAVED
                    )))
    }

    pub(super) fn modal_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let shown = self.modal_tab().is_some();
        [
            (
                "editorPartModal",
                shown && self.modal.focus.contains_focused(w, cx),
            ),
            ("editorPartModalVisible", shown),
            ("editorPartModalMaximized", shown && self.modal_maximized()),
            ("editorPartModalCanMaximize", shown),
            (
                "editorPartModalCanMoveToEditorArea",
                self.offers_modal(TO_MAIN),
            ),
            ("editorPartModalNavigation", self.modal_trail().is_some()),
            ("editorPartModalSidebar", false),
            ("editorPartModalSidebarVisible", false),
        ]
        .into_iter()
    }

    /// Keep shortcuts from changing what is behind, and close the box with
    /// Escape in an empty search field.
    pub(super) fn modal_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.modal_tab().is_none() || self.picker.is_some() {
            return false;
        }
        if key.key == "escape" && !key.modifiers.modified() && self.in_empty_search(w, cx) {
            self.close_modal(w, cx);
            return true;
        }
        self.modal_mode() != Mode::All
            && matches!(self.pressed(key, w, cx).found, Found::Command { id, .. } if blocked(&id))
    }

    fn in_empty_search(&self, w: &Window, cx: &App) -> bool {
        let field = match self.modal_tab().map(|ix| &self.tabs[ix]) {
            Some(Tab::Settings(page)) if page.draft.is_none() => &page.filter,
            Some(Tab::Shortcuts(page)) => &page.query,
            _ => return false,
        };
        field.focus_handle(cx).is_focused(w) && field.read(cx).value().is_empty()
    }

    /// Escape in anything that has no use for it.
    pub(super) fn modal_escape(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let terminal = self.focused_terminal(w, cx);
        if self.modal_tab().is_none()
            || event.keystroke.key != "escape"
            || event.keystroke.modifiers.modified()
            || event.is_held
            || w.default_prevented()
            || terminal.is_some_and(|term| term.focus_handle(cx).is_focused(w))
        {
            return false;
        }
        self.close_modal(w, cx);
        true
    }

    pub(super) fn hold_modal(&mut self, edge: Edge, at: gpui::Point<Pixels>, room: Room) {
        if !self.modal.memory.maximized {
            let frame = self.modal.memory.frame(room);
            self.modal.hold = Some(Hold::new(edge, at, frame));
        }
    }

    pub(super) fn drag_modal(&mut self, at: gpui::Point<Pixels>, room: Room) -> bool {
        self.modal
            .hold
            .as_mut()
            .is_some_and(|hold| hold.to(at, room))
    }

    pub(super) fn drop_modal(&mut self, room: Room, cx: &mut Context<Self>) {
        if let Some(hold) = self.modal.hold.take()
            && self.modal.memory.follow(&hold, room)
        {
            self.keep_modal(cx);
        }
    }

    /// Double-click on the header, or on an edge.
    pub(super) fn restore_modal_size(&mut self, header: bool, cx: &mut Context<Self>) {
        self.modal.hold = None;
        self.modal.memory.restore(header);
        self.keep_modal(cx);
    }

    fn keep_modal(&mut self, cx: &mut Context<Self>) {
        let kept = settings::profile().and_then(|dir| self.modal.memory.write(&dir));
        if let Err(error) = kept {
            let text = format!("Could not keep the size of the editor. {error:#}");
            self.message("warn", text, cx);
        }
        cx.notify();
    }

    /// The button for the full window in a video.
    pub(super) fn toggle_video(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.video.is_some() {
            return self.close_modal(w, cx);
        }
        if self
            .groups
            .group_of(ix)
            .is_some_and(|group| self.groups.is_above(group))
        {
            return self.close(ix, w, cx);
        }
        if self.modal_mode() == Mode::Off {
            return;
        }
        self.activate(ix, w, cx);
        self.open_modal(w, cx);
        self.modal.video = self.tabs.get(self.active).map(Tab::tab_id);
        self.tell_video(true, cx);
        self.focus_editor(w, cx);
        cx.notify();
    }

    fn tell_video(&self, _large: bool, _cx: &mut Context<Self>) {
        #[cfg(any(target_os = "macos", windows))]
        for player in self.tabs.iter().filter_map(|tab| tab.player(_cx)) {
            player.read(_cx).tell_size(_large);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_has_three_values_and_a_default() {
        for (value, mode) in [
            (json!("off"), Mode::Off),
            (json!("some"), Mode::Some),
            (json!("all"), Mode::All),
            (json!("other"), Mode::Some),
            (Value::Null, Mode::Some),
        ] {
            assert_eq!(Mode::read(&value, false), mode, "{value}");
        }
        assert_eq!(Mode::read(&Value::Null, true), Mode::Off);
        assert_eq!(Mode::read(&json!("some"), true), Mode::Some);
    }

    #[test]
    fn shortcuts_for_the_window_behind_do_nothing() {
        for id in [
            "workbench.action.quickOpen",
            "workbench.action.showCommands",
            "workbench.action.toggleSidebarVisibility",
            "workbench.action.nextEditor",
        ] {
            assert!(blocked(id), "{id}");
        }
        for id in [
            CLOSE,
            "workbench.action.files.save",
            "editor.action.commentLine",
            "actions.find",
            "fixture.command",
        ] {
            assert!(!blocked(id), "{id}");
        }
        for id in [CLOSE, TO_MAIN, TO_WINDOW, MAXIMIZE, NEXT, PREVIOUS] {
            assert!(COMMANDS.iter().any(|row| row.0 == id), "{id}");
            assert_eq!(menus::native_id(id), Some(id));
        }
    }
}
