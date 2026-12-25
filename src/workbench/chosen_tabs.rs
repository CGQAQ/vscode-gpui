//! Several tabs of a group chosen with Ctrl or Shift, and what acts on all of
//! them.
use super::*;
use auxiliary::Look;
use gpui::{ClickEvent, Modifiers};

impl Workbench {
    /// The tabs that a command about this one is about. It comes first. Where
    /// tabs are hidden, nobody sees which ones are chosen.
    pub(super) fn together(&self, ix: usize) -> Vec<usize> {
        let tabs = self.groups.together(ix);
        match tabs.len() > 1 && self.tab_mode() == "multiple" {
            true => tabs,
            false => vec![ix],
        }
    }

    /// The same for an entry of a menu. A row of Open Editors stands for
    /// itself, and several of them have a menu of their own.
    pub(super) fn clicked_with(&self, ix: usize, w: &Window) -> Vec<usize> {
        match self.open_editors.focus.is_focused(w) {
            true => vec![ix],
            false => self.together(ix),
        }
    }

    /// The mouse goes down on a tab. It shows right away, so that a drag can
    /// begin with it.
    pub(super) fn press_tab(
        &mut self,
        ix: usize,
        held: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let several = self.tab_mode() == "multiple";
        let group = self.groups.group_of(ix).unwrap_or_default();
        if several && held.shift {
            let tabs = self.groups.indices(group).iter().copied();
            let hidden: Vec<_> = tabs.filter(|ix| self.passing(*ix)).collect();
            self.groups.choose_to(ix, &hidden);
        } else if several && held.secondary(cx) {
            self.groups.toggle_chosen(ix);
        } else {
            return self.show_together(ix, w, cx);
        }
        if let Some(ix) = self.groups.selected(group) {
            self.activate(ix, w, cx);
        }
    }

    /// A click on a tab ends, or a key opens it. It is the only chosen one
    /// then, unless a key for several of them is down.
    pub(super) fn click_tab(
        &mut self,
        ix: usize,
        event: &ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = event.modifiers();
        let mouse = matches!(event, ClickEvent::Mouse(_));
        if mouse && self.tab_mode() == "multiple" && (held.shift || held.secondary(cx)) {
            return;
        }
        let twice = event.click_count() == 2;
        let kept = !self.groups.is_preview(ix);
        if twice {
            self.keep_preview(ix, cx);
        }
        if self.front_index() != ix {
            self.activate(ix, w, cx);
        }
        self.groups.choose_alone(ix);
        cx.notify();
        if twice && kept {
            self.resize_from_tab(w, cx);
        }
    }

    /// Show a tab. The others stay chosen if it is one of them.
    pub(super) fn show_together(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.together(ix);
        if tabs.len() > 1 {
            self.groups.choose_all(&tabs);
        }
        self.activate(ix, w, cx);
    }

    pub(super) fn close_together(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.close_all(&self.together(ix), &[], w, cx);
    }

    /// Close every other tab of the group, even chosen ones. Pinned ones stay.
    pub(super) fn close_beside(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.group_of(ix) else {
            return;
        };
        self.keep_preview(ix, cx);
        let loose = self.groups.pinned_count(group);
        let tabs = self.groups.indices(group).iter().skip(loose);
        let tabs: Vec<_> = tabs.copied().filter(|tab| *tab != ix).collect();
        self.close_all(&tabs, &[], w, cx);
    }

    /// Move tabs into a group, or copies of those that can have one. They
    /// keep their order, and the first one shows.
    pub(super) fn put_tabs(
        &mut self,
        tabs: &[usize],
        copies: bool,
        group: usize,
        slot: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&first) = tabs.first().filter(|_| group < self.groups.len()) else {
            return;
        };
        if copies {
            self.sync_linked(w, cx);
        }
        let id = self.groups.id(group);
        let gap = slot.unwrap_or_else(|| self.groups.open_slot(group));
        let there = self.groups.indices(group);
        let empty = there.is_empty();
        let after = there.get(gap..).unwrap_or_default().to_vec();
        let stays = |ix: &usize| self.groups.group_of(*ix) == Some(group);
        let chosen = tabs.len() > 1 && tabs.iter().all(stays);
        let mut shown = first;
        let mut moved = vec![];
        for ix in self.groups.in_order(tabs) {
            let elsewhere = self.groups.group_of(ix) != Some(group);
            let mut own = ix;
            if copies && elsewhere && self.can_duplicate(ix) {
                let known = self.groups.indices(group).iter().copied();
                let known = { known }.find(|other| self.shows_same(*other, ix));
                own = self.copy_into(ix, known, group, w, cx);
                // A group that shows the file already keeps it where it is.
                if known.is_none() || slot.is_some() {
                    moved.push(own);
                }
            } else {
                moved.push(ix);
            }
            if ix == first {
                shown = own;
            }
        }
        if empty && shown == first {
            // The first one in a group can lock it.
            self.groups.insert_all(&[first], id, &[]);
            self.auto_lock(first);
        }
        self.groups.insert_all(&moved, id, &after);
        if chosen {
            self.groups.choose_all(tabs);
        }
        self.resizing = None;
        self.activate(shown, w, cx);
    }

    /// Put a copy of a tab at the end of a group, unless the group knows it.
    fn copy_into(
        &mut self,
        ix: usize,
        known: Option<usize>,
        group: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let pinned = self.groups.is_pinned(ix);
        let Some(copy) = known else {
            let copy = self.add_copy(ix, w, cx);
            let end = self.groups.indices(group).len();
            self.groups.insert_copy(copy, group, end, pinned);
            return copy;
        };
        // It keeps its own cursor.
        self.groups.keep(copy);
        if pinned {
            self.groups.set_pinned(copy, true);
        }
        copy
    }

    /// Move tabs, or copies of them, into a new window. The first one shows.
    pub(super) fn put_in_window(
        &mut self,
        tabs: &[usize],
        copies: bool,
        look: Look,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let order = self.groups.in_order(tabs);
        let first = order.iter().position(|ix| Some(ix) == tabs.first());
        let tabs = self.copies_of(order, copies, w, cx);
        if let Some(first) = first {
            let shown = tabs[first];
            self.open_window_with(tabs, shown, look, w, cx);
        }
    }

    /// The files of tabs. A comparison counts as its changed side.
    pub(super) fn tab_files(&self, tabs: &[usize]) -> Vec<PathBuf> {
        let files = tabs.iter().filter_map(|ix| self.file_of(&self.tabs[*ix]));
        files.collect()
    }
}
