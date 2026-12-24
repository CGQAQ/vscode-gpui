//! Commands that put editors into another window.
use super::*;
use terminals::Id;

pub(in crate::workbench) const MOVE_TERMINAL: &str = "workbench.action.terminal.moveIntoNewWindow";
pub(in crate::workbench) const NEW_TERMINAL: &str = "workbench.action.terminal.newInNewWindow";

/// The size of a new window.
pub(super) const SIZE: gpui::Size<gpui::Pixels> = size(px(880.), px(620.));

/// Whether a command changes the frame of the window that it was given in.
pub(super) fn about_frame(id: &str) -> bool {
    matches!(
        id,
        detached::COMPACT | detached::COMPACT_ON | detached::COMPACT_OFF
    )
}

impl Workbench {
    /// A window near `w` that hides none of the others.
    pub(in crate::workbench) fn look_near(&self, w: &Window, compact: bool, cx: &App) -> Look {
        let near = Placement::capture(w, cx);
        let others = self.auxiliary.windows.iter().map(|peer| &peer.placement);
        let others: Vec<_> = others.chain(self.detached.placements()).cloned().collect();
        Look {
            placement: Placement::centered(Some(&near), SIZE, cx).beside(&others),
            compact,
        }
    }

    /// Move tabs to a new window. The first one with the focus keeps it.
    pub(in crate::workbench) fn tabs_to_new_window(
        &mut self,
        tabs: Vec<usize>,
        look: Look,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = tabs.iter().copied().find(|&ix| self.groups.visible(ix));
        let Some(shown) = shown.or(tabs.first().copied()) else {
            return;
        };
        self.add_window(look, w, cx);
        let id = self.auxiliary.last;
        for (slot, ix) in tabs.into_iter().enumerate() {
            // Groups that lose their last tab change the numbers.
            let group = self.groups.groups_in(id).start;
            self.put_tab(ix, group, slot);
        }
        self.activate(shown, w, cx);
        cx.notify();
    }

    /// Copies of tabs, which are in no group so far. A page that exists only
    /// once stands for itself, so it moves.
    pub(super) fn copies_of(
        &mut self,
        tabs: Vec<usize>,
        copies: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<usize> {
        let copy = |ix| match copies && self.can_duplicate(ix) {
            true => self.add_copy(ix, w, cx),
            false => ix,
        };
        tabs.into_iter().map(copy).collect()
    }

    /// Put a tab into a group, also one that was in none so far.
    pub(super) fn put_tab(&mut self, ix: usize, group: usize, slot: usize) {
        if self.groups.group_of(ix).is_none() {
            self.groups.insert_copy(ix, group, slot, false);
        } else {
            self.groups.insert_at(ix, group, slot);
        }
        self.resizing = None;
    }

    /// Move a terminal of the panel or of an editor.
    pub(in crate::workbench) fn terminal_to_new_window(
        &mut self,
        id: Id,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ix = match self.editor_index_for_terminal(id) {
            Some(ix) => Some(ix),
            None => self.take_from_panel(id, cx),
        };
        let Some(ix) = ix else {
            return;
        };
        // One that is alone has its own window already.
        if self.has_own_window(ix) {
            return self.activate(ix, w, cx);
        }
        let look = self.look_near(w, compact, cx);
        self.tabs_to_new_window(vec![ix], look, w, cx);
    }

    pub(super) fn has_own_window(&self, ix: usize) -> bool {
        self.groups.group_of(ix).is_some_and(|group| {
            let window = self.groups.window_of(group);
            window != MAIN
                && self.groups.groups_in(window).len() == 1
                && self.groups.indices(group).len() == 1
        })
    }

    /// The commands of `detached` for tabs that move here. False if it has to
    /// run them for files.
    pub(in crate::workbench) fn roaming_command(
        &mut self,
        id: &str,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let front = self.groups.front_window();
        match id {
            detached::MOVE | detached::COPY if self.roams(ix) => {
                let copies = id == detached::COPY && self.can_duplicate(ix);
                if copies || !self.has_own_window(ix) {
                    let look = self.look_near(w, false, cx);
                    let tabs = self.copies_of(vec![ix], copies, w, cx);
                    self.tabs_to_new_window(tabs, look, w, cx);
                }
            }
            detached::MOVE_GROUP | detached::COPY_GROUP => {
                let tabs = self.groups.indices(self.groups.focused()).to_vec();
                if tabs.is_empty() || !tabs.iter().all(|&ix| self.roams(ix)) {
                    return false;
                }
                let copies =
                    id == detached::COPY_GROUP && tabs.iter().any(|&ix| self.can_duplicate(ix));
                if copies || front == MAIN || self.groups.groups_in(front).len() > 1 {
                    let look = self.look_near(w, false, cx);
                    let tabs = self.copies_of(tabs, copies, w, cx);
                    self.tabs_to_new_window(tabs, look, w, cx);
                }
            }
            detached::COMPACT | detached::COMPACT_ON | detached::COMPACT_OFF => {
                let here = self.number_of(w);
                let last = self.auxiliary.windows.last().map(|peer| peer.id);
                let Some(window) = here.or(last.filter(|_| !self.detached.busy())) else {
                    return false;
                };
                let compact = match id {
                    detached::COMPACT => !self.groups.is_compact(window),
                    id => id == detached::COMPACT_ON,
                };
                self.groups.set_compact(window, compact);
                self.groups.widen_compact();
                cx.notify();
            }
            detached::RESTORE => {
                let windows: Vec<_> = self.auxiliary.windows.iter().map(|peer| peer.id).collect();
                for window in windows {
                    self.leave_window(window, true, w, cx);
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    /// A split that a drop asks for, and the group that takes the tab then.
    pub(in crate::workbench) fn group_beside(
        &mut self,
        group: usize,
        side: Option<editor_layout::Direction>,
    ) -> (usize, usize) {
        match side {
            Some(side) if self.groups.add_empty(group, side) => {
                (group + usize::from(side.positive()), 0)
            }
            _ => (group, self.groups.open_slot(group)),
        }
    }
}
