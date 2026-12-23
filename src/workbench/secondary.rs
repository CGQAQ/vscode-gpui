//! The panel object and tree scroll state are shared across sidebar placements.
use super::*;
use std::collections::HashMap;

pub(super) struct Secondary {
    pub visible: bool,
    pub width: f32,
    pub tabs: gpui::ScrollHandle,
    pub views: Vec<host::ViewContribution>,
    pub icons: HashMap<char, Vec<u8>>,
    pub selected: Option<String>,
}

impl Default for Secondary {
    fn default() -> Self {
        Self {
            visible: false,
            width: 390.,
            tabs: Default::default(),
            views: Vec::new(),
            icons: HashMap::new(),
            selected: None,
        }
    }
}

impl Workbench {
    pub(super) fn secondary_pane(&self) -> Option<&WebPane> {
        self.secondary_view(self.secondary.selected.as_deref()?)
    }

    pub(super) fn secondary_view(&self, id: &str) -> Option<&WebPane> {
        self.views
            .iter()
            .find(|view| view.view_id.as_deref() == Some(id))
    }

    pub(super) fn secondary_badge_count(&self) -> u64 {
        self.secondary
            .views
            .iter()
            .filter_map(|view| self.secondary_view(&view.view_id)?.badge.as_ref())
            .map(|badge| badge.value)
            .fold(0, u64::saturating_add)
    }

    pub(super) fn reveal_secondary_tab(&self) {
        let index = if let Some(id) = self.secondary.selected.as_ref() {
            self.secondary
                .views
                .iter()
                .position(|v| v.view_id == *id)
                .map(|ix| ix + self.view_locations.secondary_builtins().count())
        } else {
            self.secondary_builtin().and_then(|side| {
                self.view_locations
                    .secondary_builtins()
                    .position(|v| v.sidebar() == side)
            })
        };
        if let Some(ix) = index {
            self.secondary.tabs.scroll_to_item(ix);
        }
    }

    pub(super) fn secondary_tree(&self) -> Option<usize> {
        let id = self.secondary.selected.as_deref()?;
        self.trees.iter().position(|(tree, _)| tree.id == id)
    }

    pub(super) fn set_secondary(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.secondary.visible = visible;
        if visible {
            let native = self.secondary_builtin().or_else(|| {
                (self.secondary.selected.is_none() && self.secondary.views.is_empty())
                    .then(|| {
                        self.view_locations
                            .secondary_builtins()
                            .next()
                            .map(|v| v.sidebar())
                    })
                    .flatten()
            });
            if let Some(side) = native {
                self.show_side(side, w, cx);
                return;
            }
            if let Some(id) = self
                .secondary
                .selected
                .clone()
                .or_else(|| self.secondary.views.first().map(|v| v.view_id.clone()))
            {
                self.open_secondary(&id, w, cx);
                return;
            }
            self.focus_secondary(w, cx);
        } else {
            self.focus_editor(w, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    pub(super) fn open_secondary(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.present_view(id, false, w, cx);
    }

    pub(super) fn present_view(
        &mut self,
        id: &str,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view_locations.contribution(id).is_none() || !self.require_trust(cx) {
            return;
        }
        let opening = self
            .view_locations
            .pending
            .insert(id.to_owned(), preserve)
            .is_none();
        if self.view_locations.secondary(id) {
            self.secondary.visible = true;
            self.view_locations.select_secondary(None);
            self.secondary.selected = Some(id.to_owned());
            self.reveal_secondary_tab();
        } else {
            self.sidebar_visible = true;
            self.view_locations.deferred_primary = None;
            self.view_locations.opening_primary = Some(id.to_owned());
        }
        if let Some(side) = self.loaded_view(id) {
            self.reveal_extension_view(side, preserve, w, cx);
            return;
        }
        if opening && let Some(view) = self.view_locations.contribution(id) {
            self.send(json!({
                "type": "showContributedView", "viewId": id,
                "extensionId": view.extension_id, "tree": view.tree,
            }));
        }
        if self.view_locations.secondary(id) && !preserve {
            self.focus_secondary(w, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    pub(super) fn focus_secondary(&self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(pane) = self.secondary_pane() {
            w.focus(&pane.panel.focus_handle(cx), cx);
            return;
        }
        w.focus(&self.parts.secondary, cx);
    }

    pub(super) fn reveal_view(
        &mut self,
        ix: usize,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_extension_view(Sidebar::Contributed(ix), preserve, w, cx);
    }

    pub(super) fn reveal_extension_view(
        &mut self,
        side: Sidebar,
        mut preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.view_id(side).map(str::to_owned) else {
            return;
        };
        let secondary = self.view_locations.secondary(&id);
        let expected = if secondary {
            self.secondary.visible && self.secondary.selected.as_ref() == Some(&id)
        } else {
            self.sidebar_visible && self.view_locations.opening_primary.as_ref() == Some(&id)
        };
        // A provider may resolve after a context change, dismissal, another
        // selection or a move. Keep it loaded without taking the user's focus.
        let pending = self.view_locations.pending.remove(&id);
        if !self.view_locations.available(&id) || (pending.is_some() && !expected) {
            self.sync_panels();
            return;
        }
        preserve |= pending.unwrap_or(false);
        if secondary {
            self.secondary.visible = true;
            self.view_locations.select_secondary(None);
            self.secondary.selected = Some(id);
            self.reveal_secondary_tab();
            if !preserve {
                self.note_view_focus(true);
                self.focus_secondary(w, cx);
            }
        } else if !preserve {
            return self.show_side(side, w, cx);
        } else {
            self.sidebar = side;
            self.sidebar_visible = true;
            self.view_locations.deferred_primary = None;
            self.view_locations.opening_primary = None;
        }
        self.sync_panels();
        cx.notify();
    }
}
