//! Groups and files that are dropped outside of the window where the drag
//! began: on another window, or on the desktop.
use super::dragging::{DRAG_OPENS, GRIP, corner, opens_window};
use super::*;
use crate::workbench::view::{drop_area::Target, file_drop::Files};
use gpui::{Pixels, Point};

impl Workbench {
    /// A whole group goes to another window, or gets a new one.
    pub(in crate::workbench) fn drop_group_outside(
        &mut self,
        group: usize,
        copies: bool,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.take_drop(w, cx) {
            return self.place_group(group, target.group(), target.side(), copies, w, cx);
        }
        let (origin, zoom) = corner(w);
        let at = origin + at * zoom;
        let window = self.groups.window_of(group);
        let alone = window != MAIN && self.groups.groups_in(window).len() == 1;
        let tabs = self.groups.indices(group).to_vec();
        if tabs.is_empty()
            || alone && !copies
            || !opens_window(self.settings.get(DRAG_OPENS, ""), w.modifiers())
            // Some other part of a window takes no groups.
            || self.window_at(at, w, cx).is_some()
        {
            return;
        }
        let look = Look {
            placement: Placement::under(at, GRIP, SIZE, cx),
            compact: false,
        };
        let selected = self.groups.selected(group);
        let shown = tabs.iter().position(|ix| Some(*ix) == selected);
        let pinned = self.groups.pinned_count(group);
        let tabs = self.copies_of(tabs, copies, w, cx);
        self.tabs_to_new_window(tabs.clone(), look, w, cx);
        for &ix in &tabs[..pinned] {
            self.groups.set_pinned(ix, true);
        }
        if let Some(slot) = shown {
            self.activate(tabs[slot], w, cx);
        }
    }

    /// Files of a list open in the window where they are dropped.
    pub(in crate::workbench) fn drop_files_outside(
        &mut self,
        files: Files,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.take_drop(w, cx) {
            let window = self.groups.window_of(target.group());
            self.drop_target = Some(target);
            self.run_in(window, true, cx, |app, w, cx| app.drop_files(files, w, cx));
        }
    }

    /// The marked group in another window than `w`.
    fn take_drop(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<Target> {
        let marked = self.marks_elsewhere(w);
        cx.notify();
        self.drop_target.take().filter(|_| marked)
    }
}
