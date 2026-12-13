//! Secondary webview containers are independent of the primary sidebar and editor.
use super::*;
use std::collections::{HashMap, HashSet};

pub(super) struct Secondary {
    pub visible: bool,
    pub width: f32,
    pub views: Vec<host::SecondaryView>,
    pub icons: HashMap<char, Vec<u8>>,
    pub selected: Option<String>,
    pending: HashSet<String>,
}

impl Default for Secondary {
    fn default() -> Self {
        Self {
            visible: false,
            width: 390.,
            views: Vec::new(),
            icons: HashMap::new(),
            selected: None,
            pending: HashSet::new(),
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
            .find(|view| view.secondary.as_deref() == Some(id))
    }

    pub(super) fn secondary_badge_count(&self) -> u64 {
        self.secondary
            .views
            .iter()
            .filter_map(|view| self.secondary_view(&view.view_id)?.badge.as_ref())
            .map(|badge| badge.value)
            .fold(0, u64::saturating_add)
    }

    pub(super) fn secondary_views(
        &mut self,
        views: Vec<host::SecondaryView>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for glyph in views.iter().flat_map(|v| &v.actions).filter_map(|a| a.icon) {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                self.secondary.icons.entry(glyph)
                && let Some(svg) = icons::codicon(glyph)
            {
                entry.insert(svg);
            }
        }
        self.secondary.views = views;
        if let Some(id) = &self.secondary.selected
            && !self.secondary.views.iter().any(|v| &v.view_id == id)
        {
            self.secondary.selected = None;
            self.sync_panels();
        }
        // A contribution may arrive after the user has opened an empty bar.
        if self.secondary.visible
            && self.secondary.selected.is_none()
            && !self.secondary.views.is_empty()
        {
            self.set_secondary(true, w, cx);
        }
    }

    pub(super) fn set_secondary(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.secondary.visible = visible;
        if visible {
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
        self.secondary.visible = true;
        self.secondary.selected = Some(id.to_owned());
        if self.secondary_pane().is_none() {
            self.secondary.pending.insert(id.to_owned());
            self.execute(&format!("{id}.focus"));
        }
        self.focus_secondary(w, cx);
        self.sync_panels();
        cx.notify();
    }

    fn focus_secondary(&self, w: &mut Window, cx: &mut Context<Self>) {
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
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.views[ix].secondary.clone() {
            // A slow provider should not displace a more recent user selection.
            if self.secondary.pending.remove(&id)
                && (!self.secondary.visible || self.secondary.selected.as_ref() != Some(&id))
            {
                self.sync_panels();
                return;
            }
            if !preserve_focus {
                return self.open_secondary(&id, w, cx);
            }
            self.secondary.visible = true;
            self.secondary.selected = Some(id);
        } else if !preserve_focus {
            return self.show_side(Sidebar::Contributed(ix), w, cx);
        } else {
            self.sidebar = Sidebar::Contributed(ix);
            self.sidebar_visible = true;
        }
        self.sync_panels();
        cx.notify();
    }
}
