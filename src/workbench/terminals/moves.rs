//! Where terminals go when someone drags them, and files that fall on one.
use super::{layout::Slot, *};
use crate::workbench::editor_layout::Direction;

#[cfg(feature = "smoke")]
#[path = "../smoke/terminal_drag.rs"]
pub(in crate::workbench) mod probe;

/// A terminal under the mouse shows up after this time.
const REST: Duration = Duration::from_millis(500);

/// A place in the panel for terminals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Spot {
    /// Beside a terminal, in its group.
    Beside { id: Id, after: bool },
    /// The row of a terminal in the list.
    Row(Id),
    /// Below all others.
    End,
}

/// The row under the mouse, and what shows its terminal soon.
#[derive(Default)]
pub(super) struct Rest(Option<(Id, gpui::Task<()>)>);

impl Layout {
    /// Put these terminals at the place of another one. In the same group they
    /// move alone, else their whole groups do.
    fn carry(&mut self, ids: &[Id], target: Id) {
        let Some((group, at)) = self.location(target) else {
            return;
        };
        let mut from: Vec<_> = (ids.iter())
            .filter_map(|id| Some(self.location(*id)?.0))
            .collect();
        from.sort_unstable();
        from.dedup();
        match from[..] {
            [] => {}
            [only] if only == group => {
                shift(&mut self.groups[group], at, |slot| ids.contains(&slot.id))
            }
            _ => {
                let mut ix = 0..;
                shift(&mut self.groups, group, |_| {
                    ix.next().is_some_and(|ix| from.contains(&ix))
                });
            }
        }
    }

    fn carry_to_end(&mut self, ids: &[Id]) {
        let (moved, rest) = (self.groups.drain(..))
            .partition(|group: &Vec<Slot>| group.iter().any(|slot| ids.contains(&slot.id)));
        self.groups = rest;
        self.groups.extend::<Vec<_>>(moved);
    }

    /// Put a terminal beside another one.
    fn put(&mut self, id: Id, target: Id, after: bool) {
        if id == target || !self.contains(id) {
            return;
        }
        let Some((group, _)) = self.location(target) else {
            return;
        };
        let selected = self.selected;
        if self.location(id).is_some_and(|(from, _)| from != group) {
            self.join(id, target);
        }
        self.selected = selected;
        let Some((group, at)) = self.location(target) else {
            return;
        };
        let slots = &mut self.groups[group];
        let Some(from) = slots.iter().position(|slot| slot.id == id) else {
            return;
        };
        let slot = slots.remove(from);
        let at = at - usize::from(from < at) + usize::from(after);
        slots.insert(at, slot);
    }
}

/// Move some items to the place of another one: behind it if the first of them
/// comes from above, else in front of it.
fn shift<T>(items: &mut Vec<T>, target: usize, moves: impl FnMut(&T) -> bool) {
    let moves: Vec<bool> = items.iter().map(moves).collect();
    let Some(first) = moves.iter().position(|moves| *moves) else {
        return;
    };
    let end = target + usize::from(first < target);
    let before = moves[..end].iter().filter(|moves| !**moves).count();
    let mut flags = moves.into_iter();
    let (moved, mut rest): (Vec<_>, Vec<_>) =
        (items.drain(..)).partition(|_| flags.next() == Some(true));
    let tail = rest.split_off(before);
    items.extend(rest.into_iter().chain(moved).chain(tail));
}

impl Workbench {
    pub(in crate::workbench) fn terminals_to_spot(
        &mut self,
        ids: &[Id],
        spot: Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminals.rest = Rest::default();
        for id in ids {
            if let Some(ix) = self.editor_index_for_terminal(*id) {
                self.terminal_to_panel(ix, w, cx);
            }
        }
        let layout = &mut self.terminals.layout;
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| layout.contains(*id))
            .collect();
        let Some(first) = ids.first() else {
            return;
        };
        match spot {
            Spot::Row(target) => layout.carry(&ids, target),
            Spot::End => layout.carry_to_end(&ids),
            Spot::Beside { id, after: true } => {
                (ids.iter().rev()).for_each(|other| layout.put(*other, id, true));
            }
            Spot::Beside { id, after: false } => {
                ids.iter().for_each(|other| layout.put(*other, id, false));
            }
        }
        layout.selected = Some(*first);
        self.terminals.list.at = Some(*first);
        self.terminals.list.chosen.only(*first);
        self.sync_terminal_selection();
        cx.notify();
    }

    /// Move terminals of the panel into a group of editors, or into a new one
    /// at a side of it.
    pub(in crate::workbench) fn terminals_to_group(
        &mut self,
        ids: &[Id],
        mut group: usize,
        side: Option<Direction>,
        slot: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminals.rest = Rest::default();
        let stays = |id: &Id| (self.terminals.panes.get(id)).is_none_or(|pane| pane.panel_only);
        if !ids.iter().all(stays)
            && let Some(side) = side
            && self.groups.add_empty(group, side)
        {
            group += usize::from(side.positive());
        }
        self.terminals.list.chosen = Default::default();
        for (ix, id) in ids.iter().enumerate() {
            let Some(tab) = self.take_from_panel(*id, cx) else {
                continue;
            };
            let placement = host::Placement {
                column: Some(group as i32),
                preview: Some(false),
                ..Default::default()
            };
            let tab = self.place_tab(tab, placement, w, cx);
            if let Some(slot) = slot.map(|slot| slot + ix)
                && self.groups.insert_at(tab, group, slot)
            {
                self.auto_lock(tab);
                self.activate(tab, w, cx);
            }
        }
        cx.notify();
    }

    /// The terminal of an editor tab.
    pub(in crate::workbench) fn tab_terminal(&self, ix: usize) -> Option<Id> {
        match self.tabs.get(ix)? {
            Tab::Terminal(page) => Some(page.terminal_id()),
            _ => None,
        }
    }

    /// Type the path of a file in a terminal, and go there.
    pub(in crate::workbench) fn type_path_in(
        &mut self,
        id: Id,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminals.rest = Rest::default();
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.clone();
        self.go_to_terminal(id, w, cx);
        term.update(cx, |term, cx| term.type_path(path, cx));
    }

    /// Something is dragged, and the mouse is or is not over this row.
    pub(in crate::workbench) fn rest_on_terminal(
        &mut self,
        id: Id,
        here: bool,
        cx: &mut Context<Self>,
    ) {
        let known = (self.terminals.rest.0.as_ref()).is_some_and(|(known, _)| *known == id);
        if known == here {
            return;
        }
        self.terminals.rest = Rest(here.then(|| {
            let show = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let _ = this.update(cx, |app, cx| {
                    if cx.has_active_drag() && app.terminals.layout.contains(id) {
                        app.terminals.layout.selected = Some(id);
                        app.sync_terminal_selection();
                        cx.notify();
                    }
                });
            });
            (id, show)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "12 3" has 1 and 2 beside each other, and 3 alone.
    fn layout(groups: &str) -> Layout {
        let mut layout = Layout::default();
        for group in groups.split(' ') {
            let ids = group.bytes().map(|n| (Id::Shell(u64::from(n - b'0')), 1.));
            layout.recall(vec![ids.collect()], None);
        }
        layout
    }

    fn shown(layout: &Layout) -> String {
        let groups = layout.groups.iter().map(|group| {
            let ids = group.iter().map(|slot| match slot.id {
                Id::Shell(id) => id.to_string(),
                _ => unreachable!(),
            });
            ids.collect::<String>()
        });
        groups.collect::<Vec<_>>().join(" ")
    }

    fn ids<const N: usize>(ids: [u64; N]) -> [Id; N] {
        ids.map(Id::Shell)
    }

    #[test]
    fn rows_take_the_place_of_the_one_below_the_mouse() {
        let carried = |groups, moved: &[Id], target| {
            let mut layout = layout(groups);
            layout.carry(moved, Id::Shell(target));
            shown(&layout)
        };
        assert_eq!(carried("1 2 3", &ids([1]), 2), "2 1 3");
        assert_eq!(carried("1 2 3", &ids([3]), 1), "3 1 2");
        assert_eq!(carried("1 2 3", &ids([1]), 1), "1 2 3");
        // A group stays together, unless its own terminals change places.
        assert_eq!(carried("12 3 4", &ids([2]), 3), "3 12 4");
        assert_eq!(carried("1 234", &ids([2]), 4), "1 342");
        assert_eq!(carried("1 234", &ids([4, 3]), 2), "1 342");
        assert_eq!(carried("1 2 3 4", &ids([1, 3]), 4), "2 4 1 3");
        assert_eq!(carried("1 2 3 4", &ids([2, 4]), 1), "2 4 1 3");
        assert_eq!(carried("1 2 3", &ids([1, 3]), 2), "2 1 3");
        assert_eq!(carried("1 2", &ids([9]), 2), "1 2");
        assert_eq!(carried("1 2", &ids([1]), 9), "1 2");
    }

    #[test]
    fn the_space_below_the_rows_is_the_end() {
        let mut layout = layout("12 3 4");
        layout.carry_to_end(&ids([2, 3]));
        assert_eq!(shown(&layout), "4 12 3");
        layout.carry_to_end(&[]);
        assert_eq!(shown(&layout), "4 12 3");
    }

    #[test]
    fn a_side_of_a_terminal_makes_a_split() {
        let put = |groups, id, target, after| {
            let mut layout = layout(groups);
            layout.selected = Some(Id::Shell(1));
            layout.put(Id::Shell(id), Id::Shell(target), after);
            assert_eq!(layout.selected, Some(Id::Shell(1)));
            for group in &layout.groups {
                let whole: f32 = group.iter().map(|slot| slot.width).sum();
                assert!((whole - 1.).abs() < 0.001);
            }
            shown(&layout)
        };
        assert_eq!(put("1 2 3", 1, 3, true), "2 31");
        assert_eq!(put("1 2 3", 1, 3, false), "2 13");
        assert_eq!(put("123", 1, 2, true), "213");
        assert_eq!(put("123", 3, 1, false), "312");
        assert_eq!(put("123", 1, 2, false), "123");
        assert_eq!(put("12 34", 2, 3, true), "1 324");
        assert_eq!(put("1 2", 2, 2, true), "1 2");
        assert_eq!(put("1 2", 9, 2, true), "1 2");
    }
}
