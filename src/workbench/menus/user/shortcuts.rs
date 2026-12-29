//! Profile-only Keyboard Shortcuts editor. Keystrokes are intercepted only
//! while its list/recorder owns focus. A separate review step owns all writes.
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::page_searches::Field;
use anyhow::{Context as _, Result, ensure};
use filter::Filter;
use profile::Profile;
use rows::{Row, catalog, key_text, recorded};
use std::collections::HashMap;

mod commands;
#[cfg(test)]
mod conform;
mod defaults;
mod define;
mod filter;
mod insert;
pub(in crate::workbench) mod inspect;
mod key_words;
#[cfg(test)]
mod parity;
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;
mod profile;
mod rows;
mod transfer;
mod view;
mod when;
pub(in crate::workbench) use commands::{FOCUS, KEYS, SEARCH, handles, unlisted};
pub(in crate::workbench) use defaults::known_name;
pub(in crate::workbench) use define::{DEFINE, Define};
pub(in crate::workbench::menus) use rows::extra_keys;

pub(in crate::workbench) const OPEN: &str = "workbench.action.openGlobalKeybindings";

#[derive(Clone)]
enum Edit {
    Assign(String),
    /// Another key, beside the one of the row.
    Add(String),
    /// The same keys with another condition.
    When(String),
    Remove,
    Reset,
}

enum Mode {
    Browse,
    /// Keys go to the search field.
    Listen,
    Capture {
        add: bool,
    },
    When(Box<when::When>),
    Review(Edit),
}

#[derive(Clone, Copy)]
enum Action {
    Find,
    Select(usize),
    Record,
    Add,
    When,
    Accept,
    Listen,
    Search(&'static str),
    Same,
    Sort,
    Copy(commands::Part),
    Remove,
    Reset,
    Review,
    Apply,
    Cancel,
    Refresh,
    Json,
}

const HINT: &str = "Type to search in keybindings";

pub(in crate::workbench) struct Page {
    pub(in crate::workbench) query: Entity<InputState>,
    pub(in crate::workbench) focus: FocusHandle,
    scroll: UniformListScrollHandle,
    rows: Vec<Row>,
    /// The extensions with their titles in small letters.
    titles: HashMap<String, String>,
    filtered: Vec<usize>,
    selected: usize,
    /// The order in which keys are looked up, instead of the titles.
    by_precedence: bool,
    mode: Mode,
    draft: Vec<KeybindingKeystroke>,
    profile: Option<Profile>,
    notice: String,
    _subscriptions: Vec<Subscription>,
}

impl Page {
    fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).hint(HINT, window, cx));
        let focus = cx.focus_handle().tab_stop(true);
        let field = query.focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe(&query, |app, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(page) = app.shortcut_page()
                    && matches!(page.mode, Mode::Browse)
                    && field == page.query
                {
                    page.filter(None, cx);
                    let text = page.query.read(cx).value().to_string();
                    app.note_search(Field::Shortcuts, text, cx);
                    cx.notify();
                }
            }),
            cx.on_blur(&focus, window, |app, _, cx| app.leave_shortcut_list(cx)),
            cx.on_blur(&field, window, |app, w, cx| app.stop_listening(w, cx)),
            cx.observe_window_activation(window, |app, w, cx| {
                if !w.is_window_active() {
                    app.leave_shortcuts(w, cx);
                }
            }),
        ];
        Self {
            query,
            focus,
            scroll: UniformListScrollHandle::new(),
            rows: vec![],
            titles: HashMap::new(),
            filtered: vec![],
            selected: 0,
            by_precedence: false,
            mode: Mode::Browse,
            draft: vec![],
            profile: None,
            notice: String::new(),
            _subscriptions: subscriptions,
        }
    }

    fn filter(&mut self, restore: Option<&str>, cx: &App) {
        let os = cx.platform_info().os;
        let mut filter = Filter::new(&self.query.read(cx).value(), &self.titles, os);
        let found = |filter: &Filter| {
            let rows = self.rows.iter().enumerate();
            rows.filter_map(|(i, row)| filter.fits(row, os).then_some(i))
                .collect::<Vec<_>>()
        };
        let mut rows = found(&filter);
        if rows.is_empty() && filter.without_condition() {
            rows = found(&filter);
        }
        if self.by_precedence {
            rows.sort_by_key(|&i| self.rows[i].rank);
        }
        self.filtered = rows;
        let index = restore
            .and_then(|id| {
                self.filtered
                    .iter()
                    .position(|&i| self.rows[i].id == id && !self.rows[i].removed)
            })
            .unwrap_or_default();
        self.select(index);
    }

    fn select(&mut self, index: usize) {
        self.selected = index.min(self.filtered.len().saturating_sub(1));
        if !self.filtered.is_empty() {
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        }
    }

    fn target(&self) -> Option<&Row> {
        self.filtered.get(self.selected).map(|&i| &self.rows[i])
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn records(&self) -> bool {
        !matches!(self.mode, Mode::Browse)
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn shown(&self) -> Vec<&str> {
        self.filtered.iter().map(|&i| &*self.rows[i].id).collect()
    }

    fn cancel(&mut self) {
        self.mode = Mode::Browse;
        self.draft.clear();
        if self.profile.is_some() {
            self.notice.clear();
        }
        self.select(self.selected);
    }

    fn stage(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        let os = cx.platform_info().os;
        self.notice.clear();
        match action {
            Action::Find => {
                window.focus(&self.query.focus_handle(cx), cx);
                self.query
                    .update(cx, |input, cx| input.select_all(window, cx));
            }
            Action::Select(index) => self.select(index),
            Action::Cancel => self.cancel(),
            Action::Record | Action::Add | Action::Remove | Action::Reset => {
                let row = self.target().context("Select a command first.")?;
                let profile = self
                    .profile
                    .as_ref()
                    .context("Correct keybindings.json and refresh first.")?;
                self.mode = match action {
                    Action::Reset => {
                        ensure!(
                            !profile.for_command(&row.id).is_empty(),
                            "No user shortcuts for this command."
                        );
                        Mode::Review(Edit::Reset)
                    }
                    Action::Remove => {
                        ensure!(!row.strokes.is_empty(), "This command has no shortcut.");
                        Mode::Review(Edit::Remove)
                    }
                    _ => {
                        ensure!(!row.removed, "Restore this binding before changing it.");
                        let add = matches!(action, Action::Add) && !row.strokes.is_empty();
                        self.draft.clear();
                        Mode::Capture { add }
                    }
                }
            }
            Action::Review => {
                let Mode::Capture { add } = self.mode else {
                    return Ok(());
                };
                ensure!(!self.draft.is_empty(), "Press a key combination first.");
                ensure!(
                    self.target().is_some_and(|r| r.strokes != self.draft),
                    "This is already the assigned shortcut."
                );
                let key = key_text(&self.draft, os);
                self.mode = Mode::Review(match add {
                    true => Edit::Add(key),
                    false => Edit::Assign(key),
                });
            }
            _ => {}
        }
        Ok(())
    }
}

impl Workbench {
    /// The key of each command, to write it in a text. Those of the user
    /// come first.
    pub(in crate::workbench) fn key_names(&self, os: OperatingSystem) -> HashMap<String, String> {
        let path = settings::profile().map(|path| path.join("keybindings.json"));
        let profile = path.and_then(Profile::read).ok();
        let mut names = HashMap::new();
        for row in catalog(self, profile.as_ref(), os) {
            if !row.removed && !row.strokes.is_empty() {
                let label = || key_label(&row.strokes, os);
                names
                    .entry(canonical(&row.id).to_owned())
                    .or_insert_with(label);
            }
        }
        names
    }

    fn shortcut_page(&mut self) -> Option<&mut Page> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Shortcuts(page) => Some(page.as_mut()),
            _ => None,
        })
    }

    /// The window of the page lost the keyboard.
    pub(in crate::workbench) fn leave_shortcuts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_listening(w, cx);
        self.leave_mode(|_| true, cx);
    }

    /// The list lost the keyboard.
    pub(in crate::workbench) fn leave_shortcut_list(&mut self, cx: &mut Context<Self>) {
        let on_list = |mode: &Mode| matches!(mode, Mode::Capture { .. } | Mode::Review(_));
        self.leave_mode(on_list, cx);
    }

    /// Something else has the keyboard, so keys mean something else.
    fn leave_mode(&mut self, fits: impl Fn(&Mode) -> bool, cx: &mut Context<Self>) {
        if let Some(page) = self.shortcut_page()
            && !matches!(page.mode, Mode::Browse)
            && fits(&page.mode)
        {
            page.cancel();
            cx.notify();
        }
    }

    pub(in crate::workbench) fn show_shortcuts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Shortcuts(_)))
            .unwrap_or_else(|| {
                self.tabs.push(Tab::Shortcuts(Box::new(Page::new(w, cx))));
                self.tabs.len() - 1
            });
        self.refresh_shortcuts(cx);
        self.activate(ix, w, cx);
        self.focus_editor(w, cx);
    }

    /// The shortcuts and commands of one extension.
    pub(in crate::workbench) fn show_shortcuts_of(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_shortcuts(&format!("@ext:{id}"), w, cx);
    }

    pub(in crate::workbench) fn search_shortcuts(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_shortcuts(w, cx);
        if let Some(page) = self.shortcut_page() {
            let query = page.query.clone();
            query.update(cx, |field, cx| field.set_value(text.to_owned(), w, cx));
            page.filter(None, cx);
        }
    }

    pub(in crate::workbench) fn refresh_shortcuts(&mut self, cx: &mut Context<Self>) {
        let result = self
            .profiles
            .file(profiles::Part::Keys)
            .and_then(Profile::read);
        let rows = catalog(self, result.as_ref().ok(), cx.platform_info().os);
        let titles = self.extensions.iter();
        let titles = titles.map(|ext| (ext.name.to_lowercase(), ext.id.to_lowercase()));
        let titles = titles.collect();
        let Some(page) = self.shortcut_page() else {
            return;
        };
        let previous = page.target().map(|r| r.id.clone());
        page.cancel();
        page.rows = rows;
        page.titles = titles;
        page.notice = result
            .as_ref()
            .err()
            .map(|e| format!("{e}. Open Keyboard Shortcuts (JSON) to correct it, then refresh."))
            .unwrap_or_default();
        page.profile = result.ok();
        page.filter(previous.as_deref(), cx);
        cx.notify();
    }

    fn save_shortcut(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let Some(Tab::Shortcuts(page)) = self.tabs.get(self.active) else {
            return Ok(());
        };
        let edit = match &page.mode {
            Mode::Review(edit) => edit.clone(),
            Mode::When(when) => Edit::When(when.text(cx)),
            _ => return Ok(()),
        };
        let row = page.target().context("Missing shortcut")?;
        let profile = page
            .profile
            .as_ref()
            .context("Cannot read keybindings.json")?;
        let os = cx.platform_info().os;
        ensure!(
            self.profiles.file(profiles::Part::Keys)? == profile.path
                && catalog(self, Some(profile), os) == page.rows,
            "Shortcut contributions changed. Cancel and refresh before editing."
        );
        let canonical =
            workspace::canonicalize(&profile.path).unwrap_or_else(|_| profile.path.clone());
        ensure!(
            !self
                .tabs
                .iter()
                .any(|tab| tab.dirty() && tab.path() == Some(&canonical)),
            "Save or revert your keybindings.json edits first."
        );
        ensure!(!self.changing_files(), "Wait for file changes to finish.");
        self.contributions.user = profile.save(row, &edit, os)?;
        self.contributions.pending = None;
        self.refresh_shortcuts(cx);
        if let Some(page) = self.shortcut_page()
            && page.profile.is_some()
        {
            page.notice = "Keyboard shortcuts updated.".into();
        }
        Ok(())
    }

    fn shortcut_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Shortcuts(_)))
        else {
            return;
        };
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        let Some(page) = self.shortcut_page() else {
            return;
        };
        let stays = matches!(
            action,
            Action::Find
                | Action::Json
                | Action::Accept
                | Action::Listen
                | Action::Search(_)
                | Action::Same
                | Action::Sort
        );
        if !stays {
            w.focus(&page.focus, cx);
        }
        let result = match action {
            Action::Apply => self.save_shortcut(cx),
            Action::Accept => {
                let result = self.save_shortcut(cx);
                if result.is_ok()
                    && let Some(page) = self.shortcut_page()
                {
                    w.focus(&page.focus, cx);
                }
                result
            }
            Action::When => self.edit_condition(w, cx),
            Action::Listen | Action::Search(_) | Action::Same | Action::Sort | Action::Copy(_) => {
                self.look_up_shortcuts(action, w, cx);
                Ok(())
            }
            Action::Refresh => {
                self.refresh_shortcuts(cx);
                Ok(())
            }
            Action::Json => {
                self.open_preference_file("keybindings", w, cx);
                Ok(())
            }
            _ => page.stage(action, w, cx),
        };
        if let Err(err) = result
            && let Some(page) = self.shortcut_page()
        {
            page.notice = format!("{err:#}");
        }
        cx.notify();
    }

    pub(in crate::workbench) fn shortcuts_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        if self.define_key(key, w, cx) {
            return true;
        }
        let Some(Tab::Shortcuts(page)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if page.has_when(w, cx) {
            return self.condition_key(key, w, cx);
        }
        let list = page.focus.is_focused(w);
        if !list
            && (!page.query.focus_handle(cx).is_focused(w) || page.query.read(cx).is_composing())
        {
            return false;
        }
        if !list && matches!(page.mode, Mode::Listen) {
            self.listen(key, w, cx);
            return true;
        }
        let name = key.key.as_str();
        let m = key.modifiers;
        let plain = !m.modified();
        let primary = m == gpui::Modifiers::secondary_key(cx);
        let action = if !matches!(page.mode, Mode::Browse) {
            if !list {
                return false;
            }
            if name == "escape" && plain {
                Action::Cancel
            } else if matches!(page.mode, Mode::Review(_)) {
                if primary && name == "enter" {
                    Action::Apply
                } else if plain
                    && name == "backspace"
                    && let Mode::Review(Edit::Assign(_) | Edit::Add(_)) = &page.mode
                {
                    page.again()
                } else {
                    return true;
                }
            } else if name == "enter" && plain {
                Action::Review
            } else {
                page.notice.clear();
                if plain && name == "backspace" {
                    page.draft.pop();
                } else if !key.is_modifier_key() {
                    if page.draft.len() == 2 {
                        page.notice =
                            "Two keys recorded. Press Enter to review or Backspace to undo.".into();
                    } else {
                        match recorded(key, page.draft.is_empty(), cx.platform_info().os) {
                            Ok(key) => page.draft.push(key),
                            Err(e) => page.notice = e.to_string(),
                        }
                    }
                }
                cx.notify();
                return true;
            }
        } else if list && matches!(name, "tab" | "escape") && plain {
            Action::Find
        } else if name == "f5" && plain {
            Action::Refresh
        } else if !list && plain && matches!(name, "up" | "down") {
            return false;
        } else if plain {
            let at = page.selected;
            match name {
                "tab" if !list => Action::Select(at),
                "down" => Action::Select(at + 1),
                "up" => Action::Select(at.saturating_sub(1)),
                "home" if list => Action::Select(0),
                "end" if list => Action::Select(usize::MAX),
                "pageup" if list => Action::Select(at.saturating_sub(10)),
                "pagedown" if list => Action::Select(at + 10),
                _ => return false,
            }
        } else {
            return false;
        };
        self.shortcut_action(action, w, cx);
        true
    }
}

#[cfg(test)]
mod tests;
