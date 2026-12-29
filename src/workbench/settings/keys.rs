//! The commands of the Settings page, by their names in VS Code, and their
//! keys. Moves inside of a list and an open setting have keys in `editor.rs`.
use super::*;
use crate::workbench::{
    locale::NativeMenu,
    menu_key,
    offers::{Offers, Press},
    page_keys::Entry,
    page_searches::Field,
};
use collection::Command;
use gpui::{App, Pixels, Point};

pub(in crate::workbench) const SEARCH: &str = "settings.action.search";
const CLEAR: &str = "settings.action.clearSearchResults";
/// This does the same as the next one.
const FILE: &str = "settings.action.focusSettingsFile";
const FROM_SEARCH: &str = "settings.action.focusSettingsFromSearch";
const PREVIOUS: &str = "settings.action.showPreviousSearch";
const ON_ENTER: &str = "settings.action.focusSettingsFromSearchOnEnter";
const TO_SEARCH: &str = "settings.action.focusSearchFromSettings";
const LIST: &str = "settings.action.focusSettingsList";
pub(in crate::workbench) const CATEGORIES: &str = "settings.action.focusTOC";
pub(in crate::workbench) const CONTROL: &str = "settings.action.focusSettingControl";
pub(in crate::workbench) const MENU: &str = "settings.action.showContextMenu";
const LEVEL_UP: &str = "settings.action.focusLevelUp";
pub(in crate::workbench) const JSON: &str = "settings.switchToJSON";
const UNTRUSTED: &str = "settings.filterUntrusted";
// These are only in a menu of VS Code. Here they can have keys.
const RESET: &str = "settings.resetSetting";
const COPY_ID: &str = "settings.copySettingId";
const COPY_JSON: &str = "settings.copySettingAsJSON";
const EVERYWHERE: &str = "settings.applyToAllProfiles";

const IDS: [&str; 18] = [
    SEARCH,
    CLEAR,
    FILE,
    FROM_SEARCH,
    PREVIOUS,
    ON_ENTER,
    TO_SEARCH,
    LIST,
    CATEGORIES,
    CONTROL,
    MENU,
    LEVEL_UP,
    JSON,
    UNTRUSTED,
    RESET,
    COPY_ID,
    COPY_JSON,
    EVERYWHERE,
];

const FIELD: &str = "inSettingsEditor && inSettingsSearch && !suggestWidgetVisible";
const ROW: &str = "inSettingsEditor && settingRowFocus";

pub(in crate::workbench) const KEYS: &[Entry] = &[
    Entry::new(SEARCH, "cmd-f", "inSettingsEditor"),
    Entry::new(CLEAR, "escape", "inSettingsEditor && inSettingsSearch"),
    Entry::new(FROM_SEARCH, "down", FIELD),
    Entry::new(PREVIOUS, "up", FIELD),
    Entry::new(ON_ENTER, "enter", FIELD),
    Entry::new(
        TO_SEARCH,
        "up",
        "inSettingsEditor && settingRowFocus && settingFirstRowFocus",
    ),
    Entry::new(LIST, "enter", "inSettingsEditor && settingsTocRowFocus"),
    Entry::new(CATEGORIES, "left", ROW),
    Entry::new(CONTROL, "enter", ROW),
    Entry::new(MENU, "shift-f9", "inSettingsEditor"),
    Entry::new(
        LEVEL_UP,
        "escape",
        "inSettingsEditor && !inSettingsSearch && !inSettingsJSONEditor",
    ),
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    IDS.contains(&id)
}

/// Whether the command palette has a command while the page is in front.
pub(super) fn listed(id: &str) -> bool {
    matches!(id, SEARCH | CLEAR | CATEGORIES | MENU | LEVEL_UP)
}

/// The setting that a search is about, if it is just one.
fn searched(query: &str, known: impl Fn(&str) -> bool) -> Option<&str> {
    let query = query.trim();
    let id = query.strip_prefix("@id:").map(str::trim);
    id.or_else(|| known(query).then_some(query))
}

/// The filter that ends at the cursor, and its place.
fn word(text: &str, cursor: usize) -> Option<(std::ops::Range<usize>, &str)> {
    let blank = |c: char| c.is_whitespace();
    let (before, after) = (text.get(..cursor)?, &text[cursor..]);
    let start = before.rfind(blank).map_or(0, |at| at + 1);
    let end = cursor + after.find(blank).unwrap_or(after.len());
    Some((start..end, &before[start..]))
}

impl Page {
    fn in_search(&self, w: &Window, cx: &App) -> bool {
        self.filter.focus_handle(cx).is_focused(w)
    }

    fn on_row(&self, w: &Window) -> bool {
        self.draft.is_none() && self.focus.is_focused(w) && !self.rows.is_empty()
    }

    /// The list, its length and the selected row, if it has the keyboard.
    pub fn list(&self, w: &Window) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        self.on_row(w)
            .then(|| (self.scroll.clone(), self.rows.len(), Some(self.selected)))
    }

    /// What Escape does in the list, the categories and an open setting.
    fn level_up(&self, w: &Window) -> Action {
        let field = |draft: &editor::Draft| {
            let list = draft.collection.as_ref();
            list.is_some_and(|list| list.field.is_some())
        };
        match &self.draft {
            Some(draft) if field(draft) => Action::Member(Command::Back),
            Some(_) => Action::Cancel,
            None if self.contents.shown && !self.contents_focus.is_focused(w) => Action::Contents,
            None => Action::Filter,
        }
    }
}

impl Workbench {
    fn active_settings(&self) -> Option<&Page> {
        match self.tabs.get(self.active) {
            Some(Tab::Settings(page)) => Some(page),
            _ => None,
        }
    }

    pub(in crate::workbench) fn focused_setting(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        self.active_settings()?.list(w)
    }

    pub(in crate::workbench) fn settings_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let page = self.active_settings();
        let is = |test: &dyn Fn(&Page) -> bool| page.is_some_and(test);
        let row = is(&|page| page.on_row(w));
        let offers = is(&|page| page.offers.is_some()).then_some(("suggestWidgetVisible", true));
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let path = doc.and_then(|doc| doc.path.as_deref());
        [
            ("inSettingsEditor", page.is_some()),
            (
                "inSettingsJSONEditor",
                path.is_some_and(|path| path.ends_with("settings.json")),
            ),
            ("inSettingsSearch", is(&|page| page.in_search(w, cx))),
            (
                "settingsTocRowFocus",
                is(&|page| page.draft.is_none() && page.contents_focus.is_focused(w)),
            ),
            ("settingRowFocus", row),
            (
                "settingFirstRowFocus",
                row && is(&|page| page.selected == 0),
            ),
        ]
        .into_iter()
        .chain(offers)
    }

    /// Whether the command palette leaves a command of the page out.
    pub(super) fn hides_page_command(&self, id: &str) -> bool {
        handles(id) && !(listed(id) && self.active_settings().is_some())
    }

    pub(in crate::workbench) fn settings_page_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == UNTRUSTED {
            let query = "@tag:requireTrustedWorkspace";
            return self.settings_command(commands::WORKSPACE, &json!(query), w, cx);
        }
        let Some(page) = self.active_settings() else {
            return;
        };
        let row = page.selected;
        let action = match id {
            SEARCH | TO_SEARCH => Action::Filter,
            CLEAR => Action::Clear,
            FILE | FROM_SEARCH => return self.past_setting(false, w, cx),
            PREVIOUS => return self.past_setting(true, w, cx),
            ON_ENTER | LIST => Action::Select(row),
            CATEGORIES if page.contents.shown => Action::Contents,
            CONTROL => Action::Edit(row),
            LEVEL_UP => page.level_up(w),
            JSON => Action::Json,
            MENU => {
                if !page.rows.is_empty() && page.draft.is_none() {
                    self.preference_action(Action::Select(row), w, cx);
                    self.show_row_menu(w, cx);
                }
                return;
            }
            RESET => Action::Reset(row),
            COPY_ID | COPY_JSON => return self.copy_setting(id == COPY_JSON, cx),
            EVERYWHERE => {
                let Some(item) = page.rows.get(row) else {
                    return;
                };
                let on = self.applies_everywhere(&item.key);
                Action::Everywhere(item.key.clone(), !on)
            }
            _ => return,
        };
        self.preference_action(action, w, cx);
    }

    /// Up goes to earlier searches. Down comes back, and then to the list.
    pub(in crate::workbench) fn past_setting(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.active_settings() else {
            return;
        };
        let (filter, row) = (page.filter.clone(), page.selected);
        if !self.page_history(Field::Settings, &filter, back, w, cx) && !back {
            self.preference_action(Action::Select(row), w, cx);
        }
    }

    fn copy_setting(&mut self, json: bool, cx: &mut Context<Self>) {
        let Some(page) = self.active_settings() else {
            return;
        };
        let Some(item) = page.rows.get(page.selected) else {
            return;
        };
        let text = if json {
            let project = &self.workspace.project;
            let slot = page.scope.slot(&self.settings, &item.key, &page.language);
            let slot = self.settings.policies.get(&item.key).or(slot);
            let value = slot.unwrap_or_else(|| {
                let found = (page.scope).effective(&self.settings, item, &page.language, project);
                found.0
            });
            let value = serde_json::to_string_pretty(value).unwrap_or_default();
            format!("\"{}\": {value}", item.key)
        } else {
            item.key.clone()
        };
        self.copy_text(text, cx);
    }

    pub(in crate::workbench) fn setting_menu(
        &mut self,
        row: usize,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preference_action(Action::Select(row), w, cx);
        let Some(page) = self.active_settings() else {
            return;
        };
        let Some(item) = page.rows.get(row) else {
            return;
        };
        let slot = page.scope.slot(&self.settings, &item.key, &page.language);
        let kept = slot.is_none() || self.settings.policies.get(&item.key).is_some();
        let mut menu = NativeMenu::new()
            .menu_with_disabled("Reset Setting", kept, Box::new(Cmd(RESET)))
            .separator()
            .menu("Copy Setting ID", Box::new(Cmd(COPY_ID)))
            .menu("Copy Setting as JSON", Box::new(Cmd(COPY_JSON)));
        if page.shares(self, item) {
            let on = self.applies_everywhere(&item.key);
            menu = menu.separator().menu_with_check(
                "Apply Setting to all Profiles",
                on,
                Box::new(Cmd(EVERYWHERE)),
            );
        }
        let notes = self.setting_notes(page, item);
        if notes.untrusted {
            menu = menu
                .separator()
                .menu("Manage Workspace Trust", Box::new(Cmd(trust::MANAGE)));
        }
        let visit =
            |place: &places::Place| Box::new(places::Visit(item.key.clone(), place.clone()));
        if !notes.places.is_empty() && !notes.managed {
            menu = menu.separator();
            // More of them are in the note.
            for place in notes.places.iter().take(12) {
                let label = format!("Go to Value in {}", place.label());
                menu = menu.menu(label, visit(place));
            }
        }
        if !notes.languages.is_empty() && !notes.managed {
            let list = notes
                .languages
                .iter()
                .fold(NativeMenu::new(), |list, place| {
                    list.entry(place.label().into(), false, false, visit(place))
                });
            menu = menu
                .separator()
                .submenu("Go to Default for a Language", list);
        }
        menu_key::show("setting", menu, at, w, cx);
    }

    /// Open the file, and go to the setting that the search is about.
    pub(super) fn open_page_json(
        &mut self,
        key: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let page = self.active_settings().context("Missing settings")?;
        let (scope, language) = (page.scope.clone(), page.language.clone());
        let query = page.filter.read(cx).value();
        let known = |key: &str| page.rows.iter().any(|item| item.key == key);
        let found = searched(&query, known).map(String::from);
        self.open_scope_file(&scope, w, cx)?;
        if let Some(key) = key {
            self.reveal_setting(
                if language.is_empty() { key } else { &language },
                true,
                w,
                cx,
            );
        } else if let Some(key) = found {
            self.reveal_setting(&key, false, w, cx);
        }
        Ok(())
    }

    /// A search has been there for a moment.
    pub(in crate::workbench) fn searched_settings(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.active_settings() else {
            return;
        };
        let text = match page.rows.len() {
            0 => "No Settings Found".into(),
            1 => "1 Setting Found".into(),
            count => format!("{count} Settings Found"),
        };
        self.announce(text, cx);
    }

    /// Filters to choose from, once one is begun or if someone asks.
    pub(super) fn offer_filters(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(ix) = self.tabs.iter().position(|t| matches!(t, Tab::Settings(_))) else {
            return;
        };
        let Tab::Settings(page) = &self.tabs[ix] else {
            return;
        };
        let input = page.filter.read(cx);
        let text = input.value();
        let found = word(&text, input.cursor())
            .filter(|(_, typed)| typed.starts_with('@') || asked && typed.is_empty());
        let offers = found.and_then(|(word, typed)| {
            let others = [&text[..word.start], &text[word.end..]].join(" ");
            let owners = self.preferences.iter().map(|item| item.owner.as_str());
            let names = filters::names(typed, &others, owners);
            if names
                .iter()
                .any(|name| name.trim_end() == typed && !typed.ends_with(':'))
            {
                return None;
            }
            Offers::new(names.iter().map(String::as_str), typed, word)
        });
        if let Tab::Settings(page) = &mut self.tabs[ix] {
            page.offers = offers;
        }
        cx.notify();
    }

    pub(in crate::workbench) fn take_filter(
        &mut self,
        row: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Settings(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(offers) = page.offers.take() {
            offers.insert(row, &page.filter, w, cx);
            // After `@lang:` come the languages.
            self.offer_filters(false, cx);
        }
    }

    /// Keys of the list of filters.
    pub(super) fn setting_filter_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Settings(page)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if !page.in_search(w, cx) || page.filter.read(cx).is_composing() {
            return false;
        }
        if key.key == "space" && key.modifiers == gpui::Modifiers::control() {
            self.offer_filters(true, cx);
            return true;
        }
        match page.offers.as_mut().and_then(|offers| offers.press(key)) {
            Some(Press::Take) => self.take_filter(None, w, cx),
            Some(Press::Close) => page.offers = None,
            Some(Press::Moved) => {}
            None => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_title() {
        for id in IDS {
            let row = COMMANDS.iter().find(|row| row.0 == id);
            let (_, title, _) = row.unwrap_or_else(|| panic!("{id}"));
            assert_eq!(title.starts_with("Preferences: "), listed(id), "{id}");
        }
    }

    #[test]
    fn a_search_for_one_setting_is_shown_in_the_file() {
        let known = |key: &str| key == "a.b";
        assert_eq!(searched(" a.b ", known), Some("a.b"));
        assert_eq!(searched("@id: c.d", known), Some("c.d"));
        assert_eq!(searched("a.b c", known), None);
    }

    #[test]
    fn a_filter_reaches_from_blank_to_blank() {
        assert_eq!(word("font @la x", 8), Some((5..8, "@la")));
        assert_eq!(word("font @lang:rust x", 8), Some((5..15, "@la")));
        assert_eq!(word("font ", 5), Some((5..5, "")));
        assert_eq!(word("", 0), Some((0..0, "")));
    }
}
