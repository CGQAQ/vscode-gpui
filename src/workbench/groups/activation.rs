//! A pane's close history includes inactive opens. It is distinct from the
//! global editor switcher's history of foreground visits.
use super::{Groups, Pane};
use std::collections::HashSet;

impl Pane {
    pub(super) fn activate(&mut self, slot: usize) {
        self.selected = slot;
        if let Some(&ix) = self.indices.get(slot)
            && self.mru.first() != Some(&ix)
        {
            self.mru.retain(|&tab| tab != ix);
            self.mru.insert(0, ix);
            self.chosen.clear();
        }
    }

    pub(super) fn add_inactive(&mut self, ix: usize) {
        self.mru.insert(1.min(self.mru.len()), ix);
    }

    pub(super) fn depart(&mut self, slot: usize, focus_recent: bool) {
        let active = slot == self.selected;
        let ix = self.indices[slot];
        self.remove(slot);
        self.mru.retain(|&tab| tab != ix);
        self.chosen.remove(ix);
        if active && !self.indices.is_empty() {
            let chosen = std::mem::take(&mut self.chosen);
            let recent = self
                .mru
                .first()
                .filter(|_| focus_recent)
                .and_then(|previous| self.indices.iter().position(|tab| tab == previous));
            self.activate(recent.unwrap_or(self.selected));
            self.chosen = chosen.beside(self.indices[self.selected]);
        }
    }
}

// Session entries can be missing, repeated, or refer to tabs that could
// not be recovered. Keep the current selection first and append survivors.
fn restore(active: Option<usize>, saved: &[usize], fallback: &[usize]) -> Vec<usize> {
    let mut remaining = fallback.iter().copied().collect::<HashSet<_>>();
    active
        .into_iter()
        .chain(saved.iter().chain(fallback).copied())
        .filter(|ix| remaining.remove(ix))
        .collect()
}

impl Groups {
    pub(in crate::workbench) fn set_focus_recent(&mut self, enabled: bool) {
        self.focus_recent = enabled;
    }

    pub(in crate::workbench) fn recent_editors(&self, group: usize) -> &[usize] {
        &self.panes[group].mru
    }

    pub(in crate::workbench) fn restore_recent_editors(&mut self, group: usize, order: &[usize]) {
        let pane = &mut self.panes[group];
        pane.mru = restore(
            pane.indices.get(pane.selected).copied(),
            order,
            &pane.indices,
        );
    }

    /// After a restart the editors of the group that was used last come first.
    pub(in crate::workbench) fn restore_visits(&mut self) {
        let groups = self.recent_groups().into_iter();
        self.recent = groups
            .flat_map(|group| self.panes[group].mru.clone())
            .collect();
    }

    pub(in crate::workbench) fn restore_recent_groups(&mut self, order: &[usize]) {
        let sorted = restore(Some(self.focused), order, &self.recent_groups());
        for (rank, group) in sorted.into_iter().rev().enumerate() {
            self.panes[group].last_focus = rank as u64 + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::editor_layout::Direction::Right;

    fn five_tabs() -> Groups {
        let mut g = Groups::default();
        for ix in 0..5 {
            g.sync(ix + 1, ix);
        }
        g
    }

    #[test]
    fn latest_editor_survives_closes_moves_pins_and_reorders() {
        let mut g = five_tabs();
        assert_eq!(g.removed(4), 3);
        g.sync(4, 0);
        g.sync(4, 3);
        g.set_pinned(2, true);
        assert!(g.move_active_to_group(0, 1));
        assert_eq!(g.recent_editors(0), [3, 0, 2, 1]);
        assert_eq!(g.removed(3), 0);
        assert_eq!(g.removed(0), 1);
        assert_eq!(g.recent_editors(0), [1, 0]);
        g.sync_background(4);
        assert_eq!(g.recent_editors(0), [1, 3, 2, 0]);
        assert!(g.split_tab(1, false));
        assert_eq!(g.selected(0), Some(3));
        assert_eq!(g.recent_editors(1), [1]);
        g.sync(4, 0);
        assert!(g.move_active_to_group(1, 1));
        assert_eq!(g.selected(0), Some(3));
        assert_eq!(g.recent_editors(1), [0, 1]);
        g.merge();
        assert_eq!(g.recent_editors(0), [0, 3, 2, 1]);
    }

    #[test]
    fn adjacent_mode_and_history_survive_setting_changes_and_inactive_closes() {
        let mut g = five_tabs();
        g.set_focus_recent(false);
        assert_eq!(g.removed(4), 3);
        g.sync(4, 0);
        assert_eq!(g.removed(0), 0);
        g.sync(3, 1);
        assert_eq!(g.removed(1), 1);
        assert_eq!(g.removed(1), 0);
        g.sync(4, 2);
        g.sync(4, 0);
        assert_eq!(g.removed(3), 0);
        g.set_focus_recent(true);
        assert_eq!(g.removed(0), 1);
    }

    #[test]
    fn restore_filters_stale_indices_and_keeps_empty_group_in_focus_history() {
        let mut g = five_tabs();
        g.restore_recent_editors(0, &[1, 1, 6, 3, 4]);
        assert_eq!(g.recent_editors(0), [4, 1, 3, 0, 2]);
        assert_eq!(g.removed(4), 1);
        assert!(g.add_empty(0, Right));
        assert!(g.add_empty(1, Right));
        assert!(g.move_to(0, 2));
        g.restore_recent_groups(&[1, 9, 1]);
        assert_eq!(g.recent_groups(), [2, 1, 0]);
        assert_eq!(g.removed(0), usize::MAX);
        assert_eq!(g.focused(), 1);
        assert!(g.close_empty(1));
        assert_eq!(g.selected(0), Some(0));
    }
}
