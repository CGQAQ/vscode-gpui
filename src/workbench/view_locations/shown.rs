//! What a side bar or the panel shows, as a value that can be kept.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Shown {
    Own(Builtin),
    Tab(Bottom),
    /// A container of extensions.
    Views(String),
}

impl Shown {
    fn container(&self) -> &str {
        match self {
            Self::Own(kind) => kind.container(),
            Self::Tab(tab) => tab.container(),
            Self::Views(id) => id,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn shown_in(&self, side: Side) -> Option<Shown> {
        if let Some(stack) = self.shown_stack(side) {
            return Some(match Builtin::named(&stack.id) {
                Some(kind) => Shown::Own(kind),
                None => Shown::Views(stack.id),
            });
        }
        match (side, self.bottom) {
            // These leave together with their content.
            (Side::Panel, Bottom::TestResults | Bottom::RefactorPreview) => None,
            (Side::Panel, tab) if tab != Bottom::Views => Some(Shown::Tab(tab)),
            _ => self.shown_builtin(side).map(Shown::Own),
        }
    }

    /// Make it the one that the bar shows, now or when it opens. False if it
    /// is in another place by now, or gone.
    pub(in crate::workbench) fn choose_shown(&mut self, side: Side, shown: &Shown) -> bool {
        let id = shown.container();
        if !self.places(side).iter().any(|place| place == id) {
            return false;
        }
        match side {
            Side::Primary => self.view_locations.select_primary(),
            Side::Secondary => self.view_locations.select_secondary(None),
            Side::Panel => self.view_locations.select_panel(None),
        }
        self.choose_container(side, Some(id));
        true
    }

    /// The same as someone who opens it with a click.
    pub(in crate::workbench) fn open_shown(
        &mut self,
        shown: &Shown,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match shown {
            Shown::Own(kind) => self.show_side(kind.sidebar(), w, cx),
            Shown::Tab(tab) => self.show_bottom(*tab, w, cx),
            Shown::Views(id) => self.show_stack(id, w, cx),
        }
    }

    /// Every view that someone hid or brought back.
    pub(in crate::workbench) fn hidden_views(&self) -> &BTreeMap<String, bool> {
        &self.view_locations.hidden
    }

    /// Hide and bring back views, until they are like this.
    pub(in crate::workbench) fn hide_views(
        &mut self,
        views: &BTreeMap<String, bool>,
        cx: &mut Context<Self>,
    ) {
        let known: Vec<_> = self.view_locations.hidden.keys().cloned().collect();
        for id in views.keys().cloned().chain(known) {
            let layout = &self.view_locations;
            let usual = layout.record(&id).is_some_and(|record| record.view.hidden);
            let hidden = views.get(&id).copied().unwrap_or(usual);
            if layout.hidden(&id) != hidden && (!hidden || self.can_hide(&id)) {
                self.hide_view(&id, hidden, cx);
            }
        }
    }
}
