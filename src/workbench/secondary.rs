//! The panel object and tree scroll state are shared across sidebar placements.
use super::*;
use std::collections::HashMap;
use view_locations::Side;

pub(super) mod maximized;

pub(super) struct Secondary {
    pub visible: bool,
    pub width: f32,
    pub tabs: gpui::ScrollHandle,
    pub views: Vec<host::ViewContribution>,
    pub icons: HashMap<char, Vec<u8>>,
    /// The view of its shown container that was used last.
    pub selected: Option<String>,
    /// While it is maximized: what was open around it.
    pub before: Option<maximized::Before>,
    /// How to open it in a new window, as soon as it has a view.
    pub first: Option<maximized::First>,
    /// Whether it is maximized because there are no editors.
    pub forced: bool,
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
            before: None,
            first: None,
            forced: false,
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
        let shown = self.shown_place(Side::Secondary)?;
        let places = self.bar(Side::Secondary);
        places.iter().position(|id| *id == shown)
    }

    pub(super) fn reveal_secondary_tab(&self) {
        if let Some(ix) = self.secondary_tab() {
            self.secondary.tabs.scroll_to_item(ix);
        }
    }

    pub(super) fn set_secondary(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.secondary.visible = visible;
        if visible {
            if let Some(view) = self.secondary.selected.clone() {
                if self.may_show(&view, cx) {
                    return self.show_view(&view, false, w, cx);
                }
            } else {
                let shown = self.shown_place(Side::Secondary);
                if let Some(id) = shown.or_else(|| self.first_place(Side::Secondary)) {
                    return self.show_stack(&id, w, cx);
                }
            }
            self.focus_secondary(w, cx);
        } else {
            self.focus_editor(w, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    pub(super) fn focus_secondary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.secondary.selected.clone() {
            Some(view) => self.focus_extension_view(&view, w, cx),
            None => w.focus(&self.parts.secondary, cx),
        }
    }
}
