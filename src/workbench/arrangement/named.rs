//! Layouts of a window that have a name. Any window can switch to one.
use super::*;
use anyhow::Result;
use view_locations::{Shown, Side};

mod menu;
mod stored;

pub(in crate::workbench) use menu::Menu;
use menu::Task as Next;
use stored::{Layout, State, changed};

const ENABLED: &str = "workbench.namedLayouts.enabled";
pub(in crate::workbench) const SWITCH: &str = "workbench.action.switchLayout";
pub(in crate::workbench) const RESET: &str = "workbench.action.switchToDefaultLayout";
pub(in crate::workbench) const NEW: &str = "workbench.action.newLayout";
pub(in crate::workbench) const SAVE: &str = "workbench.action.saveLayout";
pub(in crate::workbench) const RENAME: &str = "workbench.action.renameLayout";
pub(in crate::workbench) const DELETE: &str = "workbench.action.deleteLayout";
/// The arrangement of a window that has no name.
const DEFAULT: &str = "default";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, SWITCH | RESET | NEW | SAVE | RENAME | DELETE)
}

/// What a window remembers.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    active: Option<String>,
    /// How the window was before it switched to a named layout.
    usual: State,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Default)]
pub(super) struct Named {
    memory: Memory,
    /// The active layout when this window switched to it or saved it.
    base: State,
    /// IDs and names, as they were read last.
    known: Vec<(String, String)>,
}

impl Named {
    fn name(&self, id: &str) -> String {
        let known = self.known.iter().find(|(other, _)| other == id);
        known.map_or("Default", |(_, name)| name).to_owned()
    }

    fn active(&self) -> &str {
        self.memory.active.as_deref().unwrap_or(DEFAULT)
    }
}

/// The keys of a bar.
fn part(side: Side) -> &'static str {
    match side {
        Side::Primary => "sideBar",
        Side::Secondary => "secondarySideBar",
        Side::Panel => "panel",
    }
}

fn size(state: &State, key: &str, low: f32, high: f32) -> Option<f32> {
    let size = state.get(key)?.as_f64().filter(|size| size.is_finite())?;
    Some((size as f32).clamp(low, high))
}

fn flag(state: &State, key: &str) -> Option<bool> {
    state.get(key)?.as_bool()
}

impl Workbench {
    pub(super) fn named_layouts_on(&self) -> bool {
        self.settings.get(ENABLED, "") == true
    }

    /// For key bindings and menus.
    pub(in crate::workbench) fn active_named_layout(&self) -> &str {
        self.arrangement.named.active()
    }

    pub(in crate::workbench) fn has_named_layouts(&self) -> bool {
        !self.arrangement.named.known.is_empty()
    }

    pub(in crate::workbench) fn named_layout_available(&self, id: &str) -> bool {
        self.named_layouts_on()
            && match id {
                RESET | SAVE => self.arrangement.named.memory.active.is_some(),
                RENAME | DELETE => self.has_named_layouts(),
                _ => true,
            }
    }

    pub(in crate::workbench) fn layout_memory(&self) -> Memory {
        self.arrangement.named.memory.clone()
    }

    fn arranged(&self) -> State {
        let before = self.zen.before;
        let usual = self.usual_parts();
        let mut state = State::new();
        let mut put = |key: String, value: Value| state.insert(key, value);
        let open = [
            before.map_or(usual.sidebar, |old| old.sidebar),
            before.map_or(self.secondary.visible, |old| old.secondary),
            before.map_or(usual.bottom, |old| old.bottom),
        ];
        for (side, open) in Side::ALL.into_iter().zip(open) {
            put(format!("{}.visible", part(side)), json!(open));
            if let Some(shown) = self.shown_in(side) {
                put(format!("{}.view", part(side)), json!(shown));
            }
        }
        put("sideBar.width".into(), json!(self.sidebar_width));
        put("secondarySideBar.width".into(), json!(self.secondary.width));
        put("panel.width".into(), json!(self.panel_placement.width));
        put("panel.height".into(), json!(self.bottom_height));
        put("panel.position".into(), json!(self.panel_position()));
        put("panel.maximized".into(), json!(self.panel_maximized()));
        put("hiddenViews".into(), json!(self.hidden_views()));
        let grid = json!({"stacked": self.groups.root_stacked(), "groups": self.groups.layout});
        put("editors".into(), grid);
        state
    }

    /// `start` is for a window that opens. It must not start a shell, and the
    /// extensions aren't there yet.
    fn arrange_as(&mut self, state: &State, start: bool, w: &mut Window, cx: &mut Context<Self>) {
        let news = changed(&self.arranged(), state);
        if news.is_empty() {
            return;
        }
        self.uncover_parts();
        self.resizing = None;
        if let Some(width) = size(&news, "sideBar.width", 120., 1200.) {
            self.sidebar_width = width;
        }
        if let Some(width) = size(&news, "secondarySideBar.width", 160., 1200.) {
            self.secondary.width = width;
        }
        if let Some(height) = size(&news, "panel.height", panel_position::MIN_HEIGHT, 8192.) {
            self.bottom_height = height;
        }
        if let Some(width) = size(&news, "panel.width", 0., 8192.) {
            self.panel_placement.width = width;
        }
        let position = news.get("panel.position").cloned();
        if let Some(position) = position.and_then(|key| serde_json::from_value(key).ok()) {
            self.panel_placement.position = Some(position);
        }
        self.panel_placement = self.panel_placement.validated();
        let views = news.get("hiddenViews").cloned();
        if let Some(views) = views.and_then(|views| serde_json::from_value(views).ok()) {
            self.hide_views(&views, cx);
        }
        for side in Side::ALL {
            self.arrange_bar(side, &news, start, w, cx);
        }
        if let Some(maximized) = flag(&news, "panel.maximized") {
            self.panel_placement.maximized = maximized && self.can_maximize();
        }
        // The setting is for a panel that opens in another way.
        self.arrangement.panel_open = Some(self.bottom_visible);
        if let Some(grid) = news.get("editors")
            && let Ok(layout) = serde_json::from_value::<groups::Layout>(grid["groups"].clone())
        {
            self.arrange_groups(layout, grid["stacked"] == true, w, cx);
        }
        self.load_views();
        self.sync_panels();
        self.sync_terminal_selection();
        self.focus_editor(w, cx);
        cx.notify();
    }

    fn arrange_bar(
        &mut self,
        side: Side,
        news: &State,
        start: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = flag(news, &format!("{}.visible", part(side)));
        let shown = news.get(&format!("{}.view", part(side))).cloned();
        let shown = shown.and_then(|value| serde_json::from_value::<Shown>(value).ok());
        let there = (shown.as_ref()).is_some_and(|shown| self.choose_shown(side, shown));
        let open = visible.unwrap_or_else(|| self.side_open(side));
        match side {
            Side::Primary => self.sidebar_visible = open,
            Side::Secondary => self.secondary.visible = open,
            Side::Panel => self.bottom_visible = open,
        }
        // A view that wasn't on the screen gets its content.
        if open && !start && self.trust.trusted && (there || visible.is_some()) {
            let shown = shown.filter(|_| there).or_else(|| self.shown_in(side));
            if let Some(shown) = shown {
                self.open_shown(&shown, w, cx);
            }
        }
    }

    /// Notice what other windows did to the layouts.
    fn read_layouts(&mut self) -> Result<stored::Stored> {
        let stored = settings::profile().and_then(|dir| stored::read(&dir))?;
        let named = &mut self.arrangement.named;
        named.known = stored.names();
        // Without its layout, the window stays as it is.
        let gone = |id: &String| !stored.layouts.contains_key(id);
        if named.memory.active.as_ref().is_some_and(gone) {
            named.memory = Memory::default();
        }
        Ok(stored)
    }

    pub(in crate::workbench) fn watch_named_layouts(w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(w, |app, w, _| {
            if w.is_window_active() && app.named_layouts_on() {
                // The next command tells about a broken file.
                let _ = app.read_layouts();
            }
        })
        .detach();
    }

    /// The window opens with the layout that it had.
    pub(in crate::workbench) fn recall_layout(
        &mut self,
        memory: Memory,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.arrangement.named.memory = memory;
        if !self.named_layouts_on() {
            return;
        }
        match self.read_layouts() {
            Ok(stored) => {
                let active = self.arrangement.named.memory.active.as_ref();
                if let Some(layout) = active.and_then(|id| stored.layouts.get(id)) {
                    self.arrange_as(&layout.state, true, w, cx);
                    self.arrangement.named.base = self.arranged();
                }
            }
            Err(error) => self.message("warn", format!("No named layouts. {error:#}"), cx),
        }
    }

    /// Put what changed in this window into the active layout.
    pub(in crate::workbench) fn keep_layout(&self) -> Result<()> {
        let named = &self.arrangement.named;
        let Some(id) = named.memory.active.as_ref() else {
            return Ok(());
        };
        let news = changed(&named.base, &self.arranged());
        if news.is_empty() || !self.named_layouts_on() {
            return Ok(());
        }
        stored::change(&settings::profile()?, |all| {
            if let Some(layout) = all.layouts.get_mut(id) {
                layout.state.extend(news);
            }
        })
    }

    fn leave_layout(&mut self) -> Result<()> {
        if self.arrangement.named.memory.active.is_none() {
            self.arrangement.named.memory.usual = self.arranged();
        }
        self.keep_layout()
    }

    /// A state that is there for a while doesn't belong to a layout.
    fn end_modes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.set_zen(false, w, cx);
        self.groups.set_maximized(false);
    }

    pub(in crate::workbench) fn named_layout_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.named_layouts_on() {
            return;
        }
        if let Err(error) = self.try_layout_command(id, w, cx) {
            self.message("error", format!("{error:#}"), cx);
        }
        cx.notify();
    }

    fn try_layout_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.read_layouts()?;
        if !self.named_layout_available(id) {
            return Ok(());
        }
        let named = &self.arrangement.named;
        let (known, active) = (named.known.clone(), named.active().to_owned());
        let menu = match id {
            RESET => return self.switch_layout(DEFAULT, w, cx),
            SAVE => {
                self.keep_layout()?;
                self.arrangement.named.base = self.arranged();
                let name = self.arrangement.named.name(&active);
                self.announce(format!("Saved layout {name}."), cx);
                return Ok(());
            }
            NEW => Menu::new_name(known),
            RENAME => Menu::list(Next::Rename, known, &active),
            DELETE => Menu::list(Next::Delete, known, &active),
            _ => Menu::list(Next::Switch, known, &active),
        };
        self.pick(Picker::Layouts(menu), w, cx);
        Ok(())
    }

    fn switch_layout(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if self.arrangement.named.active() == id {
            return Ok(());
        }
        self.end_modes(w, cx);
        self.leave_layout()?;
        let name = self.arrangement.named.name(id);
        let stored = self.read_layouts()?;
        let state = match stored.layouts.get(id) {
            Some(layout) => layout.state.clone(),
            None if id == DEFAULT => self.arrangement.named.memory.usual.clone(),
            None => anyhow::bail!("The layout {name} no longer exists."),
        };
        self.arrange_as(&state, false, w, cx);
        let named = &mut self.arrangement.named;
        match id {
            DEFAULT => named.memory = Memory::default(),
            _ => named.memory.active = Some(id.to_owned()),
        }
        self.arrangement.named.base = self.arranged();
        self.announce(format!("Switched to layout {name}."), cx);
        Ok(())
    }

    fn create_layout(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.end_modes(w, cx);
        self.leave_layout()?;
        let (id, state) = (crate::workbench::windows::window_id(), self.arranged());
        let layout = Layout {
            name: name.to_owned(),
            state: state.clone(),
        };
        stored::change(&settings::profile()?, |all| {
            all.layouts.insert(id.clone(), layout)
        })?;
        self.arrangement.named.memory.active = Some(id);
        self.arrangement.named.base = state;
        self.read_layouts()?;
        self.announce(format!("Created layout {name} and switched to it."), cx);
        Ok(())
    }

    fn rename_layout(&mut self, id: &str, name: &str, cx: &mut Context<Self>) -> Result<()> {
        let old = self.arrangement.named.name(id);
        if old == name {
            return Ok(());
        }
        let found = stored::change(&settings::profile()?, |all| {
            let layout = all.layouts.get_mut(id);
            layout.map(|layout| layout.name = name.to_owned()).is_some()
        })?;
        self.read_layouts()?;
        anyhow::ensure!(found, "The layout {old} no longer exists.");
        self.announce(format!("Renamed layout {old} to {name}."), cx);
        Ok(())
    }

    fn ask_delete_layout(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let named = &self.arrangement.named;
        let name = named.name(&id);
        let question = format!("Do you want to delete the layout {name}?");
        let detail = (named.active() == id)
            .then_some("It is the active layout, so the window switches to the default layout.");
        let level = PromptLevel::Warning;
        let answer = w.prompt(level, &question, detail, &["Delete", "Cancel"], cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if let Err(error) = app.delete_layout(&id, &name, w, cx) {
                    app.message("error", format!("{error:#}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_layout(
        &mut self,
        id: &str,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self.arrangement.named.active() == id {
            self.switch_layout(DEFAULT, w, cx)?;
        }
        stored::change(&settings::profile()?, |all| all.layouts.remove(id))?;
        self.read_layouts()?;
        self.announce(format!("Deleted layout {name}."), cx);
        Ok(())
    }

    /// Someone chose a row or typed a name.
    pub(in crate::workbench) fn submit_layout(
        &mut self,
        menu: Menu,
        row: Option<usize>,
        typed: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = typed.trim();
        let result = match menu {
            Menu::Name { of: None, .. } => self.create_layout(typed, w, cx),
            Menu::Name { of: Some(id), .. } => self.rename_layout(&id, typed, cx),
            Menu::List { task, mut rows, .. } => {
                let Some(row) = row.filter(|row| *row < rows.len()) else {
                    return;
                };
                let (id, name) = rows.swap_remove(row);
                match task {
                    Next::Switch => self.switch_layout(&id, w, cx),
                    Next::Delete => {
                        self.ask_delete_layout(id, w, cx);
                        Ok(())
                    }
                    Next::Rename => {
                        let menu = Menu::rename(id, self.arrangement.named.known.clone());
                        return self.pick_with_query(Picker::Layouts(menu), &name, w, cx);
                    }
                }
            }
        };
        if let Err(error) = result {
            self.message("error", format!("{error:#}"), cx);
        }
    }
}
