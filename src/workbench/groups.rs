//! Tabs live in Workbench.tabs. Each global index occurs in exactly one pane.
//! Append with sync(), and call removed() once after every Vec::remove.
use serde_json::{Value, json};

#[derive(Default)]
struct Pane {
    indices: Vec<usize>,
    // Position within this strip. Removing from the other strip cannot move it.
    selected: usize,
}

impl Pane {
    fn remove(&mut self, position: usize) {
        self.indices.remove(position);
        // Prefer the next tab when closing the selection, then the previous one.
        if position < self.selected || self.selected == self.indices.len() {
            self.selected = self.selected.saturating_sub(1);
        }
    }
}

#[derive(Default)]
pub(super) struct Groups {
    panes: [Pane; 2],
    focused: usize,
}

impl Groups {
    fn locate(&self, ix: usize) -> Option<(usize, usize)> {
        self.panes.iter().enumerate().find_map(|(group, pane)| {
            pane.indices
                .iter()
                .position(|&i| i == ix)
                .map(|pos| (group, pos))
        })
    }

    pub(super) fn group_of(&self, ix: usize) -> Option<usize> {
        self.locate(ix).map(|(group, _)| group)
    }

    pub(super) fn focused(&self) -> usize {
        self.focused
    }

    pub(super) fn selected(&self, group: usize) -> Option<usize> {
        let pane = self.panes.get(group)?;
        pane.indices.get(pane.selected).copied()
    }

    pub(super) fn indices(&self, group: usize) -> &[usize] {
        self.panes.get(group).map_or(&[], |pane| &pane.indices)
    }

    pub(super) fn split(&self) -> bool {
        !self.panes[1].indices.is_empty()
    }

    pub(super) fn sync(&mut self, len: usize, active: usize) {
        let mut known = self.indices(0).len() + self.indices(1).len();
        if len < known {
            // A reset without individual remove notifications loses tab identity.
            *self = Self::default();
            known = 0;
        }
        self.panes[self.focused].indices.extend(known..len);
        if let Some((group, pos)) = self.locate(active.min(len.saturating_sub(1))) {
            self.focused = group;
            self.panes[group].selected = pos;
        }
    }

    fn collapse_empty(&mut self) {
        if self.indices(0).is_empty() {
            self.panes.swap(0, 1);
        }
        if !self.split() {
            self.focused = 0;
        }
    }

    pub(super) fn removed(&mut self, ix: usize) -> usize {
        if let Some((group, pos)) = self.locate(ix) {
            self.panes[group].remove(pos);
            for pane in &mut self.panes {
                for i in &mut pane.indices {
                    if *i > ix {
                        *i -= 1;
                    }
                }
            }
            self.collapse_empty();
        }
        self.selected(self.focused).unwrap_or(0)
    }

    pub(super) fn move_to(&mut self, ix: usize, group: usize) -> bool {
        let Some((from, pos)) = self.locate(ix) else {
            return false;
        };
        if group >= self.panes.len() {
            return false;
        }
        if from == group {
            self.panes[group].selected = pos;
        } else {
            if self.indices(from).len() == 1 && self.indices(group).is_empty() {
                return false;
            }
            self.panes[from].remove(pos);
            let target = &mut self.panes[group];
            target.selected = target.indices.len();
            target.indices.push(ix);
        }
        self.focused = group;
        self.collapse_empty();
        true
    }

    pub(super) fn merge(&mut self) {
        let [left, right] = &mut self.panes;
        if self.focused == 1 {
            left.selected = left.indices.len() + right.selected;
        }
        left.indices.append(&mut right.indices);
        right.selected = 0;
        self.focused = 0;
    }

    pub(super) fn snapshot(&self) -> Value {
        Value::Array(
            (0..=usize::from(self.split()))
                .map(|group| {
                    json!({
                        "id": group + 1,
                        "active": self.selected(group).map_or(-1, |ix| ix as i64),
                        "indices": self.indices(group),
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_reset_and_invalid_moves() {
        let mut g = Groups::default();
        g.sync(0, 5);
        let empty = json!([{"id":1,"active":-1,"indices":[]}]);
        assert_eq!(g.snapshot(), empty);
        assert!(!g.move_to(0, 1));
        g.sync(1, 0);
        assert!(!g.move_to(0, 1));
        assert!(!g.move_to(0, 2));
        assert!(!g.move_to(1, 0));
        assert_eq!(g.group_of(0), Some(0));
        assert_eq!(g.group_of(1), None);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.snapshot(), empty);
        g.sync(2, 1);
        assert!(g.move_to(1, 1));
        g.sync(0, 0);
        assert_eq!(g.snapshot(), empty);
        assert_eq!(g.focused(), 0);
    }

    #[test]
    fn appended_tabs_follow_focus_and_each_pane_remembers_its_selection() {
        let mut g = Groups::default();
        g.sync(4, 2);
        assert!(g.move_to(0, 1));
        assert_eq!(g.selected(0), Some(2));
        g.sync(6, 5);
        assert_eq!(g.focused(), 1);
        assert_eq!(g.group_of(4), Some(1));
        g.sync(7, 1);
        assert_eq!(g.focused(), 0);
        assert_eq!(
            g.snapshot(),
            json!([
                {"id":1,"active":1,"indices":[1,2,3]},
                {"id":2,"active":5,"indices":[0,4,5,6]}
            ])
        );
        assert!(g.move_to(4, 1));
        assert_eq!(g.focused(), 1);
        assert_eq!(g.indices(1), &[0, 4, 5, 6]);
        assert_eq!(g.selected(1), Some(4));
    }

    #[test]
    fn close_in_either_group_reindexes_without_stealing_focus() {
        let mut g = Groups::default();
        g.sync(6, 2);
        assert!(g.move_to(1, 1));
        assert!(g.move_to(4, 1));
        // Closing the left selection picks its neighbor while the right stays active.
        assert_eq!(g.removed(2), 3);
        assert_eq!(g.indices(0), &[0, 2, 4]);
        assert_eq!(g.selected(0), Some(2));
        assert_eq!(g.indices(1), &[1, 3]);
        assert_eq!(g.focused(), 1);
        // Close the last tab in the right strip, then its only remaining tab.
        assert_eq!(g.removed(3), 1);
        assert_eq!(g.removed(1), 1);
        assert!(!g.split());
        assert_eq!(g.indices(0), &[0, 1, 2]);
        assert_eq!(g.focused(), 0);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.selected(0), Some(0));
    }

    #[test]
    fn closing_or_moving_the_last_left_tab_promotes_the_right_strip() {
        let mut g = Groups::default();
        g.sync(3, 0);
        assert!(g.move_to(2, 1));
        assert!(g.move_to(1, 1));
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.indices(0), &[1, 0]);
        assert!(!g.split());
        assert!(g.move_to(0, 1));
        assert!(g.move_to(1, 1));
        assert_eq!(g.indices(0), &[0, 1]);
        assert_eq!(g.selected(0), Some(1));
        assert_eq!(g.focused(), 0);
        assert!(!g.split());
    }

    #[test]
    fn merge_preserves_visual_order_and_active_tab_from_either_side() {
        for active in [2, 3] {
            let mut g = Groups::default();
            g.sync(5, 0);
            assert!(g.move_to(3, 1));
            assert!(g.move_to(0, 1));
            g.sync(5, active);
            g.merge();
            g.merge();
            assert_eq!(g.indices(0), &[1, 2, 4, 3, 0]);
            assert_eq!(g.selected(0), Some(active));
            assert_eq!(g.selected(1), None);
            assert!(!g.split());
            assert_eq!(g.focused(), 0);
        }
    }
}
