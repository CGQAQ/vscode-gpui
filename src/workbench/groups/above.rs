//! One more group can be shown above the grid. It is the last pane, and the
//! layout does not know it. It goes away with its last editor.
use super::{Groups, Pane};

impl Groups {
    /// The groups beside each other, without the one above them.
    pub(in crate::workbench) fn grid_len(&self) -> usize {
        self.panes.len() - usize::from(self.above)
    }

    pub(in crate::workbench) fn above(&self) -> Option<usize> {
        self.above.then(|| self.panes.len() - 1)
    }

    pub(in crate::workbench) fn is_above(&self, group: usize) -> bool {
        self.above() == Some(group)
    }

    pub(in crate::workbench) fn above_focused(&self) -> bool {
        self.is_above(self.focused)
    }

    /// The focused group of the grid, or the one that had the focus last.
    pub(in crate::workbench) fn main(&self) -> usize {
        if self.above_focused() {
            self.recent_groups()[0]
        } else {
            self.focused
        }
    }

    /// A maximized group covers the rest of the grid.
    pub(in crate::workbench) fn hides(&self, group: usize) -> bool {
        self.maximized() && group != self.main() && !self.is_above(group)
    }

    /// New editors go into the group above from now on.
    pub(in crate::workbench) fn focus_above(&mut self) -> usize {
        let group = self.above().unwrap_or_else(|| {
            self.panes.push(Pane::default());
            self.above = true;
            self.panes.len() - 1
        });
        self.select_group(group);
        group
    }

    pub(in crate::workbench) fn focus_grid(&mut self) {
        self.select_group(self.main());
    }

    /// Remove the group above, which has to be empty.
    pub(super) fn drop_above(&mut self) {
        if self
            .panes
            .last()
            .is_some_and(|pane| pane.indices.is_empty())
        {
            self.lift_above();
        }
    }

    pub(super) fn lift_above(&mut self) -> Option<(Pane, bool)> {
        let main = self.main();
        let focused = self.above_focused();
        let pane = std::mem::take(&mut self.above).then(|| self.panes.pop())??;
        self.focused = main;
        Some((pane, focused))
    }

    pub(super) fn lower_above(&mut self, above: Option<(Pane, bool)>) {
        if let Some((pane, focused)) = above {
            self.panes.push(pane);
            self.above = true;
            if focused {
                self.focused = self.panes.len() - 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Groups, Layout};

    // Two groups with two editors each, and one editor above them.
    fn groups() -> Groups {
        let mut g = Groups::default();
        g.sync(4, 0);
        g.split_tab(2, false);
        g.move_to(3, 1);
        assert_eq!((g.len(), g.grid_len(), g.main()), (2, 2, 1));
        g.focus_above();
        g.position_new(4, 5);
        g.sync(5, 4);
        g
    }

    #[test]
    fn an_editor_above_leaves_the_grid_alone() {
        let g = groups();
        assert_eq!((g.len(), g.grid_len(), g.main()), (3, 2, 1));
        assert_eq!(g.layout.count(), 2);
        assert_eq!(g.indices(2), [4]);
        assert!(g.above_focused() && g.visible(4) && g.visible(3));
        assert_eq!(g.recent_groups(), [1, 0]);
        assert_eq!(g.snapshot().as_array().unwrap().len(), 3);
    }

    #[test]
    fn the_focus_returns_when_the_last_editor_above_closes() {
        for keep_empty in [false, true] {
            let mut g = groups();
            g.set_close_empty(!keep_empty);
            assert_eq!(g.removed(4), 3);
            assert_eq!((g.len(), g.above(), g.focused()), (2, None, 1));
        }
    }

    #[test]
    fn groups_open_and_close_below() {
        let mut g = groups();
        g.removed(3);
        g.removed(2);
        assert_eq!((g.len(), g.grid_len(), g.main()), (2, 1, 0));
        assert!(g.above_focused());
        assert_eq!(g.selected(1), Some(2));
        // The next column is a new one, although the group above has its number.
        g.sync_background(4);
        assert_eq!(g.indices(0), [0, 1, 3]);
        assert_eq!(g.tab_destination(-2, false), Some(1));
        assert_eq!((g.len(), g.focused(), g.selected(2)), (3, 2, Some(2)));
        assert!(g.move_to(3, 1));
        assert_eq!((g.focused(), g.main()), (1, 1));
        assert_eq!(g.removed(3), 0);
        assert_eq!((g.len(), g.above()), (2, Some(1)));
    }

    #[test]
    fn a_new_layout_does_not_take_the_editor_above() {
        let mut g = groups();
        g.apply_layout(Layout::Leaf, true);
        assert_eq!((g.len(), g.grid_len()), (2, 1));
        assert_eq!(g.indices(0).len(), 4);
        assert_eq!(g.selected(1), Some(4));
        assert!(g.above_focused());
        g.focus_grid();
        assert_eq!((g.focused(), g.main()), (0, 0));
    }

    #[test]
    fn a_maximized_group_stays_maximized() {
        let mut g = groups();
        g.focus_grid();
        g.set_maximized(true);
        g.focus_above();
        assert!(g.maximized());
        g.focus_grid();
        assert!(g.maximized());
        g.select_group(0);
        assert!(!g.maximized());
    }
}
