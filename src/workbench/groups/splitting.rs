//! How wide groups become when one of their row opens or closes.
use super::{Groups, Layout, movement};
use crate::workbench::editor_layout::combine;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Sizing {
    /// All of a row become equal again if they were equal before. Otherwise
    /// only the neighbor changes.
    #[default]
    Auto,
    Distribute,
    Split,
}

impl Sizing {
    pub(super) fn evens(self, peers: &[(Layout, f64)]) -> bool {
        match self {
            Self::Auto => movement::distributed(peers),
            Self::Distribute => true,
            Self::Split => false,
        }
    }
}

impl Groups {
    pub(in crate::workbench) fn set_split_sizing(&mut self, value: &str) {
        self.sizing = match value {
            "distribute" => Sizing::Distribute,
            "split" => Sizing::Split,
            _ => Sizing::Auto,
        };
    }
}

impl Layout {
    pub(super) fn insert_group(
        &mut self,
        target: usize,
        stacked: bool,
        after: bool,
        sizing: Sizing,
    ) {
        let (row, local) = self.group_row(target);
        if matches!(row, Self::Leaf) || row.root().0 != stacked {
            row.divide(local, stacked);
            return;
        }
        let mut peers = Vec::new();
        std::mem::take(row).flatten_row(stacked, 1., &mut peers);
        let reference = movement::slot(&peers, local);
        let size = if sizing.evens(&peers) {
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

    pub(super) fn remove_group(&mut self, index: usize, sizing: Sizing) {
        let (row, local) = self.group_row(index);
        let axis = row.root().0;
        let mut peers = Vec::new();
        std::mem::take(row).flatten_row(axis, 1., &mut peers);
        let at = movement::slot(&peers, local);
        take_peer(&mut peers, at, sizing);
        *row = combine(&mut peers, axis).0;
    }
}

/// Take one out of a row and give its space to the others.
pub(super) fn take_peer(peers: &mut Vec<(Layout, f64)>, at: usize, sizing: Sizing) {
    let even = sizing.evens(peers);
    let (_, size) = peers.remove(at);
    if even {
        for (_, size) in peers {
            *size = 1.;
        }
    } else {
        let heir = match sizing {
            Sizing::Split => peers.len() - 1,
            _ => at.saturating_sub(1),
        };
        peers[heir].1 += size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::editor_layout::Direction::Right;

    fn columns(weights: &[f64]) -> Layout {
        let mut items: Vec<_> = weights.iter().map(|size| (Layout::Leaf, *size)).collect();
        combine(&mut items, false).0
    }

    fn sizes(layout: &Layout) -> Vec<f64> {
        let mut peers = vec![];
        layout
            .clone()
            .flatten_row(layout.root().0, 100., &mut peers);
        peers.iter().map(|(_, size)| size.round()).collect()
    }

    #[test]
    fn a_new_group_takes_half_or_all_become_equal() {
        for (value, weights, expected) in [
            ("auto", [1., 1.], [33., 33., 33.]),
            ("auto", [1., 4.], [20., 40., 40.]),
            ("distribute", [1., 4.], [33., 33., 33.]),
            ("split", [1., 1.], [50., 25., 25.]),
        ] {
            let mut g = Groups::default();
            g.set_split_sizing(value);
            g.sync(4, 0);
            g.apply_layout(columns(&weights), false);
            assert!(g.move_to(1, 1) && g.move_to(2, 1));
            assert!(g.split_tab(2, false));
            assert_eq!(sizes(&g.layout), expected, "{value}");
            // The same for a group without an editor.
            g.apply_layout(columns(&weights), false);
            assert!(g.add_empty(1, Right));
            assert_eq!(sizes(&g.layout), expected, "{value}");
        }
    }

    #[test]
    fn a_closed_group_leaves_its_space_to_a_neighbor_or_to_all() {
        for (value, weights, closed, expected) in [
            ("auto", [1., 1., 1.], 0, [50., 50.]),
            ("auto", [2., 3., 5.], 0, [50., 50.]),
            ("auto", [2., 3., 5.], 1, [50., 50.]),
            ("auto", [2., 3., 5.], 2, [20., 80.]),
            ("distribute", [2., 3., 5.], 2, [50., 50.]),
            ("split", [1., 1., 1.], 0, [33., 67.]),
            ("split", [2., 3., 5.], 1, [20., 80.]),
        ] {
            let mut g = Groups::default();
            g.set_split_sizing(value);
            g.sync(1, 0);
            g.apply_layout(columns(&weights), false);
            // The first group has the only tab. It closes when that one leaves.
            match closed {
                0 => assert!(g.move_to(0, 1)),
                _ => assert!(g.close_empty(closed)),
            }
            assert_eq!(g.len(), 2);
            assert_eq!(sizes(&g.layout), expected, "{value} {closed}");
        }
    }

    #[test]
    fn a_reopened_split_gets_its_sizes_back() {
        for value in ["auto", "distribute", "split"] {
            let mut g = Groups::default();
            g.set_split_sizing(value);
            g.sync(3, 0);
            g.apply_layout(columns(&[2., 3., 5.]), false);
            assert!(g.move_to(1, 1) && g.move_to(2, 2));
            let before = g.layout.clone();
            g.removed(1);
            g.sync(3, 2);
            assert_eq!(g.len(), 2);
            g.restore_split(2, 1, before.clone());
            assert_eq!(g.layout, before, "{value}");
            assert_eq!(g.len(), 3);
        }
    }

    #[test]
    fn only_the_row_of_the_group_changes() {
        let mut layout = columns(&[3., 7.]);
        layout.divide(1, true);
        layout.insert_group(1, true, true, Sizing::Auto);
        assert_eq!(sizes(&layout), [30., 70.]);
        assert_eq!(layout.count(), 4);
        layout.remove_group(0, Sizing::Distribute);
        assert!(layout.root().0);
        assert_eq!(sizes(&layout), [33., 33., 33.]);
    }
}
