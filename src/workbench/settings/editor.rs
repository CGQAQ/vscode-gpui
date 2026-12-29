use super::*;
use crate::workbench::{offers::Offers, page_searches::Field};
use filters::matches;
use gpui::{App, Keystroke, Modifiers, Subscription};
use gpui_kit::component::input::TextareaState;
use host::Preference;
use std::collections::HashSet;

#[derive(Clone)]
pub(in crate::workbench) enum Action {
    Filter,
    Clear,
    Select(usize),
    Scope(Scope),
    Language,
    Group(String),
    Contents,
    Category(String),
    Fold(String, bool),
    Modified,
    Json,
    Edit(usize),
    Reset(usize),
    Choice(usize),
    Member(collection::Command),
    Quick(usize, usize, String, Scope, String),
    /// Whether all profiles share the setting.
    Everywhere(String, bool),
    /// Show only what an administrator fixes.
    Managed,
    Visit(places::Visit),
    Cancel,
    Confirm,
}

pub(in crate::workbench) struct Draft {
    pub item: Preference,
    pub index: usize,
    pub reset: bool,
    pub collection: Option<collection::Collection>,
    expected: Option<Value>,
    project: workspace::Project,
    pub scope: Scope,
    pub language: String,
}

impl Draft {
    /// Whether Enter starts a new line.
    pub fn typing_lines(&self) -> bool {
        self.item.multiline && !self.reset && self.item.choices.is_empty()
    }
}

pub(in crate::workbench) struct Page {
    pub filter: Entity<InputState>,
    /// What the filter can be limited to, while that is typed.
    pub offers: Option<Offers>,
    pub input: Entity<InputState>,
    /// The field for a text with several lines.
    pub lines: Entity<TextareaState>,
    pub focus: FocusHandle,
    pub scope: Scope,
    pub language: String,
    pub groups: Vec<String>,
    pub rows: Vec<Preference>,
    pub selected: usize,
    pub scroll: UniformListScrollHandle,
    pub draft: Option<Draft>,
    pub notice: String,
    pub current_language: String,
    pub contents: Contents,
    pub contents_focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

pub(in crate::workbench) fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    }
}

pub(super) fn parsed(item: &Preference, raw: &str) -> Result<Value> {
    ensure!(
        raw.len() <= 16384,
        "Use Open Settings (JSON) for values longer than 16 KiB."
    );
    let value = match item.kind.as_str() {
        "string" => {
            checks::text(item, raw)?;
            json!(raw)
        }
        "number" | "integer" if item.nullable && raw.trim().is_empty() => Value::Null,
        "number" | "integer" => {
            let n = serde_json::from_str::<Value>(raw.trim())
                .ok()
                .filter(Value::is_number)
                .context("Enter a number.")?;
            checks::number(item, n.as_f64().context("Enter a finite number.")?)?;
            n
        }
        "boolean" => json!(raw.parse::<bool>().context("Choose On or Off.")?),
        _ => anyhow::bail!("Edit this value in JSON."),
    };
    ensure!(
        item.choices.is_empty() || item.choices.iter().any(|v| collection::same(v, &value)),
        "Choose a listed value."
    );
    Ok(value)
}

/// How many settings a page has.
const PAGE: usize = 5;

fn language(query: &str) -> Result<String> {
    let mut lang = String::new();
    for id in query
        .split_whitespace()
        .filter_map(|word| word.strip_prefix("@lang:"))
    {
        ensure!(
            lang.is_empty(),
            "Use one language filter. To combine languages, use @lang:[rust][go]."
        );
        lang = language::filter(id)?;
    }
    Ok(lang)
}

fn group_query(query: &str, group: &str) -> String {
    let mut terms = query
        .split_whitespace()
        .filter(|word| !word.starts_with("@lang:"))
        .collect::<Vec<_>>();
    let filter = format!("@lang:{group}");
    terms.push(&filter);
    terms.join(" ")
}

/// Whether a search in lowercase asks for a setting, or for all like it.
fn is_wanted(item: &Preference, query: &str) -> bool {
    !filters::tagged(item, "advanced")
        || (query.split_whitespace()).any(|word| ["@tag:advanced", "@haspolicy"].contains(&word))
        || query.contains(&item.key.to_lowercase())
}

impl Page {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(w, cx).placeholder(
                "Search settings   @lang:rust   @lang:[rust][go]   @modified   @ext:publisher.name",
            )
        });
        let input = cx.new(|cx| InputState::new(w, cx));
        let lines = cx.new(|cx| TextareaState::new(w, cx).auto_grow(3, 12));
        // Provider suggestions and filter buttons set the value programmatically.
        // Those changes notify observers but do not emit InputEvent::Change.
        let mut previous = SharedString::default();
        cx.observe(&filter, move |app, field, cx| {
            let value = field.read(cx).value();
            if value != previous
                && let Some(Tab::Settings(page)) =
                    app.tabs.iter_mut().find(|t| matches!(t, Tab::Settings(_)))
                && page.filter == field
            {
                page.contents.restart(!value.trim().is_empty());
                previous = value;
                page.select(0);
                page.notice.clear();
                app.refresh_preferences(cx);
                app.note_search(Field::Settings, previous.to_string(), cx);
                cx.notify();
            }
        })
        .detach();
        let typed = cx.subscribe(&filter, |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                app.offer_filters(false, cx);
            }
        });
        let left = cx.on_blur(&filter.focus_handle(cx), w, |app, _, cx| {
            for tab in &mut app.tabs {
                if let Tab::Settings(page) = tab {
                    page.offers = None;
                }
            }
            cx.notify();
        });
        Self {
            filter,
            offers: None,
            input,
            lines,
            scope: Scope::User,
            focus: cx.focus_handle().tab_stop(true),
            language: String::new(),
            groups: vec![],
            rows: vec![],
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            draft: None,
            notice: String::new(),
            current_language: String::new(),
            contents: Contents::new(),
            contents_focus: cx.focus_handle().tab_stop(true),
            _subscriptions: [typed, left],
        }
    }

    pub fn members(&self) -> Vec<&str> {
        language::members(&self.language)
    }

    pub fn focus_target(&self, cx: &App) -> FocusHandle {
        match &self.draft {
            Some(draft) if draft.collection.as_ref().is_some_and(|c| !c.typing()) => {
                self.focus.clone()
            }
            Some(draft) if draft.typing_lines() => self.lines.focus_handle(cx),
            Some(draft) if !draft.reset && draft.item.choices.is_empty() => {
                self.input.focus_handle(cx)
            }
            Some(_) => self.focus.clone(),
            None => self.filter.focus_handle(cx),
        }
    }

    pub fn input_focused(&self, w: &Window, cx: &App) -> bool {
        self.filter.focus_handle(cx).is_focused(w)
            || self.input.focus_handle(cx).is_focused(w)
            || self.lines.focus_handle(cx).is_focused(w)
    }

    /// The profiles can share this setting.
    pub fn shares(&self, app: &Workbench, item: &Preference) -> bool {
        self.scope == Scope::User && self.language.is_empty() && app.setting_per_profile(item)
    }

    /// Whether a setting has a row now.
    fn supports(&self, item: &Preference, settings: &Settings) -> bool {
        self.scope.supports(item, &self.language) && self.scope.counts(settings, item)
    }

    fn select(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
        if !self.rows.is_empty() {
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        }
    }

    /// The user settings are other files now.
    pub(super) fn forget_user_draft(&mut self) {
        let user = |draft: &Draft| draft.scope == Scope::User;
        if self.draft.as_ref().is_some_and(user) {
            self.draft = None;
            self.notice = "Editing stopped, because the window has another profile now.".into();
        }
    }

    fn move_scope(&self, project: &workspace::Project, forward: bool) -> Scope {
        let scopes = Scope::available(project);
        let index = scopes
            .iter()
            .position(|s| s == &self.scope)
            .unwrap_or_default();
        scopes[(index + if forward { 1 } else { scopes.len() - 1 }) % scopes.len()].clone()
    }
}

impl Workbench {
    pub(in crate::workbench) fn forget_setting_drafts(&mut self, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            if let Tab::Settings(page) = tab {
                page.forget_user_draft();
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn set_contributed_preferences(
        &mut self,
        mut items: Vec<Preference>,
        cx: &mut Context<Self>,
    ) {
        let mut seen: HashSet<String> = view::preferences::native().map(|p| p.key).collect();
        items.retain(|p| !p.owner.is_empty() && seen.insert(p.key.clone()));
        items.sort_by_cached_key(|p| (p.owner.to_lowercase(), p.key.to_lowercase()));
        self.preferences = items;
        self.outdate_defaults();
        // An extension can bring settings of the whole application.
        if self.profiles.has_own(Part::Settings) {
            self.reload_settings(cx);
        }
        self.refresh_preferences(cx);
    }

    pub(in crate::workbench) fn refresh_preferences(&mut self, cx: &App) {
        let Some(Tab::Settings(page)) =
            self.tabs.iter_mut().find(|t| matches!(t, Tab::Settings(_)))
        else {
            return;
        };
        if !Scope::available(&self.workspace.project).contains(&page.scope) {
            page.scope = Scope::User;
            page.notice = "The workspace folders changed. Reviewing user settings.".into();
        }
        let filter = page.filter.read(cx).value();
        let query = filter.to_lowercase();
        let layer = page.scope.layer(&self.settings);
        page.groups = layer
            .into_iter()
            .flat_map(language::groups)
            .take(32)
            .collect();
        let language = match language(&filter).and_then(|lang| language::target(&lang, layer)) {
            Ok(language) => language,
            Err(e) => {
                page.rows.clear();
                page.contents.entries.clear();
                page.language.clear();
                page.notice = e.to_string();
                return;
            }
        };
        page.language = language;
        let advanced = self.settings.get(files::ADVANCED, "") == true;
        page.rows = view::preferences::native()
            .chain(self.preferences.iter().cloned())
            .filter(|p| {
                (advanced || is_wanted(p, &query)) && page.supports(p, &self.settings) && {
                    let managed = self.settings.policies.get(&p.key).is_some();
                    let slot = page.scope.slot(&self.settings, &p.key, &page.language);
                    matches(p, &query, slot.is_some() && !managed, managed)
                }
            })
            .collect();
        let search = relevance::text(&query);
        let behavior = self.settings.get(toc::BEHAVIOR, "");
        let project = &self.workspace.project;
        if !search.is_empty() {
            let value = |item: &Preference| {
                let found = (page.scope).effective(&self.settings, item, &page.language, project);
                found.0.clone()
            };
            toc::sort(&mut page.rows, "");
            relevance::sort(&mut page.rows, &search, value);
        }
        let searching = !query.trim().is_empty();
        (page.contents).apply(&mut page.rows, searching, !search.is_empty(), behavior);
        page.selected = page.selected.min(page.rows.len().saturating_sub(1));
    }

    fn commit_preference(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some((scope, key)) = self.tabs.get(self.active).and_then(|tab| match tab {
            Tab::Settings(page) => {
                (page.draft.as_ref()).map(|draft| (draft.scope.clone(), draft.item.key.clone()))
            }
            _ => None,
        }) else {
            return Ok(());
        };
        self.require_free(&key)?;
        // Revalidate trust and target paths before reading any inherited values.
        let path = scope.file(self, &key, cx)?;
        let files = self.user_files()?;
        let dirty = |path: &Path| {
            let target = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
            self.tabs
                .iter()
                .any(|t| t.path() == Some(&target) && t.dirty())
        };
        ensure!(
            !self.changing_files() && !dirty(&path),
            "Save or revert your edits to the settings file first."
        );
        let Some(Tab::Settings(page)) = self.tabs.get(self.active) else {
            return Ok(());
        };
        let Some(draft) = &page.draft else {
            return Ok(());
        };
        let item = &draft.item;
        ensure!(
            draft.project == self.workspace.project
                && draft.scope == page.scope
                && draft.language == page.language,
            "The settings target changed. Cancel and select it again."
        );
        ensure!(
            page.rows.contains(item) && draft.scope.supports(item, &draft.language),
            "Setting changed. Cancel and review it again."
        );
        let value = if draft.reset {
            None
        } else if let Some(list) = &draft.collection {
            let live = Settings {
                defaults: self.settings.defaults.clone(),
                ..scope.current(&draft.project, &files, dirty)?
            };
            list.finish(item, &live, &draft.scope, &draft.language, &draft.project)?
        } else if !item.choices.is_empty() {
            let choice = item.choices.get(draft.index).context("Choose a value.")?;
            if item.owner.is_empty() {
                Some(choice.clone())
            } else {
                Some(parsed(item, &text(choice))?)
            }
        } else {
            let typed = match draft.typing_lines() {
                true => page.lines.read(cx).value(),
                false => page.input.read(cx).value(),
            };
            Some(parsed(item, &typed)?)
        };
        let language = draft.language.clone();
        let expected = draft.expected.clone();
        ensure!(
            scope.layer(&self.settings).is_some(),
            "Settings target unavailable."
        );
        let saved = scope == Scope::Workspace && self.workspace.project.file.is_some();
        let snapshot = scope.save(
            &path,
            saved,
            &language,
            &key,
            expected.as_ref(),
            value.as_ref(),
        )?;
        match &scope {
            Scope::User => self.saved_user(snapshot)?,
            Scope::There => self.settings.take_there(snapshot),
            Scope::Workspace => self.settings.workspace = snapshot,
            Scope::Folder(root) => {
                self.settings
                    .folders
                    .iter_mut()
                    .find(|(p, _)| p == root)
                    .unwrap()
                    .1 = snapshot
            }
        }
        if let Tab::Settings(page) = &mut self.tabs[self.active] {
            page.draft = None;
            page.notice = format!("{key} {}.", if value.is_some() { "saved" } else { "reset" });
            w.focus(&page.focus, cx);
        }
        self.apply_settings(cx);
        Ok(())
    }

    fn preference_action_inner(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(ix) = self.tabs.iter().position(|t| matches!(t, Tab::Settings(_))) else {
            return Ok(());
        };
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        let Tab::Settings(page) = &mut self.tabs[ix] else {
            return Ok(());
        };
        page.notice.clear();
        match action {
            Action::Filter => {
                w.focus(&page.filter.focus_handle(cx), cx);
                page.filter.update(cx, |s, cx| s.select_all(w, cx));
            }
            Action::Clear => {
                w.focus(&page.filter.focus_handle(cx), cx);
                page.filter.update(cx, |s, cx| s.set_value("", w, cx));
            }
            Action::Select(index) => {
                page.select(index);
                w.focus(&page.focus, cx);
            }
            Action::Scope(target) => {
                page.scope = target;
                page.select(0);
                w.focus(&page.focus, cx);
                self.refresh_preferences(cx);
            }
            Action::Contents => w.focus(&page.contents_focus, cx),
            Action::Category(id) => {
                page.contents.category = id;
                page.contents.reveal();
                w.focus(&page.contents_focus, cx);
                self.refresh_preferences(cx);
                if let Tab::Settings(page) = &mut self.tabs[ix] {
                    page.select(0);
                }
            }
            Action::Fold(id, open) => {
                page.contents.fold(&id, open);
                w.focus(&page.contents_focus, cx);
                self.refresh_preferences(cx);
            }
            Action::Group(group) => {
                let query = group_query(&page.filter.read(cx).value(), &group);
                page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
                w.focus(&page.filter.focus_handle(cx), cx);
            }
            Action::Language | Action::Modified => {
                let prefix = if matches!(action, Action::Language) {
                    "@lang:"
                } else {
                    "@modified"
                };
                let query = page.filter.read(cx).value();
                let mut words = query
                    .split_whitespace()
                    .filter(|s| !s.starts_with(prefix))
                    .collect::<Vec<_>>();
                let language = format!("@lang:{}", page.current_language);
                if words.len() == query.split_whitespace().count() {
                    words.push(if prefix == "@lang:" {
                        &language
                    } else {
                        prefix
                    });
                }
                let next = words.join(" ");
                page.filter.update(cx, |s, cx| s.set_value(next, w, cx));
                w.focus(&page.filter.focus_handle(cx), cx);
            }
            Action::Json => self.open_page_json(None, w, cx)?,
            Action::Edit(index) | Action::Reset(index) => {
                let item = page
                    .rows
                    .get(index)
                    .context("Select a setting first.")?
                    .clone();
                if self.settings.policies.get(&item.key).is_some() {
                    page.select(index);
                    page.notice = managed::TIP.into();
                    return Ok(());
                }
                let expected = page
                    .scope
                    .slot(&self.settings, &item.key, &page.language)
                    .cloned();
                let reset = matches!(action, Action::Reset(_));
                ensure!(
                    !reset || expected.is_some(),
                    "This value is inherited. Reset it at its source."
                );
                let value = expected.as_ref().unwrap_or_else(|| {
                    page.scope
                        .effective(
                            &self.settings,
                            &item,
                            &page.language,
                            &self.workspace.project,
                        )
                        .0
                });
                if !reset
                    && item.key == "files.encoding"
                    && matches!(page.scope, Scope::User | Scope::Workspace)
                {
                    let picker = Picker::Encoding(encoding::Menu::setting(
                        page.scope == Scope::Workspace,
                        value.as_str().unwrap_or("utf8"),
                    ));
                    self.pick(picker, w, cx);
                    return Ok(());
                }
                if !reset
                    && page.scope == Scope::User
                    && let Some((key, _)) = color_themes::setting(&item.key)
                {
                    self.pick_theme(Some(key).filter(|key| *key != color_themes::THEME), w, cx);
                    return Ok(());
                }
                if !reset
                    && page.scope == Scope::User
                    && let Some(command) = others::picker(&item.key)
                {
                    self.command(&Cmd(command), w, cx);
                    return Ok(());
                }
                if !reset && item.kind == "terminal-profile" {
                    self.choose_shell_profile(true, w, cx);
                    return Ok(());
                }
                if !reset && item.kind == "json" {
                    return self.open_page_json(Some(&item.key), w, cx);
                }
                let collection = if !reset && item.collection.is_some() {
                    let Ok(collection) = collection::Collection::new(
                        &item,
                        &self.settings,
                        &page.scope,
                        &page.language,
                        &self.workspace.project,
                    ) else {
                        return self.open_page_json(Some(&item.key), w, cx);
                    };
                    Some(collection)
                } else {
                    None
                };
                let current = if !reset && collection.is_none() && item.choices.is_empty() {
                    if value.is_array() || value.is_object() {
                        return self.open_page_json(Some(&item.key), w, cx);
                    }
                    Some(text(value))
                } else {
                    None
                };
                let choice = item
                    .choices
                    .iter()
                    .position(|v| collection::same(v, value))
                    .unwrap_or_default();
                page.select(index);
                if let Some(current) = current {
                    ensure!(
                        (item.multiline || !current.contains(['\n', '\r']))
                            && current.len() <= 16384,
                        "Edit multiline or long values in JSON."
                    );
                    if item.multiline {
                        page.lines.update(cx, |s, cx| {
                            s.set_value(current, w, cx);
                            s.select_all(w, cx);
                        });
                        w.focus(&page.lines.focus_handle(cx), cx);
                    } else {
                        page.input.update(cx, |s, cx| {
                            s.set_value(current, w, cx);
                            s.select_all(w, cx);
                        });
                        w.focus(&page.input.focus_handle(cx), cx);
                    }
                } else {
                    w.focus(&page.focus, cx);
                }
                page.draft = Some(Draft {
                    item,
                    index: choice,
                    reset,
                    collection,
                    expected,
                    scope: page.scope.clone(),
                    language: page.language.clone(),
                    project: self.workspace.project.clone(),
                });
            }
            Action::Member(command) => {
                let draft = page.draft.as_mut().context("Select a setting.")?;
                ensure!(
                    page.rows.contains(&draft.item),
                    "Setting changed. Cancel and review it again."
                );
                let list = draft
                    .collection
                    .as_mut()
                    .context("Select a list or object.")?;
                list.act(&draft.item, command, &page.input.read(cx).value())?;
                if list.typing() {
                    let initial = list.field.as_ref().unwrap().initial.clone();
                    page.input.update(cx, |s, cx| {
                        s.set_value(initial, w, cx);
                        s.select_all(w, cx);
                    });
                }
                w.focus(&page.focus_target(cx), cx);
            }
            Action::Choice(index) => {
                if let Some(draft) = &mut page.draft {
                    draft.index = index;
                    w.focus(&page.focus, cx);
                }
            }
            Action::Quick(row, index, key, scope, language) => {
                ensure!(
                    page.scope == scope
                        && page.language == language
                        && page.rows.get(row).is_some_and(|p| p.key == key),
                    "The list changed. Select the setting again."
                );
                self.preference_action_inner(Action::Edit(row), w, cx)?;
                self.preference_action_inner(Action::Choice(index), w, cx)?;
                self.commit_preference(w, cx)?;
            }
            Action::Managed => {
                page.filter
                    .update(cx, |s, cx| s.set_value(managed::FILTER, w, cx));
                w.focus(&page.filter.focus_handle(cx), cx);
            }
            Action::Visit(places::Visit(key, place)) => {
                if let Some(scope) = place.scope {
                    page.scope = scope;
                }
                let query = places::query(&page.filter.read(cx).value(), &key, &place.language);
                page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
                page.select(0);
                w.focus(&page.focus, cx);
                self.refresh_preferences(cx);
            }
            Action::Everywhere(key, on) => {
                ensure!(page.draft.is_none(), "Save or cancel this setting first.");
                self.apply_everywhere(&key, on, cx)?;
            }
            Action::Confirm => self.commit_preference(w, cx)?,
            Action::Cancel => {
                page.draft = None;
                page.select(page.selected);
                w.focus(&page.focus, cx);
            }
        }
        Ok(())
    }

    pub(in crate::workbench) fn preference_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = self.preference_action_inner(action, w, cx)
            && let Some(Tab::Settings(page)) = self.tabs.get_mut(self.active)
        {
            page.notice = format!("{e:#}");
        }
        cx.notify();
    }

    pub(in crate::workbench) fn preferences_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        if self.setting_filter_key(key, w, cx) {
            return true;
        }
        let Some(Tab::Settings(page)) = self.tabs.get(self.active) else {
            return false;
        };
        let list = page.focus.is_focused(w);
        let contents = page.draft.is_none() && page.contents_focus.is_focused(w);
        if !list && !contents && !page.input_focused(w, cx) {
            return false;
        }
        let m = key.modifiers;
        let name = key.key.as_str();
        let plain = !m.modified();
        let action = if let Some(draft) = &page.draft {
            if page.input.read(cx).is_composing() || page.lines.read(cx).is_composing() {
                return false;
            }
            if !page.rows.contains(&draft.item) {
                if plain && matches!(name, "enter" | "escape") {
                    Action::Cancel
                } else {
                    return false;
                }
            } else if let Some(collection) = &draft.collection {
                use collection::{Command as C, PAGE};
                if name == "enter"
                    && m == Modifiers::secondary_key(cx)
                    && collection.field.is_none()
                {
                    Action::Confirm
                } else if !plain {
                    return false;
                } else if let Some(field) = &collection.field {
                    let count = field.schema.choices.len();
                    Action::Member(match name {
                        "escape" => C::Back,
                        "enter" => C::Apply,
                        "left" | "up" if count > 0 => C::Choice((field.choice + count - 1) % count),
                        "down" | "right" | "space" if count > 0 => {
                            C::Choice((field.choice + 1) % count)
                        }
                        _ => return false,
                    })
                } else if name == "escape" {
                    Action::Cancel
                } else {
                    let i = collection.selected;
                    Action::Member(match name {
                        "up" => C::Select(i.saturating_sub(1)),
                        "down" => C::Select(i + 1),
                        "home" => C::Select(0),
                        "end" => C::Select(usize::MAX),
                        "pageup" => C::Select(i.saturating_sub(PAGE)),
                        "pagedown" => C::Select(i + PAGE),
                        "enter" if collection.rows(&draft.item).0.is_empty() => C::Add,
                        "enter" => C::Edit(i),
                        "delete" | "backspace" => C::Remove(i),
                        "a" => C::Add,
                        _ => return false,
                    })
                }
            } else if plain && name == "escape" {
                Action::Cancel
            } else if name == "enter"
                && (plain && !draft.typing_lines() || m == Modifiers::secondary_key(cx))
            {
                Action::Confirm
            } else if list && plain && !draft.reset && !draft.item.choices.is_empty() {
                let count = draft.item.choices.len();
                match name {
                    "left" | "up" => Action::Choice((draft.index + count - 1) % count),
                    "down" | "right" | "space" => Action::Choice((draft.index + 1) % count),
                    _ => return false,
                }
            } else {
                return false;
            }
        } else if page.filter.read(cx).is_composing() {
            return false;
        } else if list && plain && name == "tab" {
            Action::Filter
        } else if contents && plain {
            match name {
                "tab" => Action::Select(page.selected),
                _ => match page.contents.action(name) {
                    Some(action) => action,
                    None => return false,
                },
            }
        } else if m == Modifiers::alt() && name == "l" {
            Action::Language
        } else if m == Modifiers::alt() && name == "m" {
            Action::Modified
        } else if m == Modifiers::alt() && matches!(name, "left" | "right") {
            Action::Scope(page.move_scope(&self.workspace.project, name == "right"))
        } else if plain {
            let at = page.selected;
            match name {
                "tab" if !list => Action::Select(at),
                "down" if list => Action::Select(at + 1),
                // Above the first one is the search.
                "up" if list && at > 0 => Action::Select(at - 1),
                "pagedown" if list => Action::Select(at + PAGE),
                "pageup" if list => Action::Select(at.saturating_sub(PAGE)),
                "home" if list => Action::Select(0),
                "end" if list => Action::Select(usize::MAX),
                "delete" | "backspace" if list => Action::Reset(at),
                _ => return false,
            }
        } else {
            return false;
        };
        self.preference_action(action, w, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_editor_validates_typed_bounds_and_choices() {
        let mut item = Preference {
            kind: "integer".into(),
            minimum: Some(1.),
            maximum: Some(10.),
            ..Default::default()
        };
        assert_eq!(parsed(&item, "3").unwrap(), 3);
        for invalid in ["0", "11", "1.2", "NaN", "null", "[3]"] {
            assert!(parsed(&item, invalid).is_err());
        }
        item.kind = "number".into();
        assert_eq!(parsed(&item, "1.25").unwrap(), 1.25);
        item.kind = "string".into();
        item.max_length = Some(2.);
        assert_eq!(parsed(&item, "🦀").unwrap(), "🦀");
        assert!(parsed(&item, "🦀x").is_err());
        item.choices = vec![json!("px"), json!("em")];
        assert_eq!(parsed(&item, "px").unwrap(), "px");
        assert!(parsed(&item, "pt").is_err());
        item.kind = "boolean".into();
        item.choices.clear();
        assert_eq!(parsed(&item, "false").unwrap(), false);
        item.kind = "json".into();
        assert!(parsed(&item, "{}").is_err());
    }

    #[test]
    fn language_search_and_contribution_filters_are_exact() {
        let matches = |item: &_, query: &str, modified: bool| matches(item, query, modified, false);
        let setting = Preference {
            owner: "fixture.setting-ui".into(),
            key: "fixtureUi.width".into(),
            help: "Size of the ruler".into(),
            ..Default::default()
        };
        assert!(matches(
            &setting,
            "@ext:fixture.setting-ui @modified @lang:rust",
            true
        ));
        assert!(!matches(&setting, "@modified", false));
        assert!(matches(&setting, "@id:fixtureui.width", false));
        assert!(!matches(&setting, "@ext:fixture", true));
        assert!(!matches(&setting, "@tag:accessibility", true));
        let old = Preference {
            deprecated: true,
            ..setting.clone()
        };
        assert!(matches(&old, "ruler", true));
        assert!(!matches(&old, "ruler", false));
        let tagged = Preference {
            tags: vec!["accessibility".into()],
            ..setting
        };
        assert!(matches(&tagged, "@tag:accessibility", false));
        let advanced = Preference {
            tags: vec!["advanced".into()],
            key: "fixtureUi.depth".into(),
            ..tagged.clone()
        };
        assert!(is_wanted(&tagged, "ruler") && !is_wanted(&advanced, "ruler"));
        for query in [
            "ruler @tag:advanced",
            "@haspolicy",
            "@id:fixtureui.depth",
            "fixtureui.depth",
        ] {
            assert!(is_wanted(&advanced, query), "{query}");
        }
        let expert = "editor.suggest.reopenOnDelete";
        assert!(view::preferences::native().any(|p| p.key == expert && !is_wanted(&p, "")));
        assert_eq!(language("@lang:c++ width").unwrap(), "c++");
        assert!(language("@lang:rust][go").is_err());
        assert!(language("@lang:rust @lang:go").is_err());
    }

    #[test]
    fn group_filter_keeps_other_terms_and_rejects_invalid_or_duplicate_ids() {
        let query = group_query("@modified @lang:go @id:fixtureUi.width", "[rust][go]");
        assert_eq!(query, "@modified @id:fixtureUi.width @lang:[rust][go]");
        assert_eq!(language(&query).unwrap(), "[rust][go]");
        assert_eq!(language("@lang:[c++][c#]").unwrap(), "[c++][c#]");
        assert_eq!(language("@lang:[go]").unwrap(), "go");
        let settings = json!({"[rust]":{}, "[rust][go]":{}, "a":{}, "[bad][]":{}, "[c++][c#]":{}});
        assert_eq!(
            language::groups(&settings).collect::<Vec<_>>(),
            ["[rust][go]", "[c++][c#]"]
        );
        for invalid in [
            "",
            "[rust][go",
            "[rust]go",
            "[]",
            "[rust][rust]",
            "rust,go",
            "[x][ y]",
            "[rust][go].x",
        ] {
            assert!(language(&format!("@lang:{invalid}")).is_err(), "{invalid}");
        }
    }
}
