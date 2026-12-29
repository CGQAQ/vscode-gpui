//! Variables and Watch as lists with a chosen row. The numbers of values
//! change with every pause, so a row is known by the names that lead to it.
use super::*;
use crate::workbench::repl::ansi::{self, Pen};
use gpui::KeyDownEvent;
use list::List;
use std::collections::HashSet;

/// The names from the top of a list down to a value.
pub(in crate::workbench) type Trail = Vec<String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) enum Pane {
    #[default]
    Variables,
    Watch,
    /// What is inside of the value under the mouse.
    Hover,
}

impl Pane {
    pub const ALL: [Self; 3] = [Self::Variables, Self::Watch, Self::Hover];
}

#[derive(Default)]
pub(in crate::workbench) struct Tree {
    pub list: List<Trail>,
    opened: HashSet<Trail>,
    /// Closed by the user, although the debugger sends their values unasked.
    shut: HashSet<Trail>,
}

pub(in crate::workbench) struct ValueRow<'a> {
    pub trail: Trail,
    /// The value that this one belongs to. A watched expression has none.
    pub parent: Option<i64>,
    /// The place among the values of the parent.
    pub index: usize,
    pub item: &'a Variable,
    pub is_open: bool,
}

impl Tree {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            list: List::new(cx),
            ..Self::default()
        }
    }

    /// Whether the values of a row are wanted. Those of a scope come unasked,
    /// and an extension says itself what is open in its lists.
    fn shows(&self, trail: &Trail, parent: Option<i64>, item: &Variable) -> bool {
        match parent == Some(0) || item.reference < 0 {
            true => !self.shut.contains(trail),
            false => self.opened.contains(trail),
        }
    }
}

impl ValueRow<'_> {
    pub(in crate::workbench) fn is_scope(&self) -> bool {
        self.parent == Some(0)
    }
}

impl Variable {
    /// Take the escape sequences out of a new value. They are only for the eyes.
    pub(in crate::workbench) fn settle(mut self) -> Self {
        if self.styled && self.raw.is_none() {
            let (plain, _) = ansi::read(&self.value, &mut Pen::default());
            self.raw = Some(std::mem::replace(&mut self.value, plain));
        }
        self
    }

    /// Its name and value, as Code - OSS copies them.
    pub(in crate::workbench) fn said(&self) -> String {
        match self.name.as_str() {
            "" => self.value.clone(),
            name => format!("{name}: {}", self.value),
        }
    }

    /// What a search looks at.
    pub(in crate::workbench) fn label(&self) -> String {
        match self.value.as_str() {
            "" => self.name.clone(),
            _ => self.said(),
        }
    }

    /// Whether it has values of its own to show.
    pub(in crate::workbench) fn expands(&self) -> bool {
        !self.lazy
            && (self.reference > 0
                || (self.reference < 0 && self.visualization == Some(self.reference)))
    }
}

impl Debugger {
    pub(in crate::workbench) fn tree(&self, pane: Pane) -> &Tree {
        match pane {
            Pane::Variables => &self.values,
            Pane::Watch => &self.watch,
            Pane::Hover => &self.hover,
        }
    }

    pub(super) fn tree_mut(&mut self, pane: Pane) -> &mut Tree {
        match pane {
            Pane::Variables => &mut self.values,
            Pane::Watch => &mut self.watch,
            Pane::Hover => &mut self.hover,
        }
    }

    pub(in crate::workbench) fn value_rows(&self, pane: Pane) -> Vec<ValueRow<'_>> {
        let mut rows = vec![];
        let (parent, items) = match pane {
            Pane::Variables => (Some(0), self.variables.get(&0)),
            Pane::Watch => (None, Some(&self.watches)),
            Pane::Hover => {
                let around = self.hovered.filter(|id| *id > 0);
                (around, around.and_then(|id| self.variables.get(&id)))
            }
        };
        if let Some(items) = items {
            self.add_rows(self.tree(pane), (parent, items), &[], &mut rows);
        }
        rows
    }

    fn add_rows<'a>(
        &'a self,
        tree: &Tree,
        (parent, items): (Option<i64>, &'a [Variable]),
        above: &[String],
        rows: &mut Vec<ValueRow<'a>>,
    ) {
        let mut names = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            // Two values of one parent can have the same name.
            let count = names.entry(item.name.as_str()).or_insert(0);
            let mut trail = above.to_vec();
            trail.push(match *count {
                0 => item.name.clone(),
                count => format!("{}\0{count}", item.name),
            });
            *count += 1;
            let shows = item.expands() && tree.shows(&trail, parent, item);
            let children = self.variables.get(&item.reference).filter(|_| shows);
            let inside = children.map(|_| trail.clone());
            rows.push(ValueRow {
                trail,
                parent,
                index,
                item,
                is_open: children.is_some(),
            });
            if let (Some(children), Some(trail)) = (children, inside) {
                self.add_rows(tree, (Some(item.reference), children), &trail, rows);
            }
        }
    }

    pub(super) fn value_row(&self, pane: Pane, trail: &Trail) -> Option<ValueRow<'_>> {
        let mut rows = self.value_rows(pane).into_iter();
        rows.find(|row| row.trail == *trail)
    }

    /// The chosen row of the list that was used last.
    pub(super) fn chosen_value(&self, pane: Pane) -> Option<ValueRow<'_>> {
        self.value_row(pane, self.tree(pane).list.chosen.as_ref()?)
    }

    /// New values from the debugger. What the user closed stays closed.
    pub(super) fn receive_variables(&mut self, parent: i64, items: Vec<Variable>) {
        let items = items.into_iter().map(Variable::settle).collect();
        self.replace_variables(parent, Some(items));
    }

    /// The values to ask for, so that the lists look as before the last step.
    pub(super) fn values_to_open(&mut self) -> Vec<i64> {
        let mut found = vec![];
        for pane in Pane::ALL {
            let tree = self.tree(pane);
            for row in self.value_rows(pane) {
                if row.item.expands()
                    && row.item.reference > 0
                    && !self.variables.contains_key(&row.item.reference)
                    && tree.opened.contains(&row.trail)
                {
                    found.push(row.item.reference);
                }
            }
        }
        found.retain(|id| self.asked.insert(*id));
        found
    }

    /// Open or close a value. The answer is the one to ask the debugger for.
    pub(super) fn toggle(&mut self, pane: Pane, trail: &Trail) -> Option<i64> {
        let row = self.value_row(pane, trail).filter(|r| r.item.expands())?;
        let (id, is_open) = (row.item.reference, row.is_open);
        let is_known = self.variables.contains_key(&id);
        let tree = self.tree_mut(pane);
        if is_open {
            tree.opened.remove(trail);
            tree.shut.insert(trail.clone());
            return None;
        }
        tree.shut.remove(trail);
        tree.opened.insert(trail.clone());
        self.asked.insert(id);
        (!is_known).then_some(id)
    }

    /// Close everything in a list. The chosen row moves to the top of its branch.
    pub(super) fn close_values(&mut self, pane: Pane) {
        let rows = self.value_rows(pane).into_iter().filter(|row| row.is_open);
        let open: Vec<_> = rows.map(|row| row.trail).collect();
        let tree = self.tree_mut(pane);
        tree.opened.clear();
        tree.shut.extend(open);
        if let Some(chosen) = &mut tree.list.chosen {
            chosen.truncate(1);
        }
    }

    /// The mouse is over a value. The answer is the one to ask the debugger for.
    pub(in crate::workbench) fn hover_over(&mut self, reference: i64) -> Option<i64> {
        self.end_hover();
        self.hovered = Some(reference);
        let asks = reference > 0 && !self.variables.contains_key(&reference);
        (asks && self.asked.insert(reference)).then_some(reference)
    }

    pub(in crate::workbench) fn end_hover(&mut self) {
        self.hovered = None;
        let tree = &mut self.hover;
        (tree.list.chosen, tree.opened, tree.shut) = Default::default();
        self.hover_scroll.set_offset(Default::default());
        if self.last_pane == Pane::Hover {
            self.last_pane = Pane::default();
        }
    }

    pub(super) fn forget_open_values(&mut self) {
        for pane in Pane::ALL {
            let tree = self.tree_mut(pane);
            tree.opened.clear();
            tree.shut.clear();
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn values_focused(&self, pane: Pane, window: &Window) -> bool {
        self.debug.tree(pane).list.is_focused(window)
    }

    pub(in crate::workbench) fn choose_value(
        &mut self,
        pane: Pane,
        trail: Trail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.debug.last_pane = pane;
        let list = &mut self.debug.tree_mut(pane).list;
        list.chosen = Some(trail);
        if let Some(focus) = &list.focus {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn toggle_value(
        &mut self,
        pane: Pane,
        trail: &Trail,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.debug.toggle(pane, trail) {
            self.variable_action("variables", id);
        }
        // What was open inside of a value opens with it.
        self.reopen_values();
        cx.notify();
    }

    pub(super) fn reopen_values(&mut self) {
        for id in self.debug.values_to_open() {
            self.variable_action("variables", id);
        }
    }

    pub(in crate::workbench) fn value_list_key(
        &mut self,
        pane: Pane,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.values_focused(pane, window) {
            return;
        }
        self.debug.last_pane = pane;
        let list = list_commands::List::Values(pane);
        if event.keystroke.modifiers != Default::default() {
            if self.type_to(list, event, cx) {
                cx.stop_propagation();
            }
            return;
        }
        let typing = self.seeks_in(list);
        let rows = self.debug.shown_values(pane);
        let chosen = self.debug.tree(pane).list.chosen.as_ref();
        let at = rows.iter().position(|row| Some(&row.trail) == chosen);
        let row = at.map(|at| &rows[at]);
        let key = event.keystroke.key.as_str();
        let toggles = row.is_some_and(|row| match key {
            "enter" => true,
            "space" => !typing,
            "right" => row.item.expands() && !row.is_open,
            "left" => row.is_open,
            _ => false,
        });
        let next = match (key, row) {
            _ if toggles => None,
            // Into an open value, or out to the one that this one belongs to.
            ("right", Some(row)) => row.is_open.then(|| at.map(|at| at + 1)).flatten(),
            ("left", Some(row)) => {
                let above = &row.trail[..row.trail.len() - 1];
                rows.iter().position(|other| other.trail == above)
            }
            _ if tree_find::moves(key) => tree_find::step(self.stops(list), rows.len(), at, key),
            _ => {
                if self.type_to(list, event, cx) {
                    cx.stop_propagation();
                }
                return;
            }
        };
        let next = next
            .and_then(|next| rows.get(next))
            .map(|row| row.trail.clone());
        let toggled = row.filter(|_| toggles).map(|row| row.trail.clone());
        if let Some(trail) = toggled {
            self.toggle_value(pane, &trail, cx);
        }
        if next.is_some() {
            let list = &mut self.debug.tree_mut(pane).list;
            list.chosen = next;
            list.reveal.set(true);
            cx.notify();
        }
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(name: &str, reference: i64) -> Variable {
        Variable {
            name: name.into(),
            reference,
            ..Default::default()
        }
    }

    fn trails(debug: &Debugger, pane: Pane) -> Vec<String> {
        let rows = debug.value_rows(pane).into_iter();
        rows.map(|row| row.trail.join("/").replace('\0', "#"))
            .collect()
    }

    fn trail(names: &[&str]) -> Trail {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn paused() -> Debugger {
        let mut debug = Debugger::default();
        debug.receive_variables(0, vec![value("Locals", 1)]);
        debug.receive_variables(1, vec![value("a", 0), value("box", 2), value("a", 0)]);
        debug
    }

    #[test]
    fn rows_follow_the_values_and_tell_equal_names_apart() {
        let mut debug = paused();
        let rows = ["Locals", "Locals/a", "Locals/box", "Locals/a#1"];
        assert_eq!(trails(&debug, Pane::Variables), rows);
        assert_eq!(
            debug.toggle(Pane::Variables, &trail(&["Locals", "box"])),
            Some(2)
        );
        debug.receive_variables(2, vec![value("width", 0)]);
        let rows = [
            "Locals",
            "Locals/a",
            "Locals/box",
            "Locals/box/width",
            "Locals/a#1",
        ];
        assert_eq!(trails(&debug, Pane::Variables), rows);
        let rows = debug.value_rows(Pane::Variables);
        assert_eq!((rows[4].parent, rows[4].index), (Some(1), 2));
        assert!(rows[0].is_scope() && !rows[1].is_scope());
        assert_eq!(
            debug.toggle(Pane::Variables, &trail(&["Locals", "a"])),
            None
        );
    }

    #[test]
    fn open_values_open_again_after_a_step_and_closed_ones_stay_closed() {
        let mut debug = paused();
        debug.toggle(Pane::Variables, &trail(&["Locals", "box"]));
        debug.receive_variables(2, vec![value("width", 0)]);
        assert!(debug.values_to_open().is_empty());
        // The next pause gives other numbers to the same values.
        debug.clear_values();
        debug.receive_variables(0, vec![value("Locals", 11)]);
        assert!(debug.values_to_open().is_empty());
        debug.receive_variables(11, vec![value("a", 0), value("box", 12)]);
        assert_eq!(debug.values_to_open(), [12]);
        assert!(debug.values_to_open().is_empty(), "each is asked for once");

        let locals = trail(&["Locals"]);
        assert_eq!(debug.toggle(Pane::Variables, &locals), None);
        debug.clear_values();
        debug.receive_variables(0, vec![value("Locals", 21)]);
        debug.receive_variables(21, vec![value("a", 0)]);
        assert_eq!(trails(&debug, Pane::Variables), ["Locals"]);
        // They are here already.
        assert_eq!(debug.toggle(Pane::Variables, &locals), None);
        assert_eq!(trails(&debug, Pane::Variables), ["Locals", "Locals/a"]);
    }

    #[test]
    fn a_value_opens_at_one_place_only_also_inside_of_itself() {
        let mut debug = paused();
        let me = |count| trail(&["Locals", "box", "me", "me", "me"][..count]);
        debug.toggle(Pane::Variables, &me(2));
        debug.receive_variables(2, vec![value("me", 2)]);
        let rows = ["Locals", "Locals/a", "Locals/box", "Locals/box/me"];
        assert_eq!(trails(&debug, Pane::Variables)[..4], rows);
        for count in 3..=5 {
            assert_eq!(debug.toggle(Pane::Variables, &me(count)), None);
        }
        assert_eq!(trails(&debug, Pane::Variables).len(), 8);
        debug.toggle(Pane::Variables, &me(3));
        assert_eq!(trails(&debug, Pane::Variables).len(), 5);
        // A long list is there to its end.
        debug.receive_variables(1, (0..3000).map(|n| value(&n.to_string(), 0)).collect());
        assert_eq!(trails(&debug, Pane::Variables).len(), 3001);
    }

    #[test]
    fn closing_all_keeps_a_row_chosen_and_values_that_load_later_wait() {
        let mut debug = paused();
        debug.values.list.chosen = Some(trail(&["Locals", "box"]));
        debug.close_values(Pane::Variables);
        assert_eq!(trails(&debug, Pane::Variables), ["Locals"]);
        let row = debug.chosen_value(Pane::Variables).unwrap();
        assert_eq!(row.trail, ["Locals"]);

        let lazy = Variable {
            lazy: true,
            ..value("size", 5)
        };
        assert!(!lazy.expands());
        assert!(value("box", 5).expands());
        assert!(!value("other", -3).expands());
    }

    #[test]
    fn the_hover_shows_what_is_inside_of_a_value() {
        let mut debug = paused();
        let item = |name: &str, reference| Variable {
            name: name.into(),
            reference,
            ..Default::default()
        };
        assert!(debug.value_rows(Pane::Hover).is_empty());
        // A value without parts has no list.
        assert_eq!(debug.hover_over(0), None);
        assert!(debug.value_rows(Pane::Hover).is_empty());
        assert_eq!(debug.hover_over(70), Some(70));
        // The question is on its way.
        assert_eq!(debug.hover_over(70), None);
        debug.receive_variables(70, vec![item("a", 0), item("b", 71)]);
        assert_eq!(trails(&debug, Pane::Hover), ["a", "b"]);
        assert_eq!(debug.toggle(Pane::Hover, &trail(&["b"])), Some(71));
        debug.receive_variables(71, vec![item("c", 0)]);
        assert_eq!(trails(&debug, Pane::Hover), ["a", "b", "b/c"]);
        debug.last_pane = Pane::Hover;
        // The next one starts anew, with values that are known already.
        assert_eq!(debug.hover_over(70), None);
        assert_eq!(trails(&debug, Pane::Hover), ["a", "b"]);
        assert_eq!(debug.last_pane, Pane::Variables);
        debug.end_hover();
        assert!(debug.value_rows(Pane::Hover).is_empty());
    }

    #[test]
    fn a_watched_value_opens_beside_the_same_one_in_variables() {
        let mut debug = paused();
        debug.context = Some("now".into());
        debug.restore_watches(vec!["box".into()]);
        debug.context = Some("now".into());
        debug.accept_watch("now".into(), value("box", 9));
        assert_eq!(debug.toggle(Pane::Watch, &trail(&["box"])), Some(9));
        debug.receive_variables(9, vec![value("width", 0)]);
        assert_eq!(trails(&debug, Pane::Watch), ["box", "box/width"]);
        let rows = debug.value_rows(Pane::Watch);
        assert_eq!((rows[0].parent, rows[1].parent), (None, Some(9)));
    }
}
