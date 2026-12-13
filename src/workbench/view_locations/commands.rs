use super::*;

pub(in crate::workbench) const MOVE: &str = "workbench.action.moveView";
pub(in crate::workbench) const FOCUSED: &str = "workbench.action.moveFocusedView";
pub(in crate::workbench) const RESET: &str = "workbench.action.resetViewLocations";

#[derive(Clone)]
pub(in crate::workbench) struct Choice {
    key: Key,
    side: Side,
    title: String,
}

pub(in crate::workbench) enum Menu {
    Sources(Vec<Choice>),
    Target(Choice),
}

impl Menu {
    pub fn prompt(&self) -> &str {
        match self {
            Self::Sources(_) => "Select a View to Move",
            Self::Target(_) => "Select a Destination for the View",
        }
    }
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        match self {
            Self::Sources(items) => {
                for (i, item) in items.iter().enumerate() {
                    add(
                        i,
                        &item.title,
                        &format!(
                            "{} · {} · {}",
                            item.side.label(),
                            item.key.owner,
                            item.key.id
                        ),
                    );
                }
            }
            Self::Target(item) => add(0, item.side.other().label(), &item.title),
        }
    }
    pub fn submit(
        self,
        index: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match (self, index) {
            (Self::Sources(items), Some(i)) => {
                if let Some(item) = items.into_iter().nth(i) {
                    app.pick(Picker::ViewLocation(Box::new(Self::Target(item))), w, cx);
                }
            }
            (Self::Target(item), Some(0)) => item.relocate(app, w, cx),
            _ => {}
        }
    }
}

impl Choice {
    pub fn relocate(&self, app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>) {
        if !app.view_locations.matching(&self.key, self.side) || app.folder_changes.pending {
            app.message("info", "This view changed. Select it again.", cx);
            return;
        }
        if !app.require_trust(cx) {
            return;
        }
        let leaving_secondary = app.secondary.selected.as_ref() == Some(&self.key.id);
        app.view_locations
            .assign(self.key.clone(), self.side.other());
        app.reconcile_sides();
        if leaving_secondary {
            app.secondary.visible = false;
        }
        app.present_view(&self.key.id, false, w, cx);
    }
}

impl Workbench {
    pub(in crate::workbench) fn view_move_choice(&self, id: &str) -> Option<Choice> {
        let layout = &self.view_locations;
        let record = layout.record(id)?;
        let title = match self.loaded_view(id) {
            Some(Sidebar::Tree(ix)) => &self.trees[ix].0.title,
            Some(Sidebar::Contributed(ix)) => &self.views[ix].title,
            _ => &record.view.title,
        };
        Some(Choice {
            key: record.key.clone(),
            side: layout.current(record),
            title: title.clone(),
        })
    }

    fn visible_keys(&self) -> Vec<Key> {
        let mut result = Vec::new();
        if self.sidebar_visible
            && let Some(key) = self.view_locations.selected(self.view_id(self.sidebar))
        {
            result.push(key);
        }
        if self.secondary.visible
            && let Some(key) = self
                .view_locations
                .selected(self.secondary.selected.as_deref())
        {
            result.push(key);
        }
        result.sort_by_key(|key| self.view_locations.last.as_ref() == Some(key));
        result
    }

    fn reset_views(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.folder_changes.pending {
            return;
        }
        let mut visible = self.visible_keys();
        let secondary = self.secondary.selected.is_some();
        self.view_locations.moved.clear();
        if let Some(saved) = &mut self.view_locations.waiting {
            *saved = Default::default();
        }
        self.reconcile_sides();
        if secondary && self.secondary.selected.is_none() {
            self.secondary.visible = false;
        }
        // When both bars are being restored, the most recently focused view
        // wins if they share a default location.
        if let Some(active) = visible.pop() {
            // Send the final set of visible providers once, even after a swap.
            self.view_locations.batching = true;
            let destination = self.view_locations.secondary(&active.id);
            for key in visible {
                if self.view_locations.secondary(&key.id) != destination {
                    self.present_view(&key.id, true, w, cx);
                }
            }
            self.present_view(&active.id, false, w, cx);
            self.view_locations.batching = false;
        }
        self.sync_panels();
        cx.notify();
    }

    pub(in crate::workbench) fn view_location_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = match id {
            RESET => return self.reset_views(w, cx),
            MOVE => {
                let mut choices: Vec<_> = self
                    .view_locations
                    .available
                    .iter()
                    .filter_map(|record| self.view_move_choice(&record.key.id))
                    .collect();
                if choices.is_empty() {
                    return self.message("info", "No extension views are available to move.", cx);
                }
                choices.sort_by_cached_key(|entry| entry.title.to_lowercase());
                Menu::Sources(choices)
            }
            FOCUSED => {
                let Some(item) = self
                    .visible_keys()
                    .last()
                    .and_then(|key| self.view_move_choice(&key.id))
                else {
                    return self.message("info", "Focus an extension view first.", cx);
                };
                Menu::Target(item)
            }
            _ => return,
        };
        self.pick(Picker::ViewLocation(Box::new(menu)), w, cx);
    }
}
