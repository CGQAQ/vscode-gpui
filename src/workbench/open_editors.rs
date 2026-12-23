//! Open Editors in Explorer: every tab as a row, under its group.
use super::*;
use explorer::sections::{ROW, Section};
use gpui_kit::component::native_menu::NativeMenu;
use std::collections::BTreeSet;
use workspace::tree::name_key;

pub(super) const FOCUS: &str = "workbench.files.action.focusOpenEditorsView";
const VISIBLE: &str = "explorer.openEditors.visible";
const MIN_VISIBLE: &str = "explorer.openEditors.minVisible";
const SORT_ORDER: &str = "explorer.openEditors.sortOrder";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    Group(usize),
    Editor { group: usize, ix: usize },
}

/// A row, whatever happens to the others.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Key {
    Group(u64),
    Editor(String),
}

/// A command for one group, from its row or its menu.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct GroupAction(pub u64, pub &'static str);

pub(super) struct OpenEditors {
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub selected: Option<Key>,
    pub chosen: chosen_editors::Chosen,
    /// The editor and group that had the last word on the selection.
    active: Option<Key>,
    pub typed: type_ahead::TypeAhead,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

impl OpenEditors {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            selected: None,
            chosen: Default::default(),
            active: None,
            typed: Default::default(),
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }
}

/// Rows for the list, between the two sizes that the settings ask for.
fn shown(count: usize, most: Option<u64>, least: Option<u64>) -> usize {
    let most = most.unwrap_or(9).max(1) as usize;
    count.min(most).max(least.unwrap_or(0).min(100) as usize)
}

impl Workbench {
    pub(super) fn open_editor_rows(&self) -> Vec<Row> {
        let order = self.settings.get(SORT_ORDER, "").as_str();
        let mut rows = vec![];
        for group in 0..self.groups.len() {
            if self.groups.len() > 1 {
                rows.push(Row::Group(group));
            }
            let mut tabs = self.groups.indices(group).to_vec();
            match order {
                Some("alphabetical") => tabs.sort_by_cached_key(|ix| name_key(&self.tab_name(*ix))),
                Some("fullPath") => tabs.sort_by_cached_key(|ix| {
                    // Editors without a file come first.
                    let path = self.tabs[*ix].path();
                    let parts = path.map(|path| {
                        let part = |part: std::path::Component| {
                            name_key(&part.as_os_str().to_string_lossy())
                        };
                        path.components().map(part).collect::<Vec<_>>()
                    });
                    let name = path.is_none().then(|| name_key(&self.tab_name(*ix)));
                    (parts, name)
                }),
                _ => {}
            }
            tabs.retain(|ix| !self.passing(*ix));
            rows.extend(tabs.into_iter().map(|ix| Row::Editor { group, ix }));
        }
        rows
    }

    pub(super) fn open_editors_sorted(&self) -> bool {
        matches!(
            self.settings.get(SORT_ORDER, "").as_str(),
            Some("alphabetical" | "fullPath")
        )
    }

    pub(super) fn open_editors_height(&self, count: usize) -> f32 {
        let number = |key| self.settings.get(key, "").as_u64();
        shown(count, number(VISIBLE), number(MIN_VISIBLE)) as f32 * ROW
    }

    pub(super) fn row_key(&self, row: Row) -> Key {
        match row {
            Row::Group(group) => Key::Group(self.groups.id(group)),
            Row::Editor { ix, .. } => Key::Editor(self.tabs[ix].tab_id()),
        }
    }

    /// The row still means the same group or editor.
    fn row_of(&self, key: &Key) -> Option<Row> {
        match key {
            Key::Group(id) => self.groups.with_id(*id).map(Row::Group),
            Key::Editor(id) => {
                let ix = self.tabs.iter().position(|tab| tab.tab_id() == *id)?;
                let group = self.groups.group_of(ix)?;
                Some(Row::Editor { group, ix })
            }
        }
    }

    pub(super) fn selected_open_row(&self, rows: &[Row]) -> Option<usize> {
        let selected = self.row_of(self.open_editors.selected.as_ref()?)?;
        rows.iter().position(|row| *row == selected)
    }

    /// The selection goes along when another editor becomes active.
    pub(super) fn sync_open_editors(&mut self) {
        if !self.section_open(Section::OpenEditors) {
            self.open_editors.active = None;
            return;
        }
        let group = self.groups.focused();
        let active = match self.groups.selected(group) {
            Some(ix) if ix < self.tabs.len() => Key::Editor(self.tabs[ix].tab_id()),
            _ => Key::Group(self.groups.id(group)),
        };
        if self.open_editors.active.as_ref() == Some(&active) {
            return;
        }
        self.open_editors.selected = Some(active.clone());
        self.open_editors.chosen.clear();
        self.open_editors.active = Some(active);
        self.reveal_open_row();
    }

    fn reveal_open_row(&self) {
        if let Some(row) = self.selected_open_row(&self.open_editor_rows()) {
            self.open_editors
                .scroll
                .scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// How many documents have changes that no timer saves right away.
    pub(super) fn unsaved_editors(&self) -> usize {
        (0..self.tabs.len())
            .filter(|ix| self.tabs[*ix].dirty() && !self.saves_soon(*ix))
            .map(|ix| self.model_index(ix).unwrap_or(ix))
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub(super) fn show_unsaved_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let unsaved = |row: &Row| match *row {
            Row::Editor { ix, .. } if self.tabs[ix].dirty() => Some(ix),
            _ => None,
        };
        if let Some(ix) = self.open_editor_rows().iter().find_map(unsaved) {
            self.activate(ix, w, cx);
        }
    }

    pub(super) fn focus_open_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_section(Section::OpenEditors, w, cx);
        w.focus(&self.open_editors.focus, cx);
    }

    /// `keep` leaves the keyboard in the list.
    pub(super) fn open_from_list(
        &mut self,
        key: &Key,
        keep: bool,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editors.selected = Some(key.clone());
        self.open_editors.chosen.clear();
        cx.notify();
        let Some(Row::Editor { ix, .. }) = self.row_of(key) else {
            return;
        };
        if side && let Some(path) = self.tabs[ix].path().map(Path::to_owned) {
            self.open_to_side(&path, w, cx);
        } else {
            self.activate(ix, w, cx);
        }
        // The click already chose the row.
        self.open_editors.active = Some(key.clone());
        if keep {
            w.focus(&self.open_editors.focus, cx);
        }
    }

    pub(super) fn group_action(
        &mut self,
        action: &GroupAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.groups.with_id(action.0) else {
            return;
        };
        let editors = self.groups.indices(group).to_vec();
        match (action.1, editors.first()) {
            (saving::commands::GROUP, _) => self.save_tabs(editors, true, w, cx),
            (command, Some(ix)) => self.close_editors(command, Some(*ix), w, cx),
            (_, None) => {
                self.close_empty_group(group, w, cx);
            }
        }
    }

    pub(super) fn open_editors_menu(
        &mut self,
        key: &Key,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editors.selected = Some(key.clone());
        w.focus(&self.open_editors.focus, cx);
        cx.notify();
        if let Some(editors) = self.chosen_editors(w).filter(|editors| editors.len() > 1) {
            return self.chosen_menu(&editors).show(position, w, cx);
        }
        self.open_editors.chosen.clear();
        match key {
            Key::Group(id) => NativeMenu::new()
                .menu(
                    "Save All in Group",
                    Box::new(GroupAction(*id, saving::commands::GROUP)),
                )
                .separator()
                .menu("Close All", Box::new(GroupAction(*id, closing::GROUP)))
                .show(position, w, cx),
            Key::Editor(_) => {
                if let Some(Row::Editor { ix, .. }) = self.row_of(key) {
                    self.open_list_menu(ix, position, w, cx);
                }
            }
        }
    }

    /// What the menu of an editor in the list offers, after the entries of
    /// extensions.
    pub(super) fn list_menu(&self, ix: usize, mut menu: NativeMenu) -> NativeMenu {
        use tabs::TabAction;
        let tab = &self.tabs[ix];
        let id = tab.tab_id();
        if !menu.is_empty() {
            menu = menu.separator();
        }
        let file = |menu: NativeMenu, title: &'static str, command| {
            menu.menu(title, Box::new(TabAction::File(id.clone(), command)))
        };
        let run = |menu: NativeMenu, title: &'static str, command| {
            menu.menu(title, Box::new(TabAction::Run(id.clone(), command)))
        };
        if tab.path().is_some() {
            for (title, command) in [
                ("Open to the Side", file_commands::TO_SIDE),
                (file_commands::REVEAL_TITLE, file_commands::REVEAL),
            ] {
                menu = file(menu, title, command);
            }
            menu = file(
                menu.separator(),
                "Reopen Editor With…",
                file_commands::OPEN_WITH,
            )
            .separator();
            for (title, command) in [
                ("Copy Path", file_commands::COPY_PATH),
                ("Copy Relative Path", file_commands::COPY_RELATIVE),
            ] {
                menu = file(menu, title, command);
            }
            menu = menu.separator();
        }
        if tab.dirty() {
            menu = run(menu, "Save", "save");
            if tab.path().is_some() {
                menu = run(menu, "Revert File", "revert");
            }
            menu = menu.separator();
        }
        if self.can_compare(ix) {
            let saved = tab.path().is_some();
            if saved && tab.dirty() && matches!(tab, Tab::Doc(_) | Tab::Linked(_)) {
                menu = run(menu, "Compare with Saved", "compareSaved");
            }
            if self.comparing.first.is_some() {
                menu = file(menu, "Compare with Selected", file_commands::COMPARE);
            }
            menu = file(menu, "Select for Compare", file_commands::SELECT).separator();
        }
        menu = menu.menu("Close", Box::new(TabAction::Close(id.clone())));
        for (title, command) in [
            ("Close Others", closing::OTHERS),
            ("Close Saved", closing::SAVED),
            ("Close All", closing::GROUP),
        ] {
            menu = menu.menu(title, Box::new(TabAction::CloseMany(id.clone(), command)));
        }
        menu
    }

    pub(super) fn open_editors_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some()
            || !self.section_open(Section::OpenEditors)
            || !self.open_editors.focus.is_focused(w)
        {
            return false;
        }
        const PAGE: usize = 9;
        let rows = self.open_editor_rows();
        let current = self.selected_open_row(&rows);
        let last = rows.len().saturating_sub(1);
        let at = current.unwrap_or(0);
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.secondary(cx) && !mods.shift && !mods.alt && key == "a" {
            self.choose_all_editors(cx);
            return true;
        }
        let extends = mods.shift && !mods.alt && !mods.control && !mods.platform;
        if extends && matches!(key, "up" | "down") {
            let next = if key == "up" {
                at.saturating_sub(1)
            } else {
                (at + 1).min(last)
            };
            if let Some(row) = rows.get(next) {
                self.choose_editor_row(&self.row_key(*row), true, w, cx);
                self.reveal_open_row();
            }
            return true;
        }
        let next = match key {
            "enter" if !mods.shift && !mods.alt => {
                if let Some(row) = current {
                    let side = mods.control || mods.platform;
                    let key = self.row_key(rows[row]);
                    self.open_from_list(&key, false, side, w, cx);
                }
                return true;
            }
            _ if mods.modified() => return false,
            "escape" => {
                self.focus_editor(w, cx);
                return true;
            }
            "space" if !self.open_editors.typed.started() => {
                if let Some(row) = current {
                    let key = self.row_key(rows[row]);
                    self.open_from_list(&key, true, false, w, cx);
                }
                return true;
            }
            "home" => 0,
            "end" => last,
            "up" => at.saturating_sub(1),
            "down" if current.is_none() => 0,
            "down" => (at + 1).min(last),
            "pageup" => at.saturating_sub(PAGE),
            "pagedown" => (at + PAGE).min(last),
            _ => {
                let name = |row: &Row| match row {
                    Row::Group(_) => String::new(),
                    Row::Editor { ix, .. } => self.tab_name(*ix),
                };
                let names: Vec<_> = rows.iter().map(name).collect();
                let freely = self.types_freely();
                match self.open_editors.typed.go(event, &names, current, freely) {
                    Some(Some(row)) => row,
                    Some(None) => return true,
                    None => return false,
                }
            }
        };
        if let Some(row) = rows.get(next) {
            self.open_editors.selected = Some(self.row_key(*row));
            self.open_editors.chosen.clear();
            self.reveal_open_row();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_bound_the_list() {
        assert_eq!(shown(3, None, None), 3);
        assert_eq!(shown(30, None, None), 9);
        assert_eq!(shown(30, Some(12), None), 12);
        assert_eq!(shown(3, Some(0), None), 1);
        assert_eq!(shown(0, None, None), 0);
        assert_eq!(shown(1, Some(9), Some(4)), 4);
        assert_eq!(shown(9, Some(2), Some(4)), 4);
        assert_eq!(shown(0, None, Some(u64::MAX)), 100);
    }
}
