//! The commands of Keyboard Shortcuts, by their names in VS Code. The buttons
//! and the menus of the page do the same.
use super::*;
use crate::workbench::{locale::NativeMenu, menu_key, page_keys::Entry};
use gpui::Pixels;
use serde::Serialize;

pub(super) const DEFINE: &str = "keybindings.editor.defineKeybinding";
pub(super) const ADD: &str = "keybindings.editor.addKeybinding";
pub(super) const WHEN: &str = "keybindings.editor.defineWhenExpression";
const ACCEPT: &str = "keybindings.editor.acceptWhenExpression";
const REJECT: &str = "keybindings.editor.rejectWhenExpression";
pub(super) const REMOVE: &str = "keybindings.editor.removeKeybinding";
const RESET: &str = "keybindings.editor.resetKeybinding";
pub(in crate::workbench) const SEARCH: &str = "keybindings.editor.searchKeybindings";
pub(in crate::workbench) const FOCUS: &str = "keybindings.editor.focusKeybindings";
const CLEAR: &str = "keybindings.editor.clearSearchResults";
pub(super) const FORGET: &str = "keybindings.editor.clearSearchHistory";
pub(super) const LISTEN: &str = "keybindings.editor.recordSearchKeys";
pub(super) const SORT: &str = "keybindings.editor.toggleSortByPrecedence";
const SAME: &str = "keybindings.editor.showConflicts";
const COPY: &str = "keybindings.editor.copyKeybindingEntry";
const COPY_ID: &str = "keybindings.editor.copyCommandKeybindingEntry";
const COPY_TITLE: &str = "keybindings.editor.copyCommandTitle";
const SYSTEM: &str = "keybindings.editor.showDefaultKeybindings";
const EXTENSIONS: &str = "keybindings.editor.showExtensionKeybindings";
const USER: &str = "keybindings.editor.showUserKeybindings";

const ROW: &str = "inKeybindings && keybindingFocus && !whenFocus";
const FIELD: &str = "inKeybindings && whenFocus && !suggestWidgetVisible";

pub(in crate::workbench) const KEYS: &[Entry] = &[
    Entry::new(DEFINE, "enter", ROW),
    Entry::new(ADD, "cmd-k cmd-a", "inKeybindings && keybindingFocus"),
    Entry::new(WHEN, "cmd-k cmd-e", "inKeybindings && keybindingFocus"),
    Entry::new(ACCEPT, "enter", FIELD),
    Entry::new(REJECT, "escape", FIELD),
    Entry::new(
        REMOVE,
        "delete",
        "inKeybindings && keybindingFocus && !inputFocus",
    )
    .on_mac("cmd-backspace"),
    // VS Code has no key for this one.
    Entry::new(
        RESET,
        "shift-delete",
        "inKeybindings && keybindingFocus && !inputFocus",
    ),
    Entry::new(SEARCH, "cmd-f", "inKeybindings"),
    Entry::new(FOCUS, "cmd-down", "inKeybindings && inKeybindingsSearch"),
    Entry::new(
        CLEAR,
        "escape",
        "inKeybindings && inKeybindingsSearch && keybindingsSearchHasValue",
    ),
    // VS Code wants the cursor in the field first.
    Entry::new(LISTEN, "alt-k", "inKeybindings").on_mac("cmd-alt-k"),
    Entry::new(SORT, "alt-p", "inKeybindings").on_mac("cmd-alt-p"),
    Entry::new(COPY, "cmd-c", ROW),
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id.starts_with("keybindings.editor.")
}

/// Commands that only a key, a button or a menu runs.
pub(in crate::workbench) fn unlisted(id: &str) -> bool {
    handles(id) && id != FORGET
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    All,
    Command,
    Title,
}

/// A row in the way of keybindings.json.
#[derive(Serialize)]
struct Copied<'a> {
    key: String,
    command: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    when: &'a str,
}

fn copied(row: &Row, part: Part, os: OperatingSystem) -> String {
    let command = known_name(&row.id);
    match part {
        Part::Command => command.into(),
        Part::Title => row.title.clone(),
        Part::All => serde_json::to_string_pretty(&Copied {
            key: json_keys(&row.strokes, os),
            command,
            when: &row.when,
        })
        .unwrap(),
    }
}

fn action(id: &str) -> Option<Action> {
    Some(match id {
        DEFINE => Action::Record,
        ADD => Action::Add,
        WHEN => Action::When,
        ACCEPT => Action::Accept,
        REJECT => Action::Cancel,
        REMOVE => Action::Remove,
        RESET => Action::Reset,
        SEARCH => Action::Find,
        CLEAR => Action::Search(""),
        LISTEN => Action::Listen,
        SORT => Action::Sort,
        SAME => Action::Same,
        COPY => Action::Copy(Part::All),
        COPY_ID => Action::Copy(Part::Command),
        COPY_TITLE => Action::Copy(Part::Title),
        SYSTEM => Action::Search("@source:system"),
        EXTENSIONS => Action::Search("@source:extension"),
        USER => Action::Search("@source:user"),
        _ => return None,
    })
}

impl Page {
    fn found(&self) -> String {
        let order = match self.by_precedence {
            true => "precedence",
            false => "alphabetical",
        };
        let count = self.filtered.len();
        format!("Showing {count} Keybindings in {order} order")
    }

    /// Whether one of its fields has the keyboard.
    pub(in crate::workbench) fn typing(&self, w: &Window, cx: &App) -> bool {
        self.query.focus_handle(cx).is_focused(w) || self.has_when(w, cx)
    }

    /// Record other keys for the same change.
    pub(super) fn again(&self) -> Action {
        match self.mode {
            Mode::Review(Edit::Add(_)) => Action::Add,
            _ => Action::Record,
        }
    }

    pub(super) fn listens(&self) -> bool {
        matches!(self.mode, Mode::Listen)
    }

    fn row_menu(&self) -> Option<NativeMenu> {
        let row = self.target()?;
        let entry = |menu: NativeMenu, title: &'static str, id| menu.menu(title, Box::new(Cmd(id)));
        let mut menu = entry(NativeMenu::new(), "Copy", COPY);
        menu = entry(menu, "Copy Command ID", COPY_ID);
        menu = entry(menu, "Copy Command Title", COPY_TITLE).separator();
        if row.removed {
            return Some(entry(menu, "Restore Keybinding", REMOVE));
        }
        let has_keys = !row.strokes.is_empty();
        if has_keys {
            menu = entry(menu, "Change Keybinding...", DEFINE);
        }
        menu = entry(menu, "Add Keybinding...", ADD).separator();
        let is_changed =
            (self.profile.as_ref()).is_some_and(|profile| !profile.for_command(&row.id).is_empty());
        menu = menu
            .menu_with_disabled("Remove Keybinding", !has_keys, Box::new(Cmd(REMOVE)))
            .menu_with_disabled("Reset Keybinding", !is_changed, Box::new(Cmd(RESET)))
            .separator()
            .menu_with_disabled("Change When Expression", !has_keys, Box::new(Cmd(WHEN)))
            .separator()
            .menu_with_disabled("Show Same Keybindings", !has_keys, Box::new(Cmd(SAME)));
        Some(menu)
    }

    /// The list, its length and the selected row, if it has the keyboard.
    pub(in crate::workbench) fn list(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        let row = (!self.filtered.is_empty()).then_some(self.selected);
        (self.focus.is_focused(w) && matches!(self.mode, Mode::Browse)).then(|| {
            let scroll = self.scroll.clone();
            (scroll, self.filtered.len(), row)
        })
    }
}

/// What the "…" button of the editor has for this page.
pub(in crate::workbench) fn title_menu(menu: NativeMenu) -> NativeMenu {
    menu.menu("Show System Keybindings", Box::new(Cmd(SYSTEM)))
        .menu("Show Extension Keybindings", Box::new(Cmd(EXTENSIONS)))
        .menu("Show User Keybindings", Box::new(Cmd(USER)))
}

impl Workbench {
    pub(in crate::workbench) fn active_shortcuts(&self) -> Option<&Page> {
        match self.tabs.get(self.active) {
            Some(Tab::Shortcuts(page)) => Some(page),
            _ => None,
        }
    }

    pub(in crate::workbench) fn shortcut_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let page = self.active_shortcuts();
        let is = |test: &dyn Fn(&Page) -> bool| page.is_some_and(test);
        let in_field = |page: &Page| page.query.focus_handle(cx).is_focused(w);
        let when = is(&|page| page.has_when(w, cx));
        let on_row = |page: &Page| page.focus.is_focused(w) && page.target().is_some();
        let offers = is(&Page::has_offers).then_some(("suggestWidgetVisible", true));
        [
            ("inKeybindings", page.is_some()),
            ("inKeybindingsSearch", is(&in_field)),
            (
                "keybindingsSearchHasValue",
                is(&|page| !page.query.read(cx).value().is_empty()),
            ),
            ("keybindingFocus", when || is(&on_row)),
            ("whenFocus", when),
        ]
        .into_iter()
        .chain(offers)
    }

    pub(in crate::workbench) fn shortcuts_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.active_shortcuts() else {
            return;
        };
        if id == FORGET {
            return self.searches.forget(Field::Shortcuts);
        }
        let action = match id {
            FOCUS => Some(Action::Select(page.selected)),
            _ => action(id),
        };
        if let Some(action) = action {
            self.shortcut_action(action, w, cx);
        }
    }

    pub(super) fn row_menu(
        &mut self,
        row: usize,
        at: gpui::Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcut_action(Action::Select(row), w, cx);
        if let Some(menu) = self.shortcut_page().and_then(|page| page.row_menu()) {
            menu_key::show("shortcut", menu, at, w, cx);
        }
    }

    /// The menu beside the buttons of the page.
    pub(super) fn shortcuts_menu(&self, at: gpui::Point<Pixels>, w: &mut Window, cx: &mut App) {
        let menu = title_menu(NativeMenu::new())
            .separator()
            .menu("Clear Search History", Box::new(Cmd(FORGET)));
        menu_key::show("shortcuts", menu, at, w, cx);
    }

    /// Actions that change what the list shows, or nothing at all.
    pub(super) fn look_up_shortcuts(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let os = cx.platform_info().os;
        let Some(page) = self.shortcut_page() else {
            return;
        };
        page.notice.clear();
        let query = page.query.clone();
        let id = page.target().map(|row| row.id.clone());
        let search = |text: String, w: &mut Window, cx: &mut Context<Self>| {
            query.update(cx, |field, cx| field.set_value(text, w, cx));
        };
        match action {
            Action::Listen if page.listens() => self.stop_listening(w, cx),
            Action::Listen => {
                page.cancel();
                page.draft.clear();
                page.mode = Mode::Listen;
                query.update(cx, |field, cx| {
                    field.set_placeholder("Recording Keys. Press Escape to exit", w, cx);
                });
                w.focus(&query.focus_handle(cx), cx);
                self.announce("Recording Keys. Press Escape to exit", cx);
            }
            Action::Search(text) => {
                search(text.into(), w, cx);
                page.filter(None, cx);
                w.focus(&query.focus_handle(cx), cx);
                self.searches.add(Field::Shortcuts, text);
                self.tell_shortcuts(w, cx);
            }
            Action::Same => {
                let keys = page.target().map(|row| json_keys(&row.strokes, os));
                if let Some(keys) = keys.filter(|keys| !keys.is_empty()) {
                    let text = format!("\"{keys}\"");
                    search(text.clone(), w, cx);
                    page.filter(id.as_deref(), cx);
                    self.searches.add(Field::Shortcuts, &text);
                    self.tell_shortcuts(w, cx);
                }
            }
            Action::Sort => {
                page.by_precedence ^= true;
                page.filter(id.as_deref(), cx);
                self.tell_shortcuts(w, cx);
            }
            Action::Copy(part) => {
                if let Some(row) = page.target() {
                    let text = copied(row, part, os);
                    self.copy_text(text, cx);
                }
            }
            _ => {}
        }
    }

    fn tell_shortcuts(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(page) = self.active_shortcuts() else {
            return;
        };
        let mut text = page.found();
        let is_wordy = self
            .settings
            .get("accessibility.verbosity.keybindingsEditor", "")
            != false;
        if is_wordy && page.query.focus_handle(cx).is_focused(w) {
            let key = self.page_label(FOCUS, cx);
            text += &format!(". Use {key} to navigate to the results table.");
        }
        self.announce(text, cx);
    }

    /// A search has been there for a moment.
    pub(in crate::workbench) fn searched_shortcuts(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.active_shortcuts().map(Page::found) {
            self.announce(text, cx);
        }
    }

    pub(in crate::workbench) fn stop_listening(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shortcut_page().filter(|page| page.listens()) else {
            return;
        };
        page.mode = Mode::Browse;
        page.draft.clear();
        let query = page.query.clone();
        query.update(cx, |field, cx| field.set_placeholder(HINT, w, cx));
        cx.notify();
    }

    /// Search for the keys that were pressed.
    pub(super) fn listen(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        if key.key == "escape" && !key.modifiers.modified() {
            return self.stop_listening(w, cx);
        }
        let os = cx.platform_info().os;
        let Some(page) = self.shortcut_page().filter(|_| !key.is_modifier_key()) else {
            return;
        };
        match recorded(key, false, os) {
            Ok(key) => {
                if page.draft.len() == 2 {
                    page.draft.clear();
                }
                page.draft.push(key);
                page.notice.clear();
                let text = format!("\"{}\"", json_keys(&page.draft, os));
                let query = page.query.clone();
                query.update(cx, |field, cx| field.set_value(text, w, cx));
                page.filter(None, cx);
            }
            Err(error) => page.notice = error.to_string(),
        }
        cx.notify();
    }

    /// Up goes to earlier searches. Down comes back, and then to the list.
    pub(in crate::workbench) fn past_search(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.active_shortcuts() else {
            return;
        };
        let (query, row) = (page.query.clone(), page.selected);
        if self.page_history(Field::Shortcuts, &query, back, w, cx) {
            if let Some(page) = self.shortcut_page() {
                page.filter(None, cx);
            }
            cx.notify();
        } else if !back {
            self.shortcut_action(Action::Select(row), w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_does_something() {
        let own: Vec<_> = COMMANDS.iter().filter(|(id, _, _)| handles(id)).collect();
        assert_eq!(own.len(), 20);
        for (id, title, _) in own {
            assert!(
                action(id).is_some() || matches!(*id, FOCUS | FORGET),
                "{id}"
            );
            assert!(!title.is_empty() && unlisted(id) != (*id == FORGET), "{id}");
        }
    }

    #[test]
    fn a_copied_row_can_go_into_the_file() {
        let os = OperatingSystem::Windows;
        let mut row = Row {
            id: "save".into(),
            title: "File: Save".into(),
            strokes: parse_strokes("ctrl-k alt-shift-s", os).unwrap(),
            when: "editorTextFocus".into(),
            ..Default::default()
        };
        assert_eq!(
            copied(&row, Part::All, os),
            "{\n  \"key\": \"ctrl+k shift+alt+s\",\n  \
             \"command\": \"workbench.action.files.save\",\n  \
             \"when\": \"editorTextFocus\"\n}"
        );
        assert_eq!(copied(&row, Part::Title, os), "File: Save");
        assert_eq!(
            copied(&row, Part::Command, os),
            "workbench.action.files.save"
        );
        row.strokes.clear();
        row.when.clear();
        let text = copied(&row, Part::All, os);
        assert!(text.starts_with("{\n  \"key\": \"\",") && !text.contains("when"));
    }
}
