//! Commands that put editors into another window.
use super::*;
use terminals::Id;

pub(in crate::workbench) const MOVE: &str = "workbench.action.moveEditorToNewWindow";
pub(in crate::workbench) const COPY: &str = "workbench.action.copyEditorToNewWindow";
pub(in crate::workbench) const MOVE_GROUP: &str = "workbench.action.moveEditorGroupToNewWindow";
pub(in crate::workbench) const COPY_GROUP: &str = "workbench.action.copyEditorGroupToNewWindow";
pub(in crate::workbench) const RESTORE: &str = "workbench.action.restoreEditorsToMainWindow";
pub(in crate::workbench) const EMPTY: &str = "workbench.action.newEmptyEditorWindow";
pub(in crate::workbench) const COMPACT: &str = "workbench.action.toggleCompactAuxiliaryWindow";
pub(in crate::workbench) const COMPACT_ON: &str = "workbench.action.enableCompactAuxiliaryWindow";
pub(in crate::workbench) const COMPACT_OFF: &str = "workbench.action.disableCompactAuxiliaryWindow";
pub(in crate::workbench) const FOCUS: &str = "codeGPUI.action.focusDetachedEditor";
pub(in crate::workbench) const RETURN: &str = "codeGPUI.action.returnEditorToMainWindow";
pub(in crate::workbench) const MOVE_TERMINAL: &str = "workbench.action.terminal.moveIntoNewWindow";
pub(in crate::workbench) const NEW_TERMINAL: &str = "workbench.action.terminal.newInNewWindow";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, MOVE | COPY | MOVE_GROUP | COPY_GROUP | EMPTY) || needs_window(id)
}

/// Commands about a window that is open.
fn needs_window(id: &str) -> bool {
    matches!(
        id,
        RESTORE | COMPACT | COMPACT_ON | COMPACT_OFF | FOCUS | RETURN
    )
}

/// The size of a new window.
pub(super) const SIZE: gpui::Size<gpui::Pixels> = size(px(880.), px(620.));

/// Whether a command changes the frame of the window that it was given in.
pub(super) fn about_frame(id: &str) -> bool {
    matches!(id, COMPACT | COMPACT_ON | COMPACT_OFF)
}

impl Workbench {
    pub(in crate::workbench) fn window_command_hidden(&self, id: &str) -> bool {
        needs_window(id) && !self.auxiliary.busy()
    }

    /// A window near `w` that hides none of the others.
    pub(in crate::workbench) fn look_near(&self, w: &Window, compact: bool, cx: &App) -> Look {
        let near = Placement::capture(w, cx);
        let others = self.auxiliary.windows.iter();
        let others: Vec<_> = others.map(|peer| peer.placement.clone()).collect();
        Look {
            placement: Placement::centered(Some(&near), SIZE, cx).beside(&others),
            compact,
        }
    }

    /// Move tabs to a new window. The first one that shows keeps doing so.
    pub(in crate::workbench) fn tabs_to_new_window(
        &mut self,
        tabs: Vec<usize>,
        look: Look,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = tabs.iter().copied().find(|&ix| self.groups.visible(ix));
        if let Some(shown) = shown.or(tabs.first().copied()) {
            self.open_window_with(tabs, shown, look, w, cx);
        }
    }

    pub(in crate::workbench) fn open_window_with(
        &mut self,
        tabs: Vec<usize>,
        shown: usize,
        look: Look,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
    pub(in crate::workbench) fn copies_of(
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
    pub(in crate::workbench) fn put_tab(&mut self, ix: usize, group: usize, slot: usize) {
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
        if self.fill_window(&[ix]) {
            return self.activate(ix, w, cx);
        }
        let look = self.look_near(w, compact, cx);
        self.tabs_to_new_window(vec![ix], look, w, cx);
    }

    /// Whether another window has these tabs and nothing else.
    pub(super) fn fill_window(&self, tabs: &[usize]) -> bool {
        let group = tabs.first().and_then(|ix| self.groups.group_of(*ix));
        group.is_some_and(|group| {
            let window = self.groups.window_of(group);
            let tabs: Vec<_> = tabs.iter().map(|ix| self.groups.outer(*ix)).collect();
            let mut all = self.groups.indices(group).iter();
            window != MAIN
                && self.groups.groups_in(window).len() == 1
                && all.all(|ix| tabs.contains(ix))
        })
    }

    /// Run one of the commands about other windows.
    pub(in crate::workbench) fn window_editor(
        &mut self,
        id: &str,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let front = self.groups.front_window();
        match id {
            MOVE | COPY if self.tabs.get(ix).is_some() => {
                let tabs = self.clicked_with(ix, w);
                let copies = id == COPY && tabs.iter().any(|&ix| self.can_duplicate(ix));
                if copies || !self.fill_window(&tabs) {
                    let look = self.look_near(w, false, cx);
                    self.put_in_window(&tabs, copies, look, w, cx);
                }
            }
            MOVE_GROUP | COPY_GROUP => {
                let tabs = self.groups.indices(self.groups.focused()).to_vec();
                let copies = id == COPY_GROUP && tabs.iter().any(|&ix| self.can_duplicate(ix));
                let alone = front != MAIN && self.groups.groups_in(front).len() == 1;
                if !tabs.is_empty() && (copies || !alone) {
                    let look = self.look_near(w, false, cx);
                    let tabs = self.copies_of(tabs, copies, w, cx);
                    self.tabs_to_new_window(tabs, look, w, cx);
                }
            }
            EMPTY => {
                let look = self.look_near(w, false, cx);
                let group = self.add_window(look, w, cx);
                self.groups.focus_empty(group);
                self.activate(NO_EDITOR, w, cx);
            }
            COMPACT | COMPACT_ON | COMPACT_OFF => {
                let last = self.auxiliary.windows.last().map(|peer| peer.id);
                let Some(window) = self.number_of(w).or(last) else {
                    return;
                };
                let compact = match id {
                    COMPACT => !self.groups.is_compact(window),
                    id => id == COMPACT_ON,
                };
                self.groups.set_compact(window, compact);
                self.groups.widen_compact();
                cx.notify();
            }
            RESTORE => {
                let windows: Vec<_> = self.auxiliary.windows.iter().map(|peer| peer.id).collect();
                for window in windows {
                    self.leave_window(window, true, w, cx);
                }
            }
            FOCUS => {
                if let Some(window) = self.auxiliary.windows.last().map(|peer| peer.id) {
                    self.focus_group_at(self.groups.chosen_in(window), w, cx);
                }
            }
            RETURN if self.tabs.get(ix).is_some() && self.window_of_tab(ix) != MAIN => {
                let tabs = self.clicked_with(ix, w);
                self.put_tabs(&tabs, false, self.groups.home(), None, w, cx);
            }
            _ => {}
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_about_a_window_need_one() {
        for id in [MOVE, COPY, MOVE_GROUP, COPY_GROUP, EMPTY] {
            assert!(handles(id) && !needs_window(id));
        }
        for id in [RESTORE, COMPACT, COMPACT_ON, COMPACT_OFF, FOCUS, RETURN] {
            assert!(handles(id) && needs_window(id));
        }
        assert!(!handles("close"));
    }
}
