//! Tabs that are dragged from one window to another. The pointer belongs to
//! the window where the drag began, so the others only hear of it from here.
use super::*;
use crate::workbench::view::{
    drop_area::{Dragged, Target},
    tab_drag::copies_tab,
};
use gpui::{Modifiers, Pixels, Point};

pub(super) const DRAG_OPENS: &str = "workbench.editor.dragToOpenWindow";

/// Alt, or Option, turns the setting around while it is held.
pub(super) fn opens_window(setting: &Value, modifiers: Modifiers) -> bool {
    (setting != false) != modifiers.alt
}

/// The top left corner of a new window, so that the pointer is on its title.
pub(super) const GRIP: [f32; 2] = [120., 17.];

/// Where the contents of a window begin on the screen, and how much larger
/// than usual they are drawn.
pub(super) fn corner(w: &Window) -> (Point<Pixels>, f32) {
    let bounds = w.bounds();
    let title = bounds.size.height - w.viewport_size().height;
    let origin = bounds.origin + gpui::point(px(0.), title.max(px(0.)));
    #[cfg(windows)]
    let zoom = crate::webview::zoom(w) as f32;
    #[cfg(not(windows))]
    let zoom = 1.;
    (origin * zoom, zoom)
}

impl Workbench {
    /// The window at a point of the screen, and where that is inside of it. The
    /// one that was used last counts if some overlap.
    pub(super) fn window_at(
        &self,
        at: Point<Pixels>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let others = self.auxiliary.windows.iter().rev().map(|peer| peer.id);
        let own = cx.entity_id();
        others.chain([MAIN]).find(|&id| {
            let handle = self.handle_of(id, own);
            let Some(handle) = handle.filter(|handle| *handle != w.window_handle()) else {
                return false;
            };
            let holds = handle.update(cx, |_, w, _| {
                let (origin, zoom) = corner(w);
                gpui::Bounds::new(origin, w.viewport_size().map(|side| side * zoom)).contains(&at)
            });
            holds.unwrap_or(false)
        })
    }

    /// Mark where a tab would go in another window. `at` is outside of `w`.
    pub(in crate::workbench) fn drag_over_windows(
        &mut self,
        at: Point<Pixels>,
        modifiers: Modifiers,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        self.drag_over_others(at, modifiers, Dragged::Tab, w, cx);
    }

    /// The same for anything that can go into an editor.
    pub(in crate::workbench) fn drag_over_others(
        &mut self,
        at: Point<Pixels>,
        modifiers: Modifiers,
        what: Dragged,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let (origin, zoom) = corner(w);
        let at = origin + at * zoom;
        let target = self.window_at(at, w, cx).and_then(|id| {
            let handle = self.handle_of(id, cx.entity_id())?;
            let app = &mut *self;
            let target = handle.update(cx, |_, w, _| {
                let (origin, zoom) = corner(w);
                let at = (at - origin) / zoom;
                app.seen_from(id, |app| app.drop_target_at(at, modifiers, what, w))
            });
            target.ok().flatten()
        });
        self.mark_drop(target, cx);
    }

    /// Whether the mark for a drop is in another window than `w`.
    pub(in crate::workbench) fn marks_elsewhere(&self, w: &Window) -> bool {
        let here = self.number_of(w).unwrap_or(MAIN);
        let marked = self.drop_target.as_ref().map(Target::group);
        marked.is_some_and(|group| self.groups.window_of(group) != here)
    }

    /// The marked place in another window. The mark is gone after that.
    fn take_mark(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<Target> {
        let marked = self.marks_elsewhere(w);
        cx.notify();
        self.drop_target.take().filter(|_| marked)
    }

    /// Drop terminals of the list outside of `w`. The desktop takes none.
    pub(in crate::workbench) fn terminals_between_windows(
        &mut self,
        ids: &[terminals::Id],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.take_mark(w, cx) {
            self.terminals_to_group(ids, target.group(), target.side(), None, w, cx);
        }
    }

    /// Whether tabs that are dropped outside of all windows get a new one.
    pub(in crate::workbench) fn opens_in_window(&self, modifiers: Modifiers) -> bool {
        opens_window(self.settings.get(DRAG_OPENS, ""), modifiers)
    }

    /// Drop tabs outside of `w`: on another window, or on the desktop, which
    /// makes a new one.
    pub(in crate::workbench) fn drop_between_windows(
        &mut self,
        tabs: &[usize],
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (origin, zoom) = corner(w);
        let at = origin + at * zoom;
        let target = self.take_mark(w, cx);
        let can_copy = tabs.iter().any(|ix| self.can_duplicate(*ix));
        let copies = copies_tab(w.modifiers(), 0, 1, can_copy);
        if let Some(target) = target {
            let (group, slot) = self.group_beside(target.group(), target.side());
            return self.put_tabs(tabs, copies, group, Some(slot), w, cx);
        }
        // Some other part of a window takes no tabs.
        if self.window_at(at, w, cx).is_some()
            || self.fill_window(tabs) && !copies
            || !opens_window(self.settings.get(DRAG_OPENS, ""), w.modifiers())
        {
            return;
        }
        let look = Look {
            placement: Placement::under(at, GRIP, SIZE, cx),
            compact: false,
        };
        self.put_in_window(tabs, copies, look, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_does_the_opposite_of_the_setting() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        for (setting, held, opens) in [
            (Value::Null, false, true),
            (json!(true), true, false),
            (json!(false), false, false),
            (json!(false), true, true),
        ] {
            let keys = if held { alt } else { Modifiers::default() };
            assert_eq!(opens_window(&setting, keys), opens);
        }
    }
}
