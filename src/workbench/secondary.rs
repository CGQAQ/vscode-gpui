//! The panel object and tree scroll state are shared across sidebar placements.
use super::*;
use std::collections::HashMap;
use view_locations::Side;

pub(super) struct Secondary {
    pub visible: bool,
    pub width: f32,
    pub tabs: gpui::ScrollHandle,
    pub views: Vec<host::ViewContribution>,
    pub icons: HashMap<char, Vec<u8>>,
    /// The view of its shown container that was used last.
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
    #[cfg(feature = "smoke")]
    pub(super) fn secondary_pane(&self) -> Option<&WebPane> {
        self.view_page(self.secondary.selected.as_deref()?)
    }

    pub(super) fn view_page(&self, id: &str) -> Option<&WebPane> {
        self.views
            .iter()
            .find(|view| view.view_id.as_deref() == Some(id))
    }

    pub(super) fn secondary_badge_count(&self) -> u64 {
        (self.stacks(Side::Secondary).iter())
            .map(|stack| self.stack_badge(stack))
            .fold(0, u64::saturating_add)
    }

    /// Where the shown view is among the tabs.
    pub(super) fn secondary_tab(&self) -> Option<usize> {
        if let Some(shown) = self.shown_stack(Side::Secondary) {
            (self.stacks(Side::Secondary).iter())
                .position(|stack| stack.id == shown.id)
                .map(|ix| ix + self.view_locations.secondary_builtins().count())
        } else {
            self.secondary_builtin().and_then(|side| {
                self.view_locations
                    .secondary_builtins()
                    .position(|v| v.sidebar() == side)
            })
        }
    }

    pub(super) fn reveal_secondary_tab(&self) {
        if let Some(ix) = self.secondary_tab() {
            self.secondary.tabs.scroll_to_item(ix);
        }
    }

    pub(super) fn set_secondary(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.secondary.visible = visible;
        if visible {
            let stacks = self.stacks(Side::Secondary);
            let native = self.secondary_builtin().or_else(|| {
                (self.secondary.selected.is_none() && stacks.is_empty())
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
            let view = (self.secondary.selected.clone())
                .or_else(|| self.view_locations.entry(stacks.first()?));
            if let Some(view) = view
                && self.require_trust(cx)
            {
                self.show_view(&view, false, w, cx);
                return;
            }
            self.focus_secondary(w, cx);
        } else {
            self.focus_editor(w, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    pub(super) fn focus_secondary(&self, w: &mut Window, cx: &mut Context<Self>) {
        match self.secondary.selected.clone() {
            Some(view) => self.focus_extension_view(&view, w, cx),
            None => w.focus(&self.parts.secondary, cx),
        }
    }
}
