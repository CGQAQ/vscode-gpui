//! Groups in several windows. All of them are in one list: first the grid of
//! the main window, then the grids of the others, last the group above. The
//! layout in `Groups` belongs to the window in front, which has the focus or is
//! being drawn. The layouts of the others wait here.
use super::{Groups, Layout, Pane};
use crate::workbench::editor_layout::Direction;
use std::{
    cmp::Reverse,
    mem::{replace, swap, take},
    ops::Range,
};

/// The number of the main window.
pub(in crate::workbench) const MAIN: u64 = 0;

/// The groups of one window beside each other. What is after `compact` is in
/// `Groups` while the window is in front.
pub(super) struct Grid {
    window: u64,
    /// It has a title and one editor, and nothing else.
    compact: bool,
    len: usize,
    layout: Layout,
    single_stacked: bool,
    wrapped_root: bool,
    maximized: bool,
    expanded: bool,
}

impl Grid {
    fn new(window: u64) -> Self {
        Self {
            window,
            compact: false,
            len: 1,
            layout: Layout::Leaf,
            single_stacked: true,
            wrapped_root: false,
            maximized: false,
            expanded: false,
        }
    }
}

pub(super) struct Grids {
    all: Vec<Grid>,
    front: usize,
    /// A window is being drawn, so nothing may change.
    looking: bool,
}

/// What `look_back` returns to.
#[must_use]
pub(in crate::workbench) struct Sight {
    focused: usize,
    changed: bool,
    before: bool,
}

impl Sight {
    /// Whether another group has the focus meanwhile.
    pub(in crate::workbench) fn changed(&self) -> bool {
        self.changed
    }
}

/// How the groups of a window are arranged, counted from 0.
pub(in crate::workbench) struct Plan {
    /// Their numbers among the groups of all windows.
    pub groups: Range<usize>,
    pub layout: Layout,
    pub stacked: bool,
    pub maximized: bool,
    pub focused: usize,
    /// The one with the latest focus is the first.
    pub recent: Vec<usize>,
    pub empty: Vec<usize>,
    pub locked: Vec<usize>,
}

impl Default for Grids {
    fn default() -> Self {
        Self {
            all: vec![Grid::new(MAIN)],
            front: 0,
            looking: false,
        }
    }
}

impl Groups {
    /// All groups but the one above.
    pub(in crate::workbench) fn columns(&self) -> usize {
        self.panes.len() - usize::from(self.above)
    }

    /// The groups of the window in front.
    pub(in crate::workbench) fn grid(&self) -> Range<usize> {
        self.grid_at(self.grids.front)
    }

    fn grid_at(&self, at: usize) -> Range<usize> {
        let Grids { all, front, .. } = &self.grids;
        let lens = |grids: &[Grid]| grids.iter().map(|grid| grid.len).sum::<usize>();
        if at <= *front {
            let start = lens(&all[..at]);
            let end = match at == *front {
                true => self.columns() - lens(&all[at + 1..]),
                false => start + all[at].len,
            };
            return start..end;
        }
        let end = self.columns() - lens(&all[at + 1..]);
        end - all[at].len..end
    }

    /// The group above is in the main window.
    fn grid_of(&self, group: usize) -> usize {
        let mut all = 0..self.grids.all.len();
        all.find(|&at| self.grid_at(at).contains(&group))
            .unwrap_or(0)
    }

    pub(in crate::workbench) fn window_of(&self, group: usize) -> u64 {
        self.grids.all[self.grid_of(group)].window
    }

    pub(in crate::workbench) fn is_compact(&self, window: u64) -> bool {
        let at = self.find_window(window);
        at.is_some_and(|at| self.grids.all[at].compact)
    }

    pub(in crate::workbench) fn set_compact(&mut self, window: u64, compact: bool) {
        self.changes();
        if let Some(at) = self.find_window(window).filter(|&at| at > 0) {
            self.grids.all[at].compact = compact;
        }
    }

    /// A compact window has room for one editor. It is an ordinary one as soon
    /// as there are more.
    pub(in crate::workbench) fn widen_compact(&mut self) {
        for at in 1..self.grids.all.len() {
            let groups = self.grid_at(at);
            let several = groups.len() > 1 || self.indices(groups.start).len() > 1;
            self.grids.all[at].compact &= !several;
        }
    }

    /// Move a border between two groups.
    pub(in crate::workbench) fn resize_at(&mut self, gap: usize, value: f32) {
        let at = self.grid_of(gap);
        let first = self.grid_at(at).start;
        let layout = match at == self.grids.front {
            true => &mut self.layout,
            false => &mut self.grids.all[at].layout,
        };
        layout.resize(gap - first, value);
    }

    /// The border opposite of one, if four groups are in two rows and two
    /// columns. These two move together while they are in one line.
    pub(in crate::workbench) fn twin_of(&self, gap: usize) -> Option<usize> {
        let at = self.grid_of(gap);
        let first = self.grid_at(at).start;
        let layout = match at == self.grids.front {
            true => &self.layout,
            false => &self.grids.all[at].layout,
        };
        Some(layout.twin_of(gap - first)? + first)
    }

    /// The next group in a direction as the window in front shows them.
    pub(in crate::workbench) fn toward(
        &self,
        group: usize,
        extent: [f32; 2],
        side: Direction,
        wrap: bool,
    ) -> Option<usize> {
        let grid = self.grid();
        let from = group
            .checked_sub(grid.start)
            .filter(|_| grid.contains(&group))?;
        let recent = self.recent_groups().into_iter();
        let recent: Vec<_> = recent.map(|group| group - grid.start).collect();
        let next = (self.layout).directional_neighbor(from, extent, side, wrap, &recent)?;
        Some(next + grid.start)
    }

    /// The window that has the focus or is being drawn.
    pub(in crate::workbench) fn front_window(&self) -> u64 {
        self.grids.all[self.grids.front].window
    }

    fn find_window(&self, window: u64) -> Option<usize> {
        let mut all = self.grids.all.iter();
        all.position(|grid| grid.window == window)
    }

    pub(in crate::workbench) fn windows(&self) -> impl Iterator<Item = u64> + '_ {
        self.grids.all.iter().map(|grid| grid.window)
    }

    /// The groups beside each other in a window. It is empty for a window that
    /// has none.
    pub(in crate::workbench) fn groups_in(&self, window: u64) -> Range<usize> {
        let at = self.find_window(window);
        at.map_or(0..0, |at| self.grid_at(at))
    }

    /// The group that has the focus once this window has it.
    pub(in crate::workbench) fn chosen_in(&self, window: u64) -> usize {
        let above = self.above().filter(|_| window == MAIN);
        let groups = self.groups_in(window).chain(above);
        self.latest(groups).unwrap_or(self.focused)
    }

    /// The group of the main window that had the focus last, without the one
    /// above the others.
    pub(in crate::workbench) fn home(&self) -> usize {
        self.latest(self.groups_in(MAIN)).unwrap_or(0)
    }

    /// The groups of all windows. Those of the window in front come first,
    /// and in each window the one with the latest focus.
    pub(in crate::workbench) fn recent_everywhere(&self) -> Vec<usize> {
        let seen = |group: usize| self.panes[group].last_focus;
        let mut grids: Vec<_> = (0..self.grids.all.len()).collect();
        grids.sort_by_key(|&at| {
            let last = self.grid_at(at).map(seen).max();
            (at != self.grids.front, Reverse(last))
        });
        let groups = |at: usize| {
            let mut groups: Vec<_> = self.grid_at(at).collect();
            groups.sort_by_key(|&group| Reverse(seen(group)));
            groups
        };
        grids.into_iter().flat_map(groups).collect()
    }

    pub(super) fn latest(&self, groups: impl Iterator<Item = usize>) -> Option<usize> {
        groups.min_by_key(|&group| Reverse(self.panes[group].last_focus))
    }

    /// How many groups share the window of this one, with itself.
    pub(super) fn beside(&self, group: usize) -> usize {
        self.grid_at(self.grid_of(group)).len()
    }

    /// Whether another group covers the whole window of this one.
    pub(in crate::workbench) fn hides(&self, group: usize) -> bool {
        if self.is_above(group) {
            return false;
        }
        let at = self.grid_of(group);
        if at == self.grids.front {
            return self.maximized() && group != self.main();
        }
        self.grids.all[at].maximized && self.latest(self.grid_at(at)) != Some(group)
    }

    fn exchange(&mut self, at: usize) {
        let grid = &mut self.grids.all[at];
        swap(&mut self.layout, &mut grid.layout);
        swap(&mut self.single_stacked, &mut grid.single_stacked);
        swap(&mut self.wrapped_root, &mut grid.wrapped_root);
        swap(&mut self.maximized, &mut grid.maximized);
        swap(&mut self.expanded, &mut grid.expanded);
    }

    fn face(&mut self, at: usize) {
        let front = self.grids.front;
        if at != front {
            self.grids.all[front].len = self.grid().len();
            self.exchange(front);
            self.grids.front = at;
            self.exchange(at);
        }
    }

    /// Bring the window of a group to the front. The focus follows.
    pub(super) fn face_group(&mut self, group: usize) {
        self.face(self.grid_of(group));
    }

    /// See everything as if this window had the focus, until `look_back`.
    /// `Workbench::seen_from` does both.
    pub(in crate::workbench) fn look_at(&mut self, window: u64) -> Sight {
        let group = match window == self.front_window() {
            true => self.focused,
            false => self.chosen_in(window),
        };
        self.face_group(group);
        Sight {
            changed: group != self.focused,
            focused: replace(&mut self.focused, group),
            before: replace(&mut self.grids.looking, true),
        }
    }

    pub(in crate::workbench) fn look_back(&mut self, sight: Sight) {
        self.grids.looking = sight.before;
        self.return_to(sight.focused);
    }

    /// Whether a window is being drawn.
    pub(in crate::workbench) fn looking(&self) -> bool {
        self.grids.looking
    }

    /// Everything that moves tabs, groups or the focus starts with this.
    pub(super) fn changes(&self) {
        debug_assert!(!self.grids.looking, "groups change while a window is drawn");
    }

    fn return_to(&mut self, focused: usize) {
        self.face_group(focused);
        self.focused = focused;
    }

    /// Another window with an empty group.
    pub(in crate::workbench) fn add_window(&mut self, window: u64) -> usize {
        self.changes();
        let group = self.columns();
        self.grids.all.push(Grid::new(window));
        self.panes.insert(group, Pane::default());
        self.focused += usize::from(self.above && self.focused == group);
        group
    }

    /// A window without tabs goes. The focus returns to the group that had it
    /// before.
    pub(in crate::workbench) fn remove_window(&mut self, window: u64) -> bool {
        self.changes();
        let Some(at) = self.find_window(window).filter(|&at| at > 0) else {
            return false;
        };
        let gone = self.grid_at(at);
        debug_assert!(gone.clone().all(|group| self.indices(group).is_empty()));
        let left = (0..self.panes.len()).filter(|group| !gone.contains(group));
        let focus = match gone.contains(&self.focused) {
            true => self.latest(left).unwrap_or(0),
            false => self.focused,
        };
        self.return_to(focus);
        self.panes.drain(gone.clone());
        self.grids.all.remove(at);
        self.grids.front -= usize::from(self.grids.front > at);
        self.focused -= if focus >= gone.end { gone.len() } else { 0 };
        true
    }

    /// Whether other windows have groups too.
    pub(super) fn shares(&self) -> bool {
        self.grids.all.len() > 1
    }

    /// Run something on the groups of one window as if there were no others. It
    /// counts them from 0. The focus comes along if `follow` says so.
    pub(super) fn alone<R>(
        &mut self,
        group: usize,
        follow: bool,
        run: impl FnOnce(&mut Self, usize) -> R,
    ) -> R {
        self.changes();
        let at = self.grid_of(group);
        let focus = self.panes[self.focused].id;
        let away = at != self.grid_of(self.focused);
        self.face(at);
        let own = self.grid();
        let above = self.above && at == 0;
        let mut after = self.panes.split_off(own.end);
        let top = after.pop_if(|_| above);
        let panes = self.panes.split_off(own.start);
        let mut before = replace(&mut self.panes, panes);
        self.panes.extend(top);
        let covered = replace(&mut self.above, above);
        let grids = take(&mut self.grids);
        self.focused = match away {
            true => self.latest(0..self.columns()).unwrap_or(0),
            false => self.position(focus),
        };
        let first = self.panes[self.focused].id;

        let group = match self.above && group >= own.end {
            true => self.panes.len() - 1,
            false => group - own.start,
        };
        let outcome = run(self, group);

        let chosen = self.panes[self.focused].id;
        let top = self.panes.pop_if(|_| self.above);
        before.append(&mut self.panes);
        before.append(&mut after);
        self.panes = before;
        self.above = if above { top.is_some() } else { covered };
        self.panes.extend(top);
        self.grids = grids;
        let moved = away && follow && chosen != first;
        self.focused = self.position(if away && !moved { focus } else { chosen });
        if moved {
            self.record_group_focus();
        }
        self.face_group(self.focused);
        outcome
    }

    pub(in crate::workbench) fn main_plan(&self) -> Plan {
        self.plan_at(0)
    }

    pub(in crate::workbench) fn plan(&self, window: u64) -> Option<Plan> {
        self.find_window(window).map(|at| self.plan_at(at))
    }

    fn plan_at(&self, at: usize) -> Plan {
        let groups = self.grid_at(at);
        let grid = &self.grids.all[at];
        let (layout, single, wrapped, maximized) = match at == self.grids.front {
            true => (
                &self.layout,
                self.single_stacked,
                self.wrapped_root,
                self.maximized,
            ),
            false => (
                &grid.layout,
                grid.single_stacked,
                grid.wrapped_root,
                grid.maximized,
            ),
        };
        let mut recent: Vec<_> = (0..groups.len()).collect();
        recent.sort_by_key(|group| Reverse(self.panes[groups.start + group].last_focus));
        let own = |pane: fn(&Pane) -> bool| {
            let own = (0..groups.len()).filter(|group| pane(&self.panes[groups.start + group]));
            own.collect()
        };
        Plan {
            stacked: super::root_stacked(layout, single, wrapped),
            layout: layout.clone(),
            maximized,
            focused: match groups.contains(&self.focused) {
                true => self.focused - groups.start,
                false => recent[0],
            },
            empty: own(|pane| pane.reserved && pane.indices.is_empty()),
            locked: own(|pane| pane.locked),
            recent,
            groups,
        }
    }

    /// Give a new window its groups. `first` is the only one so far.
    pub(in crate::workbench) fn arrange(&mut self, first: usize, layout: Layout, stacked: bool) {
        self.alone(first, false, |groups, _| {
            groups.apply_layout(layout, stacked)
        });
    }

    /// Show a tab in its group without giving it the focus.
    pub(in crate::workbench) fn show(&mut self, ix: usize) {
        if let Some((group, slot)) = self.locate(ix) {
            self.panes[group].activate(slot);
        }
    }

    /// Restore which groups of a window were used last.
    pub(in crate::workbench) fn recall_order(&mut self, first: usize, order: &[usize]) {
        for (rank, group) in order.iter().rev().enumerate() {
            if let Some(pane) = self.panes.get_mut(first + group) {
                pane.last_focus = rank as u64 + 1;
            }
        }
    }

    pub(in crate::workbench) fn maximize_in(&mut self, first: usize, maximized: bool) {
        let at = self.grid_of(first);
        let several = self.grid_at(at).len() > 1;
        match at == self.grids.front {
            true => self.maximized = maximized && several,
            false => self.grids.all[at].maximized = maximized && several,
        }
    }

    fn position(&self, id: super::Id) -> usize {
        let mut panes = self.panes.iter();
        panes.position(|pane| pane.id == id).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::{Down, Left, Right, Up};

    /// Two groups in the main window, and one in each of the windows 7 and 9.
    fn three_windows() -> Groups {
        let mut g = Groups::default();
        g.sync(4, 0);
        g.split_tab(1, false);
        for (window, ix) in [(7, 2), (9, 3)] {
            let group = g.add_window(window);
            assert!(g.insert_at(ix, group, 0));
        }
        assert_eq!((g.len(), g.focused()), (4, 3));
        g
    }

    fn tabs(g: &Groups, window: u64) -> Vec<Vec<usize>> {
        let groups = g.groups_in(window);
        groups.map(|group| g.indices(group).to_vec()).collect()
    }

    #[test]
    fn the_box_over_the_editors_belongs_to_the_main_window() {
        let mut g = three_windows();
        let above = g.focus_above();
        assert_eq!((above, g.front_window()), (4, MAIN));
        g.insert_copy(4, above, 0, false);
        g.insert_copy(5, above, 1, false);
        g.sync(6, 4);
        // All of its tabs go to a window.
        let group = g.add_window(11);
        assert_eq!((group, g.above()), (4, Some(5)));
        assert!(g.insert_at(4, group, 0) && g.above().is_some());
        assert!(g.insert_at(5, group, 1) && g.above().is_none());
        assert_eq!((tabs(&g, 11), g.front_window()), (vec![vec![4, 5]], 11));
        assert_eq!(tabs(&g, 0), [vec![0], vec![1]]);
    }

    #[test]
    fn the_last_used_window_takes_a_file_first() {
        let mut g = three_windows();
        assert_eq!(g.recent_everywhere(), [3, 2, 1, 0]);
        // The window in front counts more than what was used last elsewhere.
        g.sync(4, 0);
        assert_eq!(g.recent_everywhere(), [0, 1, 3, 2]);
        g.sync(4, 2);
        g.sync(4, 1);
        assert_eq!(g.recent_everywhere(), [1, 0, 2, 3]);
    }

    #[test]
    fn a_locked_window_stays_without_editors() {
        let mut g = Groups::default();
        g.sync(1, 0);
        let group = g.add_window(7);
        assert!(g.add_empty(group, Right) && g.close_empty(group + 1));
        // The only group of a window can be locked too, and of the main one.
        for group in [0, group] {
            g.set_locked(group, true);
            assert!(g.locked(group));
        }
        g.set_locked(0, false);
        g.position_in(1, 2, 0);
        g.sync(2, crate::workbench::NO_EDITOR);
        g.place_column(1, 0, false);
        assert_eq!((g.len(), g.focused()), (2, 0));
        assert_eq!((g.indices(0), g.locked(1)), (&[0, 1][..], true));
    }

    #[test]
    fn a_window_comes_back_with_its_groups() {
        let mut g = three_windows();
        assert!(g.add_empty(3, Right));
        let plan = g.plan(9).unwrap();
        assert_eq!((plan.groups, plan.focused), (3..5, 1));
        assert_eq!((plan.recent, plan.empty), (vec![1, 0], vec![1]));
        let main = g.main_plan();
        assert_eq!((main.groups, main.layout.count()), (0..2, 2));

        let mut g = Groups::default();
        g.sync(1, 0);
        let first = g.add_window(3);
        g.arrange(first, plan.layout, plan.stacked);
        g.restore_tab(first, 1);
        g.restore_tab(first + 1, 2);
        g.show(1);
        g.recall_order(first, &[1, 0]);
        g.maximize_in(first, true);
        assert_eq!((g.focused(), tabs(&g, 3)), (0, vec![vec![1], vec![2]]));
        assert_eq!(g.chosen_in(3), first + 1);
        assert!(g.hides(first) && !g.hides(first + 1) && !g.maximized());
    }

    #[test]
    fn each_window_has_a_grid_of_its_own() {
        let mut g = three_windows();
        assert_eq!(g.windows().collect::<Vec<_>>(), [0, 7, 9]);
        assert_eq!(
            (g.groups_in(0), g.groups_in(7), g.groups_in(8)),
            (0..2, 2..3, 0..0)
        );
        assert_eq!((g.front_window(), g.grid(), g.split()), (9, 3..4, false));
        g.sync(4, 2);
        assert_eq!(
            (g.front_window(), g.window_of(1), g.window_of(3)),
            (7, 0, 9)
        );
        assert!(g.add_empty(2, Down) && g.split());
        assert_eq!(
            (g.groups_in(0), g.groups_in(7), g.groups_in(9)),
            (0..2, 2..4, 4..5)
        );
        assert_eq!((g.focused(), g.layout.root()), (3, (true, 0.5)));
        // Columns count through all windows.
        assert_eq!(
            (g.indices(4), g.existing_column(4, false)),
            (&[3][..], Some(4))
        );
        g.select_group(0);
        assert_eq!((g.front_window(), g.layout.root()), (0, (false, 0.5)));
        assert_eq!(g.existing_column(-2, false), Some(1));
    }

    #[test]
    fn a_window_is_seen_as_if_it_had_the_focus() {
        let mut g = three_windows();
        g.sync(4, 0);
        g.set_maximized(true);
        assert!(g.hides(1) && !g.hides(2) && !g.hides(0));
        let back = g.look_at(9);
        assert_eq!(
            (g.focused(), g.front_window(), g.maximized()),
            (3, 9, false)
        );
        assert!(g.hides(1) && !g.hides(0));
        g.look_back(back);
        assert_eq!((g.focused(), g.front_window(), g.maximized()), (0, 0, true));
        // The group above belongs to the main window.
        g.focus_above();
        g.position_new(4, 5);
        g.sync(5, 4);
        assert_eq!((g.above(), g.focused(), g.main()), (Some(4), 4, 0));
        g.sync(5, 2);
        assert_eq!((g.chosen_in(MAIN), g.above(), g.main()), (4, Some(4), 2));
        let group = g.add_window(11);
        assert_eq!((group, g.above(), g.indices(5)), (4, Some(5), &[4][..]));
        g.remove_window(11);
        assert_eq!((g.above(), g.focused(), g.front_window()), (Some(4), 2, 7));
    }

    #[test]
    #[should_panic = "groups change while a window is drawn"]
    fn nothing_moves_while_a_window_is_seen() {
        let mut g = three_windows();
        let _sight = g.look_at(7);
        g.sync(4, 0);
    }

    #[test]
    fn closing_in_one_window_leaves_the_focus_in_another() {
        let mut g = three_windows();
        g.sync(4, 3);
        assert!(g.add_empty(0, Up));
        assert_eq!((g.focused(), g.front_window()), (0, 0));
        g.sync(4, 3);
        assert_eq!(g.focused(), 4);
        // Both groups of the main window join, since one is empty now.
        assert_eq!(g.removed(0), 2);
        assert_eq!((tabs(&g, 0), g.focused()), (vec![vec![], vec![0]], 3));
        assert_eq!((g.front_window(), g.selected(3)), (9, Some(2)));
        // The window goes with its last tab.
        assert_eq!(g.removed(2), usize::MAX);
        assert_eq!((g.focused(), g.front_window(), g.len()), (0, 0, 3));
        assert!(!g.remove_window(MAIN));
        assert_eq!(g.windows().collect::<Vec<_>>(), [0, 7]);
    }

    #[test]
    fn an_empty_window_stays_if_empty_groups_do() {
        let mut g = three_windows();
        g.set_close_empty(false);
        g.set_compact(9, true);
        assert!(g.is_compact(9) && !g.is_compact(7));
        assert_eq!((g.removed(3), g.len()), (2, 3));
        assert_eq!(g.removed(2), usize::MAX);
        assert_eq!((tabs(&g, 7), g.front_window()), (vec![vec![]], 7));
        assert!(!g.close_empty(0) && g.close_empty(2));
        assert_eq!((g.len(), g.front_window()), (2, 0));
    }

    #[test]
    fn a_compact_window_is_an_ordinary_one_with_two_editors() {
        let mut g = three_windows();
        g.set_compact(7, true);
        g.set_compact(9, true);
        g.set_compact(MAIN, true);
        assert!(!g.is_compact(MAIN));
        g.widen_compact();
        assert!(g.is_compact(7) && g.is_compact(9));
        assert!(g.insert_at(0, 2, 0) && g.add_empty(g.groups_in(9).start, Right));
        g.widen_compact();
        assert!(!g.is_compact(7) && !g.is_compact(9));
    }

    #[test]
    fn a_tab_without_a_group_lands_where_the_focus_is() {
        let mut g = three_windows();
        g.position_new(4, 5);
        g.sync(6, 4);
        assert_eq!((g.group_of(4), g.group_of(5)), (Some(3), Some(3)));
        assert_eq!((tabs(&g, 0), g.focused()), (vec![vec![0], vec![1]], 3));
    }

    #[test]
    fn a_new_group_takes_the_focus_to_its_window() {
        let mut g = three_windows();
        g.insert_copy(4, 3, 1, false);
        g.sync(5, 0);
        assert!(g.split_tab(4, true));
        assert_eq!(
            (g.front_window(), g.focused(), g.groups_in(9)),
            (9, 4, 3..5)
        );
        assert_eq!(
            (tabs(&g, 9), g.recent_groups()),
            (vec![vec![3], vec![4]], vec![4, 3])
        );
        assert_eq!(g.removed(0), 3);
        assert_eq!((g.front_window(), g.focused()), (9, 3));
    }

    #[test]
    fn a_new_layout_changes_only_the_window_in_front() {
        let mut g = three_windows();
        let mut columns = Layout::Leaf;
        columns.divide(0, false);
        columns.divide(0, false);
        g.sync(4, 2);
        g.apply_layout(columns.clone(), false);
        assert_eq!((g.groups_in(7), g.groups_in(9)), (2..5, 5..6));
        assert_eq!((g.layout.clone(), g.focused()), (columns, 2));
        g.merge();
        assert_eq!((g.len(), g.groups_in(9), g.indices(3)), (4, 3..4, &[3][..]));
        let mut all = g.clear();
        all.sort();
        assert_eq!((all, g.len()), (vec![0, 1, 2, 3], 1));
    }

    /// The same steps in a workbench with one window and in the middle one of
    /// three have the same result.
    #[test]
    fn other_windows_make_no_difference() {
        const OTHERS: usize = 3;
        let mut seed = 7_u32;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % below
        };
        for _ in 0..300 {
            let mut one = Groups::default();
            one.sync(1, 0);
            let mut many = Groups::default();
            many.sync(OTHERS + 1, 0);
            many.split_tab(1, true);
            for (window, ix) in [(1, OTHERS), (2, 2)] {
                let group = many.add_window(window);
                assert!(many.insert_at(ix, group, 0));
            }
            many.sync(OTHERS + 1, OTHERS);
            let close = random(2) == 0;
            one.set_close_empty(close);
            many.set_close_empty(close);
            let mut count = 1;
            for _ in 0..25 {
                let start = many.groups_in(1).start;
                let ix = random(count);
                let group = random(one.len());
                let slot = random(one.indices(group).len() + 1);
                let direction = [Left, Right, Up, Down][random(4)];
                match random(11) {
                    0 | 1 => {
                        let slot = one.open_slot(one.focused());
                        one.insert_copy(count, one.focused(), slot, false);
                        assert_eq!(slot, many.open_slot(many.focused()));
                        many.insert_copy(OTHERS + count, many.focused(), slot, false);
                        count += 1;
                        one.sync(count, count - 1);
                        many.sync(OTHERS + count, OTHERS + count - 1);
                    }
                    2 if one.len() < 8 => {
                        let a = one.add_empty(group, direction);
                        assert_eq!(a, many.add_empty(start + group, direction));
                    }
                    3 if one.len() < 8 => {
                        let a = one.split_tab(ix, direction.stacked());
                        assert_eq!(a, many.split_tab(OTHERS + ix, direction.stacked()));
                    }
                    4 => {
                        let a = one.insert_at(ix, group, slot);
                        assert_eq!(a, many.insert_at(OTHERS + ix, start + group, slot));
                    }
                    5 => {
                        let a = one.move_focused_group(group, direction);
                        assert_eq!(a, many.move_focused_group(start + group, direction));
                    }
                    6 if count > 1 => {
                        let a = one.removed(ix);
                        let b = many.removed(OTHERS + ix);
                        assert_eq!(a.checked_add(OTHERS).unwrap_or(a), b);
                        count -= 1;
                    }
                    7 => {
                        let a = one.close_empty(group);
                        assert_eq!(a, many.close_empty(start + group));
                    }
                    8 if one.len() < 8 => {
                        let a = one.add_placeholder(group, direction.stacked());
                        let b = many.add_placeholder(start + group, direction.stacked());
                        assert_eq!(start + a, b);
                    }
                    9 if one.len() < 8 => {
                        one.place_column(ix, -2, direction.stacked());
                        many.place_column(OTHERS + ix, -2, direction.stacked());
                    }
                    10 => {
                        one.set_maximized(random(2) == 0);
                        many.set_maximized(one.maximized());
                        one.sync(count, ix);
                        many.sync(OTHERS + count, OTHERS + ix);
                    }
                    _ => {}
                }
                let own = many.groups_in(1);
                assert_eq!(own.len(), one.len());
                assert_eq!(many.focused(), own.start + one.focused());
                assert_eq!(many.layout, one.layout);
                assert_eq!(many.maximized(), one.maximized());
                assert_eq!(many.root_stacked(), one.root_stacked());
                for (group, other) in own.clone().enumerate() {
                    let ours: Vec<_> = one.indices(group).iter().map(|ix| ix + OTHERS).collect();
                    assert_eq!(many.indices(other), ours);
                    let shown = one.selected(group).map(|ix| ix + OTHERS);
                    assert_eq!(many.selected(other), shown);
                    assert_eq!(many.hides(other), one.hides(group));
                }
                let recent = one.recent_groups().into_iter();
                let recent: Vec<_> = recent.map(|group| group + own.start).collect();
                assert_eq!(many.recent_groups(), recent);
                assert_eq!(
                    (tabs(&many, 0), tabs(&many, 2)),
                    (vec![vec![0], vec![1]], vec![vec![2]])
                );
            }
        }
    }
}
