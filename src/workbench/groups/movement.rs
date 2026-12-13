//! Group focus and directional moves follow panes, including empty ones.
use super::{Groups, Layout, Pane};
use crate::workbench::editor_layout::{Direction, combine};
use std::cmp::Reverse;

impl Groups {
    pub(super) fn record_group_focus(&mut self) {
        let last = self
            .panes
            .iter()
            .map(|pane| pane.last_focus)
            .max()
            .unwrap_or(0);
        self.panes[self.focused].last_focus = last + 1;
    }

    pub(super) fn select_group(&mut self, group: usize) {
        if group != self.focused {
            self.focus_group(group);
            self.record_group_focus();
        }
    }

    pub(in crate::workbench) fn recent_groups(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.len()).collect();
        // A stable sort leaves never-focused groups in grid order.
        order.sort_by_key(|&group| Reverse(self.panes[group].last_focus));
        order
    }

    pub(in crate::workbench) fn focus_empty(&mut self, group: usize) -> bool {
        if group >= self.len() || !self.indices(group).is_empty() {
            return false;
        }
        self.panes[group].reserved = true;
        self.select_group(group);
        true
    }

    pub(in crate::workbench) fn add_empty_after(&mut self, group: usize, stacked: bool) -> bool {
        self.add_empty(
            group,
            if stacked {
                Direction::Down
            } else {
                Direction::Right
            },
        )
    }

    pub(in crate::workbench) fn add_empty(&mut self, group: usize, direction: Direction) -> bool {
        if group >= self.len() || self.len() >= 64 {
            return false;
        }
        self.reset_sizing();
        if self.indices(group).is_empty() {
            self.panes[group].reserved = true;
        }
        let after = direction.positive();
        let new_group = group + usize::from(after);
        self.layout.insert_group(group, direction.stacked(), after);
        self.panes.insert(
            new_group,
            Pane {
                reserved: true,
                ..Default::default()
            },
        );
        self.focused = new_group;
        self.record_group_focus();
        true
    }

    pub(in crate::workbench) fn move_focused_group(
        &mut self,
        target: usize,
        direction: Direction,
    ) -> bool {
        let source = self.focused;
        if target >= self.len() || target == source {
            return false;
        }
        let old_axis = self.layout.root().0;
        let stacked = direction.stacked();
        let after = direction.positive();
        let adjusted = target - usize::from(source < target);
        let destination = adjusted + usize::from(after);
        let (row, local) = self.layout.group_row(source);
        let axis = row.root().0;
        let peer = target.checked_sub(source - local).filter(|&index| {
            axis == stacked && index < row.count() && row.direct_child(index, axis)
        });
        if peer.is_some() && destination == source {
            return false;
        }

        let mut peers = Vec::new();
        std::mem::take(row).flatten_row(axis, 1., &mut peers);
        let from = slot(&peers, local);
        if let Some(peer) = peer {
            // Siblings keep their widths when moved within a row or column.
            let to = slot(&peers, peer) + usize::from(after) - usize::from(source < target);
            let moved = peers.remove(from);
            peers.insert(to, moved);
            *row = combine(&mut peers, axis).0;
        } else {
            // Auto sizing redistributes an even row. Otherwise the preceding
            // neighbor inherits the space (the following one at the start).
            let even = distributed(&peers);
            let (_, size) = peers.remove(from);
            if even {
                for (_, size) in &mut peers {
                    *size = 1.;
                }
            } else {
                peers[from.saturating_sub(1)].1 += size;
            }
            *row = combine(&mut peers, axis).0;
            self.layout.insert_group(adjusted, stacked, after);
        }
        self.reset_sizing();
        if old_axis != self.layout.root().0 {
            self.wrapped_root = false;
        }
        let pane = self.panes.remove(source);
        self.panes.insert(destination, pane);
        self.focused = destination;
        true
    }
}

// A run of consecutive binary splits on the same axis is a single Code OSS
// row. Treat every perpendicular subtree in it as one item with its own size.
impl Layout {
    fn direct_child(&self, index: usize, axis: bool) -> bool {
        let Self::Split {
            stacked, children, ..
        } = self
        else {
            return true;
        };
        if *stacked != axis {
            return false;
        }
        let first = children[0].count();
        let side = usize::from(index >= first);
        children[side].direct_child(index - side * first, axis)
    }

    fn group_row(&mut self, index: usize) -> (&mut Layout, usize) {
        if self.direct_child(index, self.root().0) {
            return (self, index);
        }
        let Self::Split { children, .. } = self else {
            unreachable!()
        };
        let first = children[0].count();
        let side = usize::from(index >= first);
        children[side].group_row(index - side * first)
    }

    fn flatten_row(self, axis: bool, size: f64, output: &mut Vec<(Self, f64)>) {
        match self {
            Self::Split {
                stacked,
                fraction,
                children,
            } if stacked == axis => {
                let [a, b] = *children;
                let first = size * f64::from(fraction);
                a.flatten_row(axis, first, output);
                b.flatten_row(axis, size - first, output);
            }
            other => output.push((other, size)),
        }
    }

    fn insert_group(&mut self, target: usize, stacked: bool, after: bool) {
        let (row, local) = self.group_row(target);
        if matches!(row, Self::Leaf) || row.root().0 != stacked {
            row.divide(local, stacked);
            return;
        }
        let mut peers = Vec::new();
        std::mem::take(row).flatten_row(stacked, 1., &mut peers);
        let reference = slot(&peers, local);
        let size = if distributed(&peers) {
            for (_, size) in &mut peers {
                *size = 1.;
            }
            1.
        } else {
            peers[reference].1 /= 2.;
            peers[reference].1
        };
        peers.insert(reference + usize::from(after), (Self::Leaf, size));
        *row = combine(&mut peers, stacked).0;
    }
}

fn distributed(peers: &[(Layout, f64)]) -> bool {
    peers
        .iter()
        .all(|(_, size)| (*size - peers[0].1).abs() < 1e-6)
}

fn slot(peers: &[(Layout, f64)], mut leaf: usize) -> usize {
    for (i, (layout, _)) in peers.iter().enumerate() {
        if leaf == 0 {
            return i;
        }
        leaf -= layout.count();
    }
    unreachable!("group must be a direct child")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;

    fn columns(weights: &[f64]) -> Layout {
        let mut items: Vec<_> = weights.iter().map(|size| (Layout::Leaf, *size)).collect();
        combine(&mut items, false).0
    }

    #[test]
    fn empty_focus_survives_sync_and_unrelated_closes() {
        let mut g = Groups::default();
        g.sync(3, 0);
        g.apply_layout(columns(&[1.; 4]), false);
        assert!(g.move_to(2, 2));
        g.sync(3, 0);
        assert!(!g.focus_empty(0) && !g.focus_empty(4));
        assert!(g.focus_empty(3));
        g.sync(3, usize::MAX);
        assert_eq!(g.recent_groups(), [3, 0, 2, 1]);
        assert_eq!(g.snapshot()[3]["active"], -1);
        assert_eq!(g.removed(2), usize::MAX);
        assert_eq!(g.focused(), 2);
        assert_eq!(g.recent_groups(), [2, 0, 1]);
        assert_eq!(g.removed(1), usize::MAX);
        assert_eq!(g.removed(0), 0);
    }

    #[test]
    fn focusing_a_sparse_placeholder_reserves_it() {
        let mut g = Groups::default();
        g.sync(2, 0);
        g.place_column(1, 3, false);
        assert!(g.focus_empty(1));
        assert_eq!(g.removed(1), usize::MAX);
        assert_eq!(g.reserved_empty_groups(), [1]);
        assert_eq!(g.len(), 2);
        g.sync(2, 1);
        assert_eq!(g.indices(1), [1]);
    }

    #[test]
    fn background_tabs_leave_empty_focus_and_populated_selection_alone() {
        let mut g = Groups::default();
        g.sync(3, 0);
        g.apply_layout(columns(&[1.; 3]), false);
        assert!(g.move_to(1, 2));
        assert!(g.focus_empty(1));
        g.sync_background(5);
        g.sync(5, usize::MAX);
        assert_eq!(g.focused(), 1);
        assert_eq!(g.selected(1), None);
        assert_eq!(g.indices(2), [1, 3, 4]);
        assert_eq!(g.selected(2), Some(1));
        assert_eq!(g.recent_groups(), [1, 2, 0]);
    }

    #[test]
    fn siblings_move_with_their_tabs_size_and_history() {
        let mut g = Groups::default();
        g.sync(5, 0);
        g.apply_layout(columns(&[3., 7.]), false);
        assert!(g.move_to(3, 1));
        assert!(g.move_to(4, 1));
        g.set_pinned(1, true);
        g.preview_tab(2);
        g.sync(5, 2);
        g.set_maximized(true);
        assert!(g.move_focused_group(1, Right));
        assert!(!g.maximized());
        assert_eq!(g.layout.root(), (false, 0.7));
        assert_eq!(g.recent_groups(), [1, 0]);
        assert_eq!(g.focused(), 1);
        assert_eq!(g.selected(1), Some(2));
        assert_eq!(g.indices(1), [1, 0, 2]);
        assert_eq!(g.pinned_count(1), 1);
        assert_eq!(g.preview(1), Some(2));
        assert_eq!(g.indices(0), [3, 4]);
        assert!(!g.move_focused_group(1, Left));
        assert!(!g.move_focused_group(2, Right));
        assert!(g.move_focused_group(0, Left));
        assert_eq!(g.recent_groups(), [0, 1]);
        assert_eq!(g.selected(0), Some(2));
    }

    #[test]
    fn moving_between_axes_redistributes_only_the_affected_row() {
        for (weights, expected) in [([1., 1.], [1., 1., 1.]), ([2., 3.], [1., 1., 3.])] {
            let mut g = Groups::default();
            let mut layout = columns(&weights);
            layout.divide(1, true);
            g.sync(3, 0);
            g.apply_layout(layout, false);
            assert!(g.move_to(1, 1));
            assert!(g.move_to(2, 2));
            assert!(g.move_focused_group(0, Right));
            assert_eq!(g.layout, columns(&expected));
            assert_eq!(g.focused(), 1);
            assert_eq!(g.indices(1), [2]);
            assert_eq!(g.indices(2), [1]);
            assert!(g.move_focused_group(0, Down));
            let mut result = columns(&weights);
            result.divide(0, true);
            assert!((g.layout.root().1 - result.root().1).abs() < 1e-6);
            assert_eq!(g.layout.minimum(), result.minimum());
            assert_eq!(g.selected(1), Some(2));
        }
    }

    #[test]
    fn empty_groups_can_be_added_and_moved_without_creating_editors() {
        let mut g = Groups::default();
        assert!(!g.add_empty_after(1, false));
        assert!(g.add_empty_after(0, false));
        assert_eq!(g.reserved_empty_groups(), [0, 1]);
        assert!(g.move_focused_group(0, Up));
        assert_eq!(g.layout.root(), (true, 0.5));
        assert_eq!(g.focused(), 0);
        assert_eq!(g.recent_groups(), [0, 1]);
        assert!(g.add_empty_after(0, true));
        assert_eq!(g.focused(), 1);
        assert_eq!(g.recent_groups(), [1, 0, 2]);
        assert_eq!(g.layout.root(), (true, 1. / 3.));
        g.apply_layout(columns(&[1.; 64]), false);
        assert!(!g.add_empty_after(0, true));
    }

    #[test]
    fn new_group_uses_the_reference_even_when_another_group_is_focused() {
        for direction in [Left, Right, Up, Down] {
            let mut g = Groups::default();
            g.sync(3, 0);
            assert!(g.move_to(2, 1));
            assert!(g.add_empty(0, direction));
            let empty = usize::from(direction.positive());
            assert_eq!(g.reserved_empty_groups(), [empty]);
            assert_eq!(g.focused(), empty);
            assert_eq!(g.indices(1 - empty), [0, 1]);
            assert_eq!(g.indices(2), [2]);
            let minimum = if direction.stacked() {
                [380., 220.]
            } else {
                [570., 110.]
            };
            assert_eq!(g.layout.minimum(), minimum);
            assert!(g.close_empty(empty));
            assert_eq!(g.indices(0), [0, 1]);
            assert_eq!(g.indices(1), [2]);
        }
    }

    #[test]
    fn closing_the_last_editor_can_keep_its_group_focused_until_manual_close() {
        let mut g = Groups::default();
        g.sync(3, 0);
        assert!(g.move_to(2, 1));
        g.set_pinned(2, true);
        g.set_close_empty(false);
        assert_eq!(g.removed(2), usize::MAX);
        assert_eq!(g.focused(), 1);
        assert_eq!(g.reserved_empty_groups(), [1]);
        assert_eq!(g.pinned_count(1), 0);
        assert_eq!(g.snapshot()[1]["active"], -1);
        assert_eq!(g.removed(0), usize::MAX);
        assert!(g.close_empty(1));
        assert_eq!(g.selected(g.focused()), Some(0));
        assert!(!g.close_empty(0));
    }

    #[test]
    fn retaining_groups_applies_to_drops_column_placement_and_commands() {
        let mut g = Groups::default();
        g.set_close_empty(false);
        g.sync(1, 0);
        assert!(g.add_empty(0, Left));
        assert!(g.insert_at(0, 0, 0));
        assert_eq!(g.reserved_empty_groups(), [1]);
        g.place_column(0, 1, false);
        assert_eq!(g.reserved_empty_groups(), [0]);
        assert!(g.move_active_to_group(0, usize::MAX));
        assert_eq!(g.reserved_empty_groups(), [1]);
        assert!(g.move_to(0, 2));
        assert_eq!(g.reserved_empty_groups(), [0, 1]);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.reserved_empty_groups(), [0, 1, 2]);
        assert_eq!(g.focused(), 2);
        g.sync(1, 0);
        g.set_close_empty(true);
        assert!(g.move_active_to_group(0, 0));
        assert_eq!(g.len(), 2);
        assert_eq!(g.reserved_empty_groups(), [1]);
    }

    #[test]
    fn moving_a_background_tab_preserves_selection_and_recent_history() {
        let mut g = Groups::default();
        g.sync(4, 1);
        g.set_pinned(0, true);
        g.preview_tab(3);
        let history = g.recent_editors(0).to_vec();
        g.move_tab(3, 0, 0, None, false);
        assert_eq!(g.indices(0), [3, 0, 1, 2]);
        assert!(g.is_pinned(3) && !g.is_preview(3));
        g.move_tab(0, 0, usize::MAX, None, false);
        assert_eq!(g.indices(0), [3, 1, 2, 0]);
        assert!(!g.is_pinned(0));
        assert_eq!(g.selected(0), Some(1));
        assert_eq!(g.recent_editors(0), history);
    }

    #[test]
    fn tab_rpc_distinguishes_active_sparse_and_fresh_beside_columns() {
        let mut g = Groups::default();
        g.sync(4, 0);
        assert_eq!(g.tab_destination(2, false), Some(2));
        g.move_tab(1, 2, 0, None, true);
        assert!(g.indices(1).is_empty());
        assert_eq!(g.selected(2), Some(1));
        assert_eq!(g.tab_destination(-1, true), Some(0));
        assert_eq!(g.tab_destination(-2, true), Some(3));
        assert_eq!(g.layout.neighbor(2, true), Some(3));
        g.set_pinned(0, true);
        g.move_tab(0, 3, usize::MAX, None, true);
        assert!(g.is_pinned(0));
        assert_eq!(g.selected(3), Some(0));
        assert_eq!(g.selected(g.focused()), Some(3));
        g.move_tab(1, 3, 0, None, false);
        assert_eq!(g.focused(), 2);
        assert_eq!(g.indices(2), [1, 0]);
        assert_eq!(g.pinned_count(2), 2);
        assert_eq!(g.selected(2), Some(1));
        assert_eq!(g.tab_destination(i32::MAX, true), Some(3));
        assert_eq!(g.layout.neighbor(2, false), Some(3));
    }

    #[test]
    fn moving_a_linked_tab_reuses_the_destination_view_before_removing_the_source() {
        let mut g = Groups::default();
        g.sync(4, 3);
        g.place_column(0, 1, false);
        g.place_column(1, 1, false);
        g.sync(4, 3);
        g.set_pinned(3, true);
        g.move_tab(3, 1, 0, Some(1), true);
        assert_eq!(g.removed(3), 2);
        assert_eq!(g.focused(), 0);
        assert_eq!(g.indices(1), [1, 0]);
        assert_eq!(g.selected(1), Some(1));
        assert!(g.is_pinned(1));
    }

    #[test]
    fn command_slots_adopt_the_target_pin_state_only_within_a_group() {
        let mut g = Groups::default();
        g.sync(5, 1);
        g.set_pinned(3, true);
        g.set_pinned(0, true);
        assert!(g.move_active_to_group(0, 4));
        assert_eq!(g.indices(0), [3, 0, 2, 4, 1]);
        assert!(g.move_active_to_group(0, 3));
        assert_eq!(g.indices(0), [3, 0, 2, 1, 4]);
        g.preview_tab(1);
        assert!(g.move_active_to_group(0, 0));
        assert_eq!(g.indices(0), [1, 3, 0, 2, 4]);
        assert!(g.is_pinned(1) && !g.is_preview(1));
        assert_eq!(g.pinned_count(0), 3);
        assert!(g.move_active_to_group(0, usize::MAX));
        assert_eq!(g.indices(0), [3, 0, 2, 4, 1]);
        assert!(!g.is_pinned(1));
        assert_eq!(g.pinned_count(0), 2);
        assert!(g.add_empty(0, Down));
        assert!(!g.move_active_to_group(0, 0));
        g.sync(5, 3);
        assert!(g.move_active_to_group(1, usize::MAX));
        assert!(g.is_pinned(3));
        assert!(!g.move_active_to_group(2, 0));
        g.sync(5, 2);
        assert!(g.move_active_to_group(1, 0));
        assert_eq!(g.indices(1), [3, 2]);
        assert_eq!(g.selected(1), Some(2));
        assert!(!g.is_pinned(2));
    }
}
