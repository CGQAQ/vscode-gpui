//! Maximizing hides sibling panes without changing their dividers. Expanding
//! moves the dividers on the active path, keeping every sibling visible.
use super::{Groups, Layout};

impl Groups {
    pub(in crate::workbench) fn maximized(&self) -> bool {
        self.maximized
    }

    pub(in crate::workbench) fn set_maximized(&mut self, maximize: bool) {
        self.changes();
        self.maximized = maximize && self.split();
    }

    pub(in crate::workbench) fn expanded(&self) -> bool {
        self.expanded && !self.maximized
    }

    pub(in crate::workbench) fn expand(&mut self) {
        self.changes();
        self.maximized = false;
        self.expanded = self.split();
        self.layout.expand_at(self.main() - self.grid().start);
    }

    pub(in crate::workbench) fn cancel_expansion(&mut self) {
        self.expanded = false;
    }

    pub(in crate::workbench) fn even(&mut self) {
        self.changes();
        self.reset_sizing();
        self.layout.distribute();
    }

    pub(super) fn reset_sizing(&mut self) {
        self.maximized = false;
        self.cancel_expansion();
    }

    pub(super) fn focus_group(&mut self, group: usize) {
        self.changes();
        if self.focused == group {
            return;
        }
        self.face_group(group);
        let main = self.main();
        self.focused = group;
        if group == main || self.is_above(group) {
            return;
        }
        self.maximized = false;
        if self.expanded {
            let first = self.grid().start;
            self.layout.expand_at(group - first);
        }
    }
}

impl Layout {
    // The renderer clamps both extremes against the children's minima at
    // the current window size. Leave unrelated dividers as the user set them.
    fn expand_at(&mut self, group: usize) {
        if let Self::Split {
            fraction, children, ..
        } = self
        {
            let first = children[0].count();
            if group < first {
                *fraction = 1.;
                children[0].expand_at(group);
            } else {
                *fraction = 0.;
                children[1].expand_at(group - first);
            }
        }
    }

    // Return the number of consecutive columns and rows. A perpendicular
    // split occupies one slot in its parent, regardless of its leaf count.
    fn distribute(&mut self) -> [usize; 2] {
        let mut span = [1, 1];
        if let Self::Split {
            stacked,
            fraction,
            children,
        } = self
        {
            let axis = usize::from(*stacked);
            let first = children[0].distribute()[axis];
            span[axis] = first + children[1].distribute()[axis];
            *fraction = first as f32 / span[axis] as f32;
        }
        span
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four_groups() -> Groups {
        let mut layout = Layout::Leaf;
        layout.divide(0, false);
        layout.divide(0, true);
        layout.divide(2, true);
        layout.resize(1, 0.3);
        layout.resize(2, 0.4);
        layout.resize(3, 0.6);
        let mut groups = Groups::default();
        groups.sync(5, 0);
        groups.apply_layout(layout, false);
        for i in 1..4 {
            assert!(groups.move_to(i, i));
        }
        groups.sync(5, 0);
        groups
    }

    fn fractions(layout: &Layout) -> [f32; 3] {
        let Layout::Split {
            fraction, children, ..
        } = layout
        else {
            panic!("expected a split");
        };
        [children[0].root().1, *fraction, children[1].root().1]
    }

    #[test]
    fn maximizing_preserves_the_grid_until_focus_changes_groups() {
        let mut g = four_groups();
        let original = g.layout.clone();
        let snapshot = g.snapshot();
        g.set_maximized(true);
        assert_eq!(g.snapshot(), snapshot);
        assert_eq!(g.selected(1), Some(1));
        g.sync(5, 4);
        assert!(g.maximized() && g.visible(4));
        g.sync(5, 1);
        assert!(!g.maximized() && g.visible(4) && g.visible(1));
        assert_eq!(g.layout, original);
        g.merge();
        g.set_maximized(true);
        assert!(!g.maximized());
        g.expand();
        assert!(!g.maximized() && !g.expanded());
    }

    #[test]
    fn expansion_follows_focus_until_manual_resize() {
        let mut g = four_groups();
        g.set_maximized(true);
        g.expand();
        assert!(!g.maximized() && g.expanded());
        assert_eq!(fractions(&g.layout), [1., 1., 0.6]);
        g.sync(5, 1);
        assert_eq!(fractions(&g.layout), [0., 1., 0.6]);
        g.sync(5, 2);
        assert_eq!(fractions(&g.layout), [0., 0., 1.]);
        g.set_maximized(true);
        assert!(!g.expanded());
        g.set_maximized(false);
        assert!(g.expanded());
        g.cancel_expansion();
        g.layout.resize(2, 0.7);
        g.sync(5, 0);
        assert_eq!(fractions(&g.layout), [0., 0.7, 1.]);
        assert!(!g.expanded());
    }

    #[test]
    fn equal_sizes_count_flat_siblings_and_preserve_perpendicular_splits() {
        for stacked in [false, true] {
            for at in [0, 1] {
                let mut layout = Layout::Leaf;
                layout.divide(0, stacked);
                layout.divide(at, stacked);
                layout.divide(1, !stacked);
                let mut g = Groups::default();
                g.apply_layout(layout, stacked);
                g.expand();
                g.set_maximized(true);
                g.even();
                assert!(!g.maximized() && !g.expanded());
                let first = if at == 0 { 2. } else { 1. };
                assert_eq!(fractions(&g.layout), [0.5, first / 3., 0.5]);
            }
        }
    }

    #[test]
    fn topology_changes_clear_sizing_modes() {
        let mut g = four_groups();
        g.expand();
        g.set_maximized(true);
        assert!(g.split_tab(4, false));
        assert!(!g.maximized() && !g.expanded());
        g.set_maximized(true);
        g.removed(4);
        assert!(!g.maximized());
        g.set_maximized(true);
        g.apply_layout(g.layout.clone(), false);
        assert!(!g.maximized());
        g.expand();
        g.place_column(1, 6, false);
        assert!(!g.expanded());
    }
}
