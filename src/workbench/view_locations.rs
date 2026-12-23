//! Native and extension view placement belongs to the workspace, independently of the
//! current extension host. Never persist a provider handle, title or content.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod builtins;
pub(super) use builtins::Builtin;
use builtins::Builtins;
mod commands;
pub(super) use commands::{Choice, FOCUSED, MOVE, Menu, RESET};
#[cfg(feature = "smoke")]
pub(super) mod probe;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(super) enum Side {
    Primary,
    Secondary,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Primary => Self::Secondary,
            Self::Secondary => Self::Primary,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary Side Bar",
            Self::Secondary => "Secondary Side Bar",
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Placement {
    key: Key,
    side: Side,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Snapshot {
    #[serde(default)]
    native: Builtins,
    moved: Vec<Placement>,
    primary: Option<Key>,
    secondary: Option<Key>,
    secondary_open: bool,
    last: Option<Key>,
}

struct Record {
    view: host::ViewContribution,
    key: Key,
    original: Side,
}

#[derive(Default)]
pub(super) struct Locations {
    native: Builtins,
    moved: Vec<Placement>,
    available: Vec<Record>,
    // Remember a declared view when a when-clause hides it. Unlisted tree
    // providers retain their legacy primary position without a move command.
    declared: BTreeSet<String>,
    waiting: Option<Snapshot>,
    last: Option<Key>,
    pub batching: bool,
    // A hidden primary selection does not activate its provider until shown.
    pub deferred_primary: Option<String>,
    pub opening_primary: Option<String>,
    pub pending: BTreeMap<String, bool>,
}

impl Locations {
    fn record(&self, id: &str) -> Option<&Record> {
        self.available.iter().find(|record| record.key.id == id)
    }
    fn current(&self, record: &Record) -> Side {
        self.moved
            .iter()
            .find(|p| p.key == record.key)
            .map_or(record.original, |p| p.side)
    }
    fn assign(&mut self, key: Key, side: Side) {
        self.moved.retain(|p| p.key != key);
        if self
            .record(&key.id)
            .is_some_and(|record| record.key == key && side != record.original)
        {
            self.moved.push(Placement { key, side });
        }
    }
    pub fn available(&self, id: &str) -> bool {
        self.record(id).is_some() || !self.declared.contains(id)
    }
    pub fn secondary(&self, id: &str) -> bool {
        self.record(id)
            .is_some_and(|record| self.current(record) == Side::Secondary)
    }
    pub fn in_primary(&self, id: &str) -> bool {
        self.available(id) && !self.secondary(id)
    }
    pub fn contribution(&self, id: &str) -> Option<&host::ViewContribution> {
        Some(&self.record(id)?.view)
    }
    fn matching(&self, key: &Key, side: Side) -> bool {
        self.record(&key.id)
            .is_some_and(|record| record.key == *key && self.current(record) == side)
    }
    fn replace(
        &mut self,
        primary: Vec<host::ViewContribution>,
        secondary: Vec<host::ViewContribution>,
    ) {
        self.available.clear();
        for (views, original) in [(secondary, Side::Secondary), (primary, Side::Primary)] {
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
            .filter(|v| v.original == Side::Secondary && self.current(v) == Side::Primary)
            .map(|v| &v.view)
    }
    fn selected(&self, id: Option<&str>) -> Option<Key> {
        Some(self.record(id?)?.key.clone())
    }
}

impl Workbench {
    pub(super) fn view_id(&self, side: Sidebar) -> Option<&str> {
        match side {
            Sidebar::Contributed(ix) => self.views.get(ix)?.view_id.as_deref(),
            Sidebar::Tree(ix) => Some(self.trees.get(ix)?.0.id.as_str()),
            _ => None,
        }
    }

    pub(super) fn loaded_view(&self, id: &str) -> Option<Sidebar> {
        if let Some(ix) = self.trees.iter().position(|(tree, _)| tree.id == id) {
            return Some(Sidebar::Tree(ix));
        }
        self.views
            .iter()
            .position(|v| v.view_id.as_deref() == Some(id))
            .map(Sidebar::Contributed)
    }

    pub(super) fn note_view_focus(&mut self, secondary: bool) {
        let id = if secondary {
            self.secondary.selected.as_deref()
        } else {
            self.view_id(self.sidebar)
        };
        let builtin = if secondary {
            self.secondary_builtin().and_then(Sidebar::builtin)
        } else {
            self.sidebar.builtin()
        };
        self.view_locations.last = self.view_locations.selected(id);
        self.view_locations.native.last = builtin;
    }

    pub(super) fn visible_tree(&self, id: &str) -> Option<&host::Tree> {
        let (ix, (tree, _)) = self
            .trees
            .iter()
            .enumerate()
            .find(|(_, (tree, _))| tree.id == id)?;
        ((self.sidebar_visible && self.sidebar == Sidebar::Tree(ix))
            || (self.secondary.visible && self.secondary.selected.as_deref() == Some(id)))
        .then_some(tree)
    }

    pub(super) fn snapshot_views(&self) -> Snapshot {
        let locations = &self.view_locations;
        // Native placement is usable before the host reports its catalog
        // and in windows launched with extensions disabled.
        let mut snapshot = Snapshot {
            native: locations.native.clone(),
            moved: locations.moved.clone(),
            last: locations.last.clone(),
            primary: locations.selected(
                locations
                    .opening_primary
                    .as_deref()
                    .or(locations.deferred_primary.as_deref())
                    .or_else(|| self.view_id(self.sidebar)),
            ),
            secondary: locations.selected(self.secondary.selected.as_deref()),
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
        }
        snapshot.native.primary = self
            .sidebar
            .builtin()
            .filter(|_| snapshot.primary.is_none());
        snapshot
    }

    pub(super) fn restore_views(&mut self, mut snapshot: Snapshot) {
        snapshot.native.normalize();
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
        self.sidebar = snapshot.native.fallback(preferred);
        if snapshot.native.secondary.is_some() {
            self.secondary.selected = None;
            if let Some(before) = &mut self.zen.before {
                before.secondary = snapshot.secondary_open;
            } else {
                self.secondary.visible = snapshot.secondary_open;
            }
        }
        self.view_locations = Locations {
            native: snapshot.native.clone(),
            moved: snapshot.moved.clone(),
            last: snapshot.last.clone(),
            waiting: Some(snapshot),
            ..Default::default()
        };
        self.reveal_secondary_tab();
    }

    pub(super) fn publish_views(
        &mut self,
        primary: Vec<host::ViewContribution>,
        secondary: Vec<host::ViewContribution>,
        declared: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view_locations.declared.extend(declared);
        self.view_locations.replace(primary, secondary);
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
        self.reconcile_sides();
        if let Some(saved) = self.view_locations.waiting.take() {
            // Never run arbitrary saved commands. Resolve against the active
            // host's current declarations, owner, kind and visibility first.
            if let Some(key) = saved.primary
                && self.view_locations.matching(&key, Side::Primary)
            {
                if self.sidebar_visible {
                    self.present_view(&key.id, true, w, cx);
                } else {
                    self.view_locations.deferred_primary = Some(key.id);
                }
            }
            if let Some(key) = saved.secondary
                && self.view_locations.matching(&key, Side::Secondary)
            {
                self.secondary.selected = Some(key.id.clone());
                if let Some(before) = &mut self.zen.before {
                    before.secondary = saved.secondary_open;
                } else if saved.secondary_open {
                    self.present_view(&key.id, true, w, cx);
                }
            }
        }
        if self.secondary.visible
            && self.secondary.selected.is_none()
            && self.secondary_builtin().is_none()
            && let Some(first) = self.secondary.views.first()
        {
            let id = first.view_id.clone();
            self.present_view(&id, false, w, cx);
        }
        self.view_locations.batching = false;
        self.sync_panels();
        cx.notify();
    }

    pub(super) fn resume_views(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_visible
            && let Some(id) = self.view_locations.deferred_primary.take()
        {
            self.present_view(&id, true, w, cx);
        }
        if self.secondary.visible
            && let Some(id) = self.secondary.selected.clone()
            && self.loaded_view(&id).is_none()
        {
            self.present_view(&id, true, w, cx);
        }
    }

    fn reconcile_sides(&mut self) {
        let layout = &self.view_locations;
        self.secondary.views = layout
            .available
            .iter()
            .filter(|r| layout.current(r) == Side::Secondary)
            .map(|r| r.view.clone())
            .collect();
        if self
            .view_id(self.sidebar)
            .is_some_and(|id| !layout.in_primary(id))
        {
            self.sidebar = layout.primary_or_fallback(Sidebar::Explorer);
        }
        if self
            .secondary
            .selected
            .as_deref()
            .is_some_and(|id| !layout.secondary(id))
        {
            self.secondary.selected = None;
        }
        if layout
            .deferred_primary
            .as_deref()
            .is_some_and(|id| !layout.in_primary(id))
        {
            self.view_locations.deferred_primary = None;
        }
        if self
            .view_locations
            .opening_primary
            .as_deref()
            .is_some_and(|id| !self.view_locations.in_primary(id))
        {
            self.view_locations.opening_primary = None;
        }
    }

    pub(super) fn forget_view(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.view_locations.pending.remove(id);
        if self.view_locations.opening_primary.as_deref() == Some(id) {
            self.view_locations.opening_primary = None;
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
