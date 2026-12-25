//! A group without editors: its menu, and how it shows that it has the
//! keyboard.
use super::*;
use crate::workbench::NO_EDITOR;

pub(in crate::workbench) const EMPTY_GROUP_MENU: &str = "EmptyEditorGroupContext";

/// The stop of a group that is not the active one.
const STOP: &str = "empty-group-";

/// The group that has just got the keyboard with Tab.
pub(in crate::workbench) fn reached(id: &str) -> Option<u64> {
    id.strip_prefix(STOP)?.parse().ok()
}

impl Workbench {
    fn is_empty_front(&self, group: usize) -> bool {
        self.groups.focused() == group && self.active == NO_EDITOR
    }

    /// Whether an empty group has the keyboard, and not a list over it.
    pub(in crate::workbench) fn has_empty_keys(&self, w: &Window) -> bool {
        self.active == NO_EDITOR && self.picker.is_none() && self.focus.is_focused(w)
    }

    /// The whole place of a group without editors.
    pub(super) fn empty_group(
        &self,
        area: Stateful<Div>,
        group: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let front = self.is_empty_front(group);
        let place = self.parts.empty.clone();
        let focus = match front {
            true => self.focus.clone().tab_stop(true),
            false => {
                let id = format!("{STOP}{}", self.groups.id(group));
                self.parts.links.focus(id.into(), cx)
            }
        };
        area.named(
            Role::Region,
            format!("{} (empty)", roles::group_words(group)),
        )
        .relative()
        .track_focus(&focus)
        // A click on another group has already made it the active one.
        .when(!front, |s| {
            s.on_any_mouse_down(|_, w, _| w.prevent_default())
        })
        .when(front, |s| {
            let place = gpui::canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {});
            s.child(place.absolute().inset_0())
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, _, w, cx| {
                app.focus_group_at(group, w, cx);
                app.table_menu(EMPTY_GROUP_MENU, w, cx)
            }),
        )
    }

    /// Several empty groups look alike, so all but the active one are dim. The
    /// one with the keyboard has a line around it.
    pub(super) fn empty_look(
        &self,
        item: Stateful<Div>,
        group: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let front = self.is_empty_front(group);
        let keys = front && self.focused.as_ref() == Some(&self.focus);
        let edge = theme::ink(cx, "editorGroup.focusedEmptyBorder", 0, 0);
        item.when(!front, |s| s.opacity(0.5))
            .when(keys && self.groups.split(), |s| s.lined(edge))
    }

    /// The only group has no buttons, unless it is locked.
    pub(super) fn lone_lock(&self, group: usize, cx: &mut Context<Self>) -> Option<Div> {
        if !self.groups.locked(group) {
            return None;
        }
        let place = div().absolute().top(px(4.)).right(px(8.));
        Some(place.children(self.lock_button(group, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stop_of_an_empty_group_names_it() {
        assert_eq!(reached("empty-group-12"), Some(12));
        assert_eq!((reached("empty-group-"), reached("tab-12")), (None, None));
    }
}
