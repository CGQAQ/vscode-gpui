//! Where views are belongs to the profile, and what each bar shows to the
//! workspace. Never persist a provider handle, title or content.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

mod builtins;
pub(super) use builtins::Builtin;
use builtins::Builtins;
mod commands;
pub(super) use commands::PaneAction;
mod context;
mod guests;
mod inner;
pub(super) use inner::Inner;
mod moving;
pub(super) use moving::{
    FOCUSED, MOVE, MOVE_DOWN, MOVE_LEFT, MOVE_RIGHT, MOVE_UP, Menu, PANEL_TO_SECONDARY, RESET,
    RESET_FOCUSED, SECONDARY_TO_PANEL, Subject, To,
};
mod pins;
mod places;
use places::Places;
pub(super) use places::Spot;
mod shown;
pub(super) use shown::Shown;
mod stacks;
pub(super) use stacks::{LEAST_WIDTH, Stack};
use stacks::{Panes, Shape};
mod tabs;
use tabs::NATIVE;
#[cfg(feature = "smoke")]
pub(super) mod probe;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) enum Side {
    Primary,
    Secondary,
    Panel,
}

impl Side {
    pub const ALL: [Self; 3] = [Self::Primary, Self::Secondary, Self::Panel];

    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Side Bar",
            Self::Secondary => "Secondary Side Bar",
            Self::Panel => "Panel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    owner: String,
    id: String,
    tree: bool,
}

impl Key {
    fn new(view: &host::ViewContribution) -> Self {
        Self {
            owner: view.extension_id.to_ascii_lowercase(),
            id: view.view_id.clone(),
            tree: view.tree,
        }
    }
}

/// How earlier versions kept a view that was moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Placement {
    key: Key,
    side: Side,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Snapshot {
    #[serde(default)]
    native: Builtins,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    moved: Vec<Placement>,
    primary: Option<Key>,
    secondary: Option<Key>,
    secondary_open: bool,
    last: Option<Key>,
    /// The view of the panel, and whether the panel shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    panel: Option<Key>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    panel_open: bool,
    /// Closed views and their sizes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    shapes: BTreeMap<String, Shape>,
}

/// The container for the views of other computers.
pub(super) const REMOTE: &str = "workbench.view.remote";

/// The content of a view, by its position among the trees or pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Loaded {
    Tree(usize),
    Page(usize),
}

struct Record {
    view: host::ViewContribution,
    key: Key,
    original: Side,
}

#[derive(Default)]
pub(super) struct Locations {
    native: Builtins,
    places: Places,
    available: Vec<Record>,
    /// Views of Code itself that have nothing to show.
    idle: Vec<&'static str>,
    containers: Vec<host::ViewContainer>,
    /// Files of extensions, or nothing if one is still missing or unusable.
    pictures: HashMap<(PathBuf, String), Option<menus::TitleArt>>,
    // Remember a declared view when a when-clause hides it. Unlisted tree
    // providers retain their legacy primary position without a move command.
    declared: BTreeSet<String>,
    waiting: Option<Snapshot>,
    last: Option<Key>,
    pub batching: bool,
    /// The view that has the primary side bar. The secondary one keeps its own.
    pub primary: Option<String>,
    /// The view that the panel shows or comes back to, among its other tabs.
    pub panel: Option<String>,
    /// What the panel showed when it was drawn last.
    drawn: Vec<String>,
    shapes: BTreeMap<String, Shape>,
    /// What differs from the usual choice of views. It belongs to the profile.
    hidden: BTreeMap<String, bool>,
    /// The view that was last used in each place.
    recent: BTreeMap<String, String>,
    /// Views on their way, and whether they leave the keyboard alone.
    pub pending: BTreeMap<String, bool>,
    /// Views without a provider. They wait for one, or for the user.
    pub failed: BTreeSet<String>,
    pub panes: Panes,
}

impl Locations {
    pub fn load() -> Self {
        let dir = super::settings::profile();
        let places = dir.as_ref().ok().and_then(|dir| Places::load(dir).ok()?);
        let mut layout = Self {
            hidden: (dir.and_then(|dir| stacks::load(&dir))).unwrap_or_default(),
            places: places.unwrap_or_default(),
            ..Default::default()
        };
        layout.add_tabs();
        layout.add_inner();
        layout
    }
    fn record(&self, id: &str) -> Option<&Record> {
        self.available.iter().find(|record| record.key.id == id)
    }
    pub fn available(&self, id: &str) -> bool {
        self.record(id).is_some() || !self.declared.contains(id)
    }
    pub fn side(&self, id: &str) -> Side {
        match self.record(id) {
            Some(_) => self.container_side(&self.place(id)),
            None => Side::Primary,
        }
    }
    #[cfg(any(test, feature = "smoke"))]
    pub fn in_primary(&self, id: &str) -> bool {
        self.available(id) && self.side(id) == Side::Primary
    }
    pub fn contribution(&self, id: &str) -> Option<&host::ViewContribution> {
        Some(&self.record(id)?.view)
    }
    fn matching(&self, key: &Key, side: Side) -> bool {
        self.record(&key.id)
            .is_some_and(|record| record.key == *key && self.side(&key.id) == side)
    }
    /// The views of extensions in the order of `Side::ALL`.
    fn replace(&mut self, views: [Vec<host::ViewContribution>; 3]) {
        self.available.retain(|record| record.key.owner == NATIVE);
        let [primary, secondary, panel] = views;
        for (views, original) in [
            (secondary, Side::Secondary),
            (primary, Side::Primary),
            (panel, Side::Panel),
        ] {
            for view in views {
                let key = Key::new(&view);
                self.declared.insert(key.id.clone());
                self.available.push(Record {
                    view,
                    key,
                    original,
                });
            }
        }
    }
    pub fn promoted(&self) -> impl Iterator<Item = &host::ViewContribution> {
        self.available
            .iter()
            .filter(|v| v.original == Side::Secondary && self.side(&v.key.id) == Side::Primary)
            .map(|v| &v.view)
    }
    fn selected(&self, id: Option<&str>) -> Option<Key> {
        Some(self.record(id?)?.key.clone())
    }
}

impl Workbench {
    pub(super) fn loaded_view(&self, id: &str) -> Option<Loaded> {
        if let Some(ix) = self.trees.iter().position(|(tree, _)| tree.id == id) {
            return Some(Loaded::Tree(ix));
        }
        self.views
            .iter()
            .position(|v| v.view_id.as_deref() == Some(id))
            .map(Loaded::Page)
    }

    pub(super) fn note_view_focus(&mut self, side: Side) {
        let builtin = self.shown_builtin(side);
        let tab = (side == Side::Panel).then(|| self.bottom.view());
        let view = self.side_view(side).or(tab);
        self.view_locations.last = self.view_locations.selected(view);
        self.view_locations.native.last = builtin;
    }

    pub(super) fn visible_tree(&self, id: &str) -> Option<&host::Tree> {
        let (tree, _) = self.trees.iter().find(|(tree, _)| tree.id == id)?;
        self.on_screen(id).then_some(tree)
    }

    pub(super) fn snapshot_views(&self) -> Snapshot {
        let locations = &self.view_locations;
        // Native placement is usable before the host reports its catalog
        // and in windows launched with extensions disabled.
        let mut snapshot = Snapshot {
            native: locations.native.clone(),
            moved: Vec::new(),
            last: locations.last.clone(),
            shapes: locations.shapes.clone(),
            primary: locations.selected(self.side_view(Side::Primary)),
            secondary: locations.selected(self.secondary.selected.as_deref()),
            panel: locations.selected(self.side_view(Side::Panel)),
            panel_open: self.bottom == Bottom::Views
                && (self.zen.before).map_or(self.bottom_visible, |z| z.bottom),
            secondary_open: self
                .zen
                .before
                .map_or(self.secondary.visible, |z| z.secondary),
        };
        if let Some(waiting) = &locations.waiting {
            snapshot.primary = waiting.primary.clone();
            if snapshot.native.secondary.is_none() && waiting.secondary.is_some() {
                snapshot.secondary = waiting.secondary.clone();
                snapshot.secondary_open = waiting.secondary_open;
            }
            snapshot.panel = waiting.panel.clone();
            snapshot.panel_open = waiting.panel_open;
        }
        snapshot.native.primary = self
            .sidebar
            .builtin()
            .filter(|_| snapshot.primary.is_none());
        snapshot
    }

    pub(super) fn restore_views(&mut self, mut snapshot: Snapshot) {
        self.adopt_places(&mut snapshot);
        self.view_locations.settle_builtins(&mut snapshot.native);
        if snapshot.primary.is_some() {
            snapshot.native.primary = None;
        }
        if snapshot.secondary.is_some() {
            snapshot.native.secondary = None;
        }
        let preferred = snapshot
            .native
            .primary
            .map_or(self.sidebar, Builtin::sidebar);
        self.sidebar = self.view_locations.primary_or_fallback(preferred);
        if snapshot.panel.is_some() {
            snapshot.native.panel = None;
        }
        if snapshot.native.panel.is_some() {
            self.bottom = Bottom::Views;
            match &mut self.zen.before {
                Some(before) => before.bottom = snapshot.panel_open,
                None => self.bottom_visible = snapshot.panel_open,
            }
        }
        if snapshot.native.secondary.is_some() {
            self.secondary.selected = None;
            if let Some(before) = &mut self.zen.before {
                before.secondary = snapshot.secondary_open;
            } else {
                self.secondary.visible = snapshot.secondary_open;
            }
        }
        let mut before = std::mem::take(&mut self.view_locations);
        (before.available).retain(|record| record.key.owner == NATIVE);
        self.view_locations = Locations {
            native: snapshot.native.clone(),
            places: before.places,
            available: before.available,
            idle: before.idle,
            last: snapshot.last.clone(),
            shapes: snapshot.shapes.clone(),
            waiting: Some(snapshot),
            containers: before.containers,
            pictures: before.pictures,
            hidden: before.hidden,
            recent: before.recent,
            panes: before.panes,
            ..Default::default()
        };
        // The views of Code itself need not wait for the extensions.
        if let Some(mut saved) = self.view_locations.waiting.take() {
            let native = |key: &Key| key.owner == NATIVE;
            let early = Snapshot {
                primary: saved.primary.take_if(|key| native(key)),
                secondary: saved.secondary.take_if(|key| native(key)),
                panel: saved.panel.take_if(|key| native(key)),
                ..saved.clone()
            };
            self.view_locations.waiting = Some(saved);
            self.select_saved(early);
        }
        self.reveal_secondary_tab();
    }

    /// Never run arbitrary saved commands. Resolve against the active host's
    /// current declarations, owner, kind and visibility first.
    fn select_saved(&mut self, saved: Snapshot) {
        if let Some(key) = saved.primary
            && self.view_locations.matching(&key, Side::Primary)
        {
            // A closed bar asks for its views when it opens.
            if let Some(kind) = self.view_locations.within(&key.id) {
                // Earlier versions gave this view an icon of its own.
                self.view_locations.collapse(&key.id, false);
                self.sidebar = kind.sidebar();
            } else {
                self.sidebar = Sidebar::Views;
                self.view_locations.primary = Some(key.id);
            }
        }
        if let Some(key) = saved.secondary
            && self.view_locations.matching(&key, Side::Secondary)
        {
            self.secondary.selected = Some(key.id.clone());
            if let Some(before) = &mut self.zen.before {
                before.secondary = saved.secondary_open;
            } else {
                self.secondary.visible |= saved.secondary_open;
            }
        }
        if let Some(key) = saved.panel
            && self.view_locations.matching(&key, Side::Panel)
        {
            self.view_locations.panel = Some(key.id);
            // Someone may have opened another tab since.
            if !self.bottom_visible {
                self.bottom = Bottom::Views;
                match &mut self.zen.before {
                    Some(before) => before.bottom |= saved.panel_open,
                    None => self.bottom_visible = saved.panel_open,
                }
            }
        }
    }

    pub(super) fn publish_views(
        &mut self,
        views: [Vec<host::ViewContribution>; 3],
        declared: Vec<String>,
        containers: Vec<host::ViewContainer>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let empty = self.secondary.visible && self.shown_place(Side::Secondary).is_none();
        self.rearrange(
            |layout| {
                layout.declared.extend(declared);
                layout.containers = containers;
                layout.replace(views);
            },
            w,
            cx,
        );
        for record in &self.view_locations.available {
            self.view_locations.panes.add(&record.key.id, cx);
        }
        for kind in Builtin::ALL {
            self.view_locations.panes.add(kind.content(), cx);
        }
        self.load_pictures(cx);
        self.view_locations.batching = true;
        for glyph in self
            .view_locations
            .available
            .iter()
            .flat_map(|r| &r.view.actions)
            .filter_map(|action| action.icon)
        {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                self.secondary.icons.entry(glyph)
                && let Some(svg) = icons::codicon(glyph)
            {
                entry.insert(svg);
            }
        }
        if let Some(saved) = self.view_locations.waiting.take() {
            self.select_saved(saved);
            self.rearrange(|_| {}, w, cx);
        }
        if empty && let Some(view) = self.secondary.selected.clone() {
            let elsewhere = !self.parts.secondary.contains_focused(w, cx);
            self.show_view(&view, elsewhere, w, cx);
        }
        self.load_views();
        self.reveal_secondary_tab();
        self.view_locations.batching = false;
        self.sync_panels();
        cx.notify();
    }

    /// Pictures come from the folders of the extensions.
    fn load_pictures(&mut self, cx: &mut Context<Self>) {
        let layout = &self.view_locations;
        let views = layout.available.iter().map(|record| &record.view.art);
        let all = (layout.containers.iter().map(|container| &container.art)).chain(views);
        let files: Vec<_> = (all.flatten())
            .filter_map(|art| self.picture_file(art))
            .collect();
        for file in files {
            let pictures = &mut self.view_locations.pictures;
            if pictures.contains_key(&file) {
                continue;
            }
            pictures.insert(file.clone(), None);
            cx.spawn(async move |this, cx| {
                let (root, path) = file.clone();
                let load = cx.background_spawn(async move { file_icons::artwork(&root, &path) });
                let art = load.await;
                let _ = this.update(cx, |app, cx| {
                    app.view_locations.pictures.insert(file, art);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Many places change the tab of the panel or close it. The extensions
    /// hear about their views when the result is drawn.
    pub(super) fn sync_panel_views(&mut self) {
        let shown = self.open_views(Side::Panel);
        if shown != self.view_locations.drawn {
            self.view_locations.drawn = shown;
            self.load_views();
            self.sync_panels();
        }
    }

    pub(super) fn forget_view(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.view_locations.pending.remove(id);
        // The place of a view that the manifest names stays.
        if self.view_locations.record(id).is_some() {
            self.view_locations.failed.insert(id.to_owned());
            return;
        }
        if self.side_view(Side::Primary) == Some(id) {
            self.sidebar = self.view_locations.primary_or_fallback(Sidebar::Explorer);
        }
        if self.secondary.selected.as_deref() == Some(id) {
            self.secondary.selected = None;
            if self.secondary.visible {
                self.secondary.visible = false;
                if self.parts.secondary.contains_focused(w, cx) {
                    self.focus_editor(w, cx);
                }
            }
        }
    }
}
