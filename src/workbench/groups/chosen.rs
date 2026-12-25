//! Tabs of a group that are chosen together. The one that shows is always one
//! of them. The choice ends when another tab shows, unless it was chosen too.
use super::{Groups, Pane};

/// The chosen tabs beside the one that shows.
#[derive(Default)]
pub(super) struct Chosen {
    others: Vec<usize>,
    /// Where a range starts, if that tab is still chosen.
    start: Option<usize>,
}

impl Chosen {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn remove(&mut self, ix: usize) {
        self.others.retain(|other| *other != ix);
        self.start = self.start.filter(|start| *start != ix);
    }

    /// The same choice when another tab shows.
    pub fn beside(mut self, front: usize) -> Self {
        self.others.retain(|other| *other != front);
        self
    }

    pub fn each(&mut self, change: impl FnMut(&mut usize)) {
        self.others
            .iter_mut()
            .chain(&mut self.start)
            .for_each(change);
    }
}

impl Pane {
    fn front(&self) -> Option<usize> {
        self.indices.get(self.selected).copied()
    }

    fn has_chosen(&self, ix: usize) -> bool {
        self.front() == Some(ix) || self.chosen.others.contains(&ix)
    }

    /// Show a tab, with these chosen beside it.
    fn choose(&mut self, ix: usize, others: Vec<usize>, start: Option<usize>) {
        if let Some(slot) = self.indices.iter().position(|tab| *tab == ix) {
            self.activate(slot);
            self.chosen = Chosen { others, start }.beside(ix);
        }
    }
}

impl Groups {
    fn pane_of(&mut self, ix: usize) -> Option<(usize, &mut Pane)> {
        let ix = self.outer(ix);
        let (group, _) = self.locate(ix)?;
        Some((ix, &mut self.panes[group]))
    }

    /// Whether a tab of a group is one of several chosen ones.
    pub(in crate::workbench) fn is_chosen(&self, group: usize, ix: usize) -> bool {
        let pane = self.panes.get(group);
        pane.is_some_and(|pane| !pane.chosen.others.is_empty() && pane.has_chosen(ix))
    }

    /// The tabs that a command about this one is about: all chosen ones if it
    /// is one of them. It comes first, and then the others from left to right.
    pub(in crate::workbench) fn together(&self, ix: usize) -> Vec<usize> {
        let ix = self.outer(ix);
        let group = self.group_of(ix).filter(|group| self.is_chosen(*group, ix));
        let tabs = group.map_or(&[][..], |group| self.indices(group));
        let others = tabs.iter().copied().filter(|other| {
            *other != ix && group.is_some_and(|group| self.panes[group].has_chosen(*other))
        });
        [ix].into_iter().chain(others).collect()
    }

    /// Tabs as they are on the screen: by their groups, from left to right.
    pub(in crate::workbench) fn in_order(&self, tabs: &[usize]) -> Vec<usize> {
        let mut tabs = tabs.to_vec();
        tabs.sort_by_key(|ix| self.locate(*ix));
        tabs
    }

    /// Take a tab in, which shows then, or take it out. The last one stays.
    pub(in crate::workbench) fn toggle_chosen(&mut self, ix: usize) {
        let Some((ix, pane)) = self.pane_of(ix) else {
            return;
        };
        let Some(front) = pane.front() else { return };
        if !pane.has_chosen(ix) {
            let mut others = std::mem::take(&mut pane.chosen).others;
            others.push(front);
            return pane.choose(ix, others, Some(ix));
        }
        if ix != front {
            return pane.chosen.remove(ix);
        }
        // The one that was used last shows instead.
        let used = |tab: &&usize| pane.chosen.others.contains(tab);
        if let Some(&next) = pane.mru.iter().find(used) {
            pane.chosen.remove(ix);
            let chosen = std::mem::take(&mut pane.chosen);
            pane.choose(next, chosen.others, chosen.start);
        }
    }

    /// Choose every tab from the start of the range to this one, which shows
    /// then. Tabs that are `hidden` stay out.
    pub(in crate::workbench) fn choose_to(&mut self, ix: usize, hidden: &[usize]) {
        let Some((ix, pane)) = self.pane_of(ix) else {
            return;
        };
        let Some(front) = pane.front() else { return };
        let start = pane.chosen.start.filter(|start| pane.has_chosen(*start));
        let start = start.unwrap_or(front);
        let at = |ix| pane.indices.iter().position(|tab| *tab == ix);
        let (Some(from), Some(to)) = (at(start), at(ix)) else {
            return;
        };
        let mut chosen = pane.chosen.others.clone();
        chosen.push(front);
        // The range turns around its start. What is chosen right beside that
        // on the other side leaves.
        let (before, after) = (&pane.indices[..from], &pane.indices[from + 1..]);
        let leaves: Vec<_> = match from < to {
            true => before.iter().rev().copied().collect(),
            false => after.to_vec(),
        };
        for tab in leaves.into_iter().take_while(|tab| pane.has_chosen(*tab)) {
            chosen.retain(|other| *other != tab);
        }
        for tab in &pane.indices[from.min(to)..=from.max(to)] {
            if !chosen.contains(tab) && !hidden.contains(tab) {
                chosen.push(*tab);
            }
        }
        pane.choose(ix, chosen, Some(start));
    }

    /// Show the first of these tabs of one group, with the others chosen.
    pub(in crate::workbench) fn choose_all(&mut self, tabs: &[usize]) {
        if let Some(&first) = tabs.first()
            && let Some((_, pane)) = self.pane_of(first)
        {
            let start = pane.chosen.start.filter(|start| tabs.contains(start));
            pane.choose(first, tabs.to_vec(), start);
        }
    }

    /// The tab was opened by itself. If it shows, it stays the only chosen one.
    pub(in crate::workbench) fn choose_alone(&mut self, ix: usize) {
        if let Some((ix, pane)) = self.pane_of(ix)
            && pane.front() == Some(ix)
        {
            pane.chosen.clear();
        }
    }

    /// The choice ends in every group of the window that lost the focus.
    pub(in crate::workbench) fn end_choices(&mut self) {
        let window = self.window_of(self.focused);
        for group in 0..self.panes.len() {
            if group != self.focused && self.window_of(group) == window {
                self.panes[group].chosen.clear();
            }
        }
    }

    /// Put a tab at a place of its own strip, where it adopts whether that is
    /// pinned. What shows stays.
    pub(in crate::workbench) fn reorder(&mut self, ix: usize, slot: usize) {
        self.changes();
        if let Some((group, position)) = self.locate(ix) {
            self.panes[group].reorder(position, slot);
        }
    }

    /// Put tabs into a group in this order, before the first one of `after`
    /// that stays there. Their pins stay as well. The group has an id because
    /// others can close, which changes the numbers.
    pub(in crate::workbench) fn insert_all(&mut self, tabs: &[usize], id: u64, after: &[usize]) {
        for &ix in tabs {
            let Some(group) = self.with_id(id) else {
                return;
            };
            let pinned = self.is_pinned(ix);
            let next = after.iter().find(|next| {
                let stays = !tabs.contains(next) && self.group_of(**next) == Some(group);
                stays && self.is_pinned(**next) == pinned
            });
            let next = next.and_then(|next| self.locate(*next));
            let end = match pinned {
                true => self.pinned_count(group),
                false => self.indices(group).len(),
            };
            self.insert_at(ix, group, next.map_or(end, |(_, slot)| slot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::editor_layout::Direction::Right;

    fn tabs(count: usize) -> Groups {
        let mut groups = Groups::default();
        for ix in 0..count {
            groups.sync(ix + 1, ix);
        }
        groups.sync(count, 0);
        groups
    }

    /// The tab that shows in a group, and the chosen ones from left to right.
    fn chosen(g: &Groups, group: usize) -> (Option<usize>, Vec<usize>) {
        let shown = g.selected(group);
        let tabs = shown.map_or(vec![], |ix| g.in_order(&g.together(ix)));
        (shown, tabs)
    }

    #[test]
    fn a_click_takes_one_tab_in_or_out() {
        let mut g = tabs(5);
        assert_eq!(chosen(&g, 0), (Some(0), vec![0]));
        assert!(!g.is_chosen(0, 0));
        g.toggle_chosen(3);
        g.toggle_chosen(1);
        assert_eq!(chosen(&g, 0), (Some(1), vec![0, 1, 3]));
        assert_eq!(g.together(3), [3, 0, 1]);
        assert_eq!(g.together(4), [4]);
        assert!(g.is_chosen(0, 1) && g.is_chosen(0, 0) && !g.is_chosen(0, 4));
        // The one that shows leaves, so the last one before it shows.
        g.toggle_chosen(1);
        assert_eq!(chosen(&g, 0), (Some(3), vec![0, 3]));
        g.toggle_chosen(0);
        g.toggle_chosen(3);
        assert_eq!(chosen(&g, 0), (Some(3), vec![3]));
    }

    #[test]
    fn a_range_turns_around_its_start() {
        let mut g = tabs(7);
        g.toggle_chosen(3);
        g.choose_to(5, &[]);
        assert_eq!(chosen(&g, 0), (Some(5), vec![0, 3, 4, 5]));
        g.choose_to(2, &[]);
        assert_eq!(chosen(&g, 0), (Some(2), vec![0, 2, 3]));
        // Without a start it is the tab that shows.
        g.sync(7, 6);
        g.choose_to(4, &[5]);
        assert_eq!(chosen(&g, 0), (Some(4), vec![4, 6]));
    }

    #[test]
    fn another_tab_or_group_ends_the_choice() {
        let mut g = tabs(4);
        g.toggle_chosen(2);
        g.sync(4, 2);
        assert_eq!(chosen(&g, 0), (Some(2), vec![0, 2]));
        g.choose_all(&[0, 2]);
        assert_eq!(chosen(&g, 0), (Some(0), vec![0, 2]));
        g.choose_alone(2);
        assert_eq!(chosen(&g, 0), (Some(0), vec![0, 2]));
        g.choose_alone(0);
        assert_eq!(chosen(&g, 0), (Some(0), vec![0]));
        g.toggle_chosen(2);
        g.sync(4, 3);
        assert_eq!(chosen(&g, 0), (Some(3), vec![3]));
        // A group beside it takes the focus.
        g.toggle_chosen(1);
        assert!(g.add_empty(0, Right));
        assert_eq!(chosen(&g, 0), (Some(1), vec![1, 3]));
        g.end_choices();
        assert_eq!(chosen(&g, 0), (Some(1), vec![1]));
        g.sync(4, 1);
        g.toggle_chosen(2);
        g.end_choices();
        assert_eq!(chosen(&g, 0), (Some(2), vec![1, 2]));
    }

    #[test]
    fn closed_and_moved_tabs_leave_the_others_chosen() {
        let mut g = tabs(6);
        for ix in [2, 3, 5] {
            g.toggle_chosen(ix);
        }
        g.removed(1);
        assert_eq!(chosen(&g, 0), (Some(4), vec![0, 1, 2, 4]));
        // The one that shows closes, and the one before it follows.
        g.removed(4);
        assert_eq!(chosen(&g, 0), (Some(2), vec![0, 1, 2]));
        g.set_pinned(1, true);
        assert_eq!(g.indices(0), [1, 0, 2, 3]);
        g.reorder(2, 3);
        assert_eq!(g.indices(0), [1, 0, 3, 2]);
        assert_eq!(chosen(&g, 0), (Some(2), vec![1, 0, 2]));
        assert!(g.split_tab(0, false));
        assert_eq!(chosen(&g, 0), (Some(2), vec![1, 2]));
        assert_eq!(chosen(&g, 1), (Some(0), vec![0]));
    }

    #[test]
    fn several_tabs_move_in_their_order() {
        let mut g = tabs(6);
        let mut put = |tabs: &[usize], slot: usize| {
            let after = g.indices(0)[slot..].to_vec();
            g.insert_all(tabs, g.id(0), &after);
            g.indices(0).to_vec()
        };
        assert_eq!(put(&[1, 4], 3), [0, 2, 1, 4, 3, 5]);
        assert_eq!(put(&[0, 1, 5], 6), [2, 4, 3, 0, 1, 5]);
        assert_eq!(put(&[0, 5], 0), [0, 5, 2, 4, 3, 1]);
        // A gap between two that go there themselves.
        assert_eq!(put(&[5, 2], 2), [0, 5, 2, 4, 3, 1]);
    }

    #[test]
    fn pins_stay_and_the_source_can_close() {
        let mut g = tabs(6);
        g.split_tab(5, false);
        g.move_to(4, 1);
        for ix in [4, 0, 2] {
            g.set_pinned(ix, true);
        }
        assert_eq!(g.indices(0), [0, 2, 1, 3]);
        assert_eq!(g.indices(1), [4, 5]);
        g.insert_all(&[0, 2, 1, 3], g.id(1), &[5]);
        // The group on the left is gone now.
        assert_eq!((g.len(), g.pinned_count(0)), (1, 3));
        assert_eq!(g.indices(0), [4, 0, 2, 1, 3, 5]);
    }
}
