//! Pane IDs are stable across insertion, host cleanup and reordering. Keep
//! layout independent of PTYs so reparenting never restarts a process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Id {
    Shell(u64),
    Debug(u64),
    Extension(u64),
}

impl Id {
    /// The number of a terminal that belongs to an extension.
    pub(super) fn host(self) -> Option<u64> {
        match self {
            Self::Extension(id) => Some(id),
            Self::Shell(_) | Self::Debug(_) => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub id: Id,
    pub width: f32,
    /// Selected when another group took over.
    last: bool,
}

#[derive(Default)]
pub(super) struct Layout {
    pub groups: Vec<Vec<Slot>>,
    pub selected: Option<Id>,
}

fn distribute(group: &mut [Slot]) {
    let count = group.len();
    for pane in group {
        pane.width = 1. / count as f32;
    }
}

impl Layout {
    pub fn location(&self, id: Id) -> Option<(usize, usize)> {
        self.groups
            .iter()
            .enumerate()
            .find_map(|(index, group)| group.iter().position(|p| p.id == id).map(|i| (index, i)))
    }

    pub fn contains(&self, id: Id) -> bool {
        self.location(id).is_some()
    }

    pub fn visible(&self) -> &[Slot] {
        self.selected
            .and_then(|id| self.location(id))
            .map_or(&[], |(index, _)| &self.groups[index])
    }

    // Extension createTerminal does not itself imply show().
    pub fn open(&mut self, id: Id, parent: Option<Id>) {
        let slot = Slot {
            id,
            width: 1.,
            last: false,
        };
        if let Some((index, i)) = parent.and_then(|id| self.location(id)) {
            let group = &mut self.groups[index];
            group.insert(i + 1, slot);
            distribute(group);
        } else {
            self.groups.push(vec![slot]);
        }
    }

    /// A terminal takes the place of another one. False if that one has none.
    pub fn replace(&mut self, old: Id, new: Id) -> bool {
        let Some((index, i)) = self.location(old) else {
            return false;
        };
        self.groups[index][i].id = new;
        if self.selected == Some(old) {
            self.selected = Some(new);
        }
        true
    }

    /// Add groups as they were at another time.
    pub fn recall(&mut self, groups: Vec<Vec<(Id, f32)>>, selected: Option<Id>) {
        for group in groups.into_iter().filter(|group| !group.is_empty()) {
            let whole: f32 = group.iter().map(|(_, width)| width).sum();
            let even = !(whole > 0. && group.iter().all(|(_, width)| *width > 0.));
            let mut group: Vec<Slot> = group
                .into_iter()
                .map(|(id, width)| Slot {
                    id,
                    width: width / whole,
                    last: Some(id) == selected,
                })
                .collect();
            if even {
                distribute(&mut group);
            }
            self.groups.push(group);
        }
        self.selected = selected
            .filter(|id| self.contains(*id))
            .or(self.selected)
            .or_else(|| self.ids().next());
    }

    pub fn remove(&mut self, id: Id) {
        let Some((index, i)) = self.location(id) else {
            return;
        };
        let group = &mut self.groups[index];
        group.remove(i);
        let next = if group.is_empty() {
            self.groups.remove(index);
            self.groups
                .get(index)
                .or_else(|| self.groups.last())
                .map(|g| g[0].id)
        } else {
            distribute(group);
            Some(group[i.min(group.len() - 1)].id)
        };
        if self.selected == Some(id) {
            self.selected = next;
        }
    }

    pub fn unsplit(&mut self) {
        if self.visible().len() > 1
            && let Some(id) = self.selected
        {
            self.remove(id);
            self.open(id, None);
            self.selected = Some(id);
        }
    }

    pub fn focus(&mut self, previous: bool) {
        if let Some((index, i)) = self.selected.and_then(|id| self.location(id)) {
            let group = &self.groups[index];
            let offset = if previous { group.len() - 1 } else { 1 };
            self.selected = Some(group[(i + offset) % group.len()].id);
        }
    }

    /// Go to the next or previous group, starting over at either end.
    pub fn turn(&mut self, previous: bool) {
        let Some((index, _)) = self.selected.and_then(|id| self.location(id)) else {
            return;
        };
        let count = self.groups.len();
        let next = (index + if previous { count - 1 } else { 1 }) % count;
        self.show(self.groups[next][0].id);
    }

    /// Go to the group of a terminal, to the one that was the last there.
    pub fn show(&mut self, id: Id) {
        let Some((next, _)) = self.location(id) else {
            return;
        };
        if let Some((index, i)) = self.selected.and_then(|id| self.location(id)) {
            for (n, slot) in self.groups[index].iter_mut().enumerate() {
                slot.last = n == i;
            }
        }
        let group = &self.groups[next];
        let slot = group.iter().find(|slot| slot.last).unwrap_or(&group[0]);
        self.selected = Some(slot.id);
    }

    pub fn ids(&self) -> impl Iterator<Item = Id> {
        self.groups.iter().flatten().map(|slot| slot.id)
    }

    /// Terminals that have a group for themselves.
    pub fn alone(&self) -> impl Iterator<Item = Id> {
        let groups = self.groups.iter().filter(|group| group.len() == 1);
        groups.map(|group| group[0].id)
    }

    /// Put a terminal next to another one.
    pub fn join(&mut self, id: Id, parent: Id) {
        if id != parent && self.contains(id) && self.contains(parent) {
            let selected = self.selected;
            self.remove(id);
            self.open(id, Some(parent));
            self.selected = selected;
        }
    }

    /// Give all panes of a group the same room.
    pub fn even(&mut self, id: Id) {
        if let Some((index, _)) = self.location(id) {
            distribute(&mut self.groups[index]);
        }
    }

    /// Move the border after the selected pane. The last pane has none, so
    /// there it is the one before. `left` is also up.
    pub fn nudge(&mut self, left: bool, step: f32, minimum: f32) {
        let Some((index, i)) = self.selected.and_then(|id| self.location(id)) else {
            return;
        };
        let group = &self.groups[index];
        if group.len() < 2 {
            return;
        }
        let i = i.min(group.len() - 2);
        let width = group[i].width + if left { -step } else { step };
        self.resize(group[i].id, group[i + 1].id, width, minimum);
    }

    pub fn resize(&mut self, left: Id, right: Id, width: f32, minimum: f32) {
        let Some((index, i)) = self.location(left) else {
            return;
        };
        let panes = &mut self.groups[index];
        // Ignore drag events delivered after a sibling closes or moves.
        if panes.get(i + 1).is_none_or(|p| p.id != right) {
            return;
        }
        let total = panes[i].width + panes[i + 1].width;
        let min = minimum.min(total / 2.);
        panes[i].width = width.clamp(min, total - min);
        panes[i + 1].width = total - panes[i].width;
    }
}

#[cfg(test)]
mod tests {
    use super::{Id::*, *};

    #[test]
    fn splits_follow_the_requested_parent_without_stealing_selection() {
        let mut layout = Layout::default();
        layout.open(Shell(1), None);
        layout.selected = Some(Shell(1));
        layout.open(Extension(1), None);
        for i in [3, 2] {
            layout.open(Extension(i), Some(Extension(1)));
        }
        assert_eq!(layout.visible().len(), 1);
        layout.selected = Some(Extension(1));
        assert_eq!(
            layout.visible().iter().map(|p| p.id).collect::<Vec<_>>(),
            [Extension(1), Extension(2), Extension(3)]
        );
        layout.focus(true);
        assert_eq!(layout.selected, Some(Extension(3)));
        layout.focus(false);
        layout.remove(Extension(1));
        assert_eq!(layout.selected, Some(Extension(2)));
        layout.unsplit();
        assert_eq!(layout.selected, Some(Extension(2)));
        assert_eq!(layout.visible().len(), 1);
        layout.remove(Extension(2));
        assert_eq!(layout.selected, Some(Extension(3)));
        layout.remove(Extension(3));
        assert_eq!(layout.selected, Some(Shell(1)));
        layout.remove(Shell(1));
        assert!(layout.visible().is_empty());
        assert_eq!(layout.selected, None);
    }

    #[test]
    fn a_terminal_takes_the_place_and_the_width_of_another_one() {
        let mut layout = Layout::default();
        layout.open(Extension(1), None);
        layout.open(Extension(2), Some(Extension(1)));
        layout.selected = Some(Extension(1));
        layout.resize(Extension(1), Extension(2), 0.7, 0.);
        assert!(layout.replace(Extension(1), Extension(3)));
        assert_eq!(layout.selected, Some(Extension(3)));
        let slots = layout.visible().iter().map(|slot| (slot.id, slot.width));
        let slots: Vec<_> = slots.collect();
        assert_eq!(slots[0], (Extension(3), 0.7));
        assert_eq!(slots[1].0, Extension(2));
        assert!(!layout.replace(Extension(1), Extension(4)));
        assert!(!layout.contains(Extension(4)));
    }

    #[test]
    fn groups_take_turns_and_keep_their_selected_pane() {
        let mut layout = Layout::default();
        layout.turn(false);
        layout.open(Shell(1), None);
        layout.open(Shell(2), Some(Shell(1)));
        layout.open(Shell(3), None);
        layout.open(Shell(4), None);
        layout.selected = Some(Shell(2));
        layout.turn(false);
        assert_eq!(layout.selected, Some(Shell(3)));
        layout.turn(true);
        assert_eq!(layout.selected, Some(Shell(2)));
        layout.turn(true);
        assert_eq!(layout.selected, Some(Shell(4)));
        assert_eq!(layout.alone().collect::<Vec<_>>(), [Shell(3), Shell(4)]);
        layout.join(Shell(3), Shell(4));
        assert_eq!(layout.selected, Some(Shell(4)));
        let ids = |layout: &Layout| layout.ids().collect::<Vec<_>>();
        assert_eq!(ids(&layout), [Shell(1), Shell(2), Shell(4), Shell(3)]);
        assert_eq!(layout.groups.len(), 2);
        layout.join(Shell(4), Shell(4));
        layout.join(Shell(9), Shell(4));
        assert_eq!(ids(&layout).len(), 4);
    }

    #[test]
    fn keys_move_the_border_after_a_pane_or_before_the_last_one() {
        let mut layout = Layout::default();
        layout.open(Shell(1), None);
        layout.selected = Some(Shell(1));
        layout.nudge(false, 0.1, 0.1);
        assert_eq!(layout.visible()[0].width, 1.);
        layout.open(Shell(2), Some(Shell(1)));
        let widths = |layout: &Layout| {
            let slots = layout.visible().iter();
            slots
                .map(|slot| (slot.width * 10.).round())
                .collect::<Vec<_>>()
        };
        layout.nudge(false, 0.1, 0.1);
        assert_eq!(widths(&layout), [6., 4.]);
        layout.selected = Some(Shell(2));
        layout.nudge(true, 0.2, 0.1);
        assert_eq!(widths(&layout), [4., 6.]);
        layout.nudge(true, 0.9, 0.1);
        assert_eq!(widths(&layout), [1., 9.]);
        layout.even(Shell(2));
        assert_eq!(widths(&layout), [5., 5.]);
    }

    #[test]
    fn drag_only_changes_adjacent_siblings_and_stale_parents_fall_back_to_tabs() {
        let mut layout = Layout::default();
        layout.open(Extension(5), Some(Extension(4)));
        layout.open(Shell(1), Some(Extension(5)));
        layout.open(Shell(2), Some(Shell(1)));
        layout.selected = Some(Shell(1));
        layout.resize(Extension(5), Shell(1), -0.2, 0.12);
        assert_eq!(layout.visible()[0].width, 0.12);
        assert_eq!(layout.visible()[2].width, 1. / 3.);
        assert!((layout.visible().iter().map(|p| p.width).sum::<f32>() - 1.).abs() < 0.0001);
        layout.remove(Extension(5));
        layout.resize(Extension(5), Shell(1), 0.25, 0.1);
        assert_eq!(layout.visible()[0].width, 0.5);
        assert_eq!(layout.selected, Some(Shell(1)));
        assert_eq!(layout.visible().len(), 2);
    }
}
