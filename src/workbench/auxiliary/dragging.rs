//! Tabs that are dragged from one window to another. The pointer belongs to
//! the window where the drag began, so the others only hear of it from here.
use super::*;
use crate::workbench::view::{drop_area::Target, tab_drag::copies_tab};
use gpui::{Modifiers, Pixels, Point};

const DRAG_OPENS: &str = "workbench.editor.dragToOpenWindow";

/// Alt, or Option, turns the setting around while it is held.
fn opens_window(setting: &Value, modifiers: Modifiers) -> bool {
    (setting != false) != modifiers.alt
}

/// The top left corner of a new window, so that the pointer is on its title.
const GRIP: [f32; 2] = [120., 17.];

/// Where the contents of a window begin on the screen, and how much larger
/// than usual they are drawn.
fn corner(w: &Window) -> (Point<Pixels>, f32) {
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
    fn window_at(&self, at: Point<Pixels>, w: &Window, cx: &mut Context<Self>) -> Option<u64> {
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
        ix: usize,
        at: Point<Pixels>,
        modifiers: Modifiers,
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
                app.seen_from(id, |app| app.drop_target_at(ix, at, modifiers, w))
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

    /// Drop a tab outside of `w`: on another window, or on the desktop, which
    /// makes a new one.
    pub(in crate::workbench) fn drop_between_windows(
        &mut self,
        ix: usize,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (origin, zoom) = corner(w);
        let at = origin + at * zoom;
        let marked = self.marks_elsewhere(w);
        let target = self.drop_target.take().filter(|_| marked);
        cx.notify();
        let copies = self.roams(ix) && copies_tab(w.modifiers(), 0, 1, self.can_duplicate(ix));
        if let Some(target) = target {
            let (group, slot) = self.group_beside(target.group(), target.side());
            let ix = self.copies_of(vec![ix], copies, w, cx)[0];
            self.put_tab(ix, group, slot);
            self.auto_lock(ix);
            return self.activate(ix, w, cx);
        }
        // Some other part of a window takes no tabs.
        if self.window_at(at, w, cx).is_some()
            || self.has_own_window(ix) && !copies
            || !opens_window(self.settings.get(DRAG_OPENS, ""), w.modifiers())
        {
            return;
        }
        if !self.roams(ix) {
            return self.message("info", STAYS, cx);
        }
        let look = Look {
            placement: Placement::under(at, GRIP, SIZE, cx),
            compact: false,
        };
        let tabs = self.copies_of(vec![ix], copies, w, cx);
        self.tabs_to_new_window(tabs, look, w, cx);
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
