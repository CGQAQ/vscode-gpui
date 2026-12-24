//! The variables of a notebook, for a view in Run and Debug. The extension host
//! tells which rows there are. This is the list with its keys and commands.
use super::*;
use crate::host::notebook::Variable;
use crate::workbench::locale::NativeMenu;
use debug::list::{List, step};
use gpui::{KeyDownEvent, UniformListScrollHandle};
use std::cell::Cell as Flag;

pub(super) const OPEN: &str = "notebook.openVariablesView";
pub(super) const FOCUS: &str = "workbench.notebook.variables.focus";
const VIEW: &str = "workbench.notebook.variables";
/// Copies the value. All others in a menu are commands of extensions.
pub(in crate::workbench) const COPY: &str =
    "workbench.debug.viewlet.action.copyWorkspaceVariableValue";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, OPEN | FOCUS)
}

/// What a menu does with a row.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct RowCommand {
    key: String,
    id: String,
}

#[derive(Default)]
pub(in crate::workbench) struct Variables {
    /// The view comes with the first kernel that has variables, and stays.
    pub is_known: bool,
    pub is_closed: bool,
    pub is_repl: bool,
    pub rows: Vec<Variable>,
    pub list: List<String>,
    pub scroll: UniformListScrollHandle,
    /// Whether this frame has the list, and whether the host knows that.
    pub is_drawn: Flag<bool>,
    is_told: bool,
}

impl Variables {
    pub(in crate::workbench) fn new(cx: &mut App) -> Self {
        Self {
            list: List::new(cx),
            ..Self::default()
        }
    }

    /// The next extension host starts without them.
    pub(in crate::workbench) fn disconnect(&mut self) {
        (self.is_known, self.is_told) = (false, false);
        self.rows.clear();
    }

    /// The name of the view while it has the keyboard.
    pub(in crate::workbench) fn focused_view(&self, w: &Window) -> Option<&'static str> {
        self.list.is_focused(w).then_some(VIEW)
    }

    pub(in crate::workbench) fn place(&self) -> Option<usize> {
        let chosen = self.list.chosen.as_ref()?;
        self.rows.iter().position(|row| row.key == *chosen)
    }

    /// Other rows are there. A chosen row that is gone gives way to its neighbor.
    fn receive(&mut self, is_repl: bool, rows: Vec<Variable>) {
        let at = self.place();
        (self.is_known, self.is_repl, self.rows) = (true, is_repl, rows);
        if self.place().is_none() {
            let near = at.map(|at| at.min(self.rows.len().saturating_sub(1)));
            self.list.chosen = near.and_then(|at| Some(self.rows.get(at)?.key.clone()));
        }
    }

    /// The row that this one is in.
    fn above(&self, at: usize) -> Option<usize> {
        let depth = self.rows[at].depth;
        (0..at).rev().find(|&other| self.rows[other].depth < depth)
    }

    fn choose(&mut self, at: usize) {
        if let Some(row) = self.rows.get(at) {
            self.list.chosen = Some(row.key.clone());
            self.scroll
                .scroll_to_item(at, gpui::ScrollStrategy::Nearest);
        }
    }

    pub(in crate::workbench) fn menu(&self, at: usize) -> NativeMenu {
        let Some(row) = self.rows.get(at) else {
            return NativeMenu::new();
        };
        let copy = (!row.value.is_empty()).then(|| host::MenuEntry {
            icon: None,
            icon_id: None,
            id: Some(COPY.into()),
            title: "Copy Value".into(),
            split: false,
            group: String::new(),
            order: 0.,
            visible: 1,
            enabled: 1,
            children: vec![],
            alt: None,
        });
        menus::Contributions::build_menu(copy.iter().chain(&row.menu), 1, &|item, id| {
            let (key, id) = (row.key.clone(), id.to_owned());
            (item.title.clone(), Box::new(RowCommand { key, id }))
        })
    }

    /// What an item in the menu of a row does.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn act(&self, at: usize, id: &str) -> RowCommand {
        RowCommand {
            key: self.rows[at].key.clone(),
            id: id.to_owned(),
        }
    }

    /// The rows as text, with a mark at the chosen one.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn sketch(&self) -> Vec<String> {
        let at = self.place();
        let rows = self.rows.iter().enumerate();
        rows.map(|(ix, row)| {
            let mark = if at == Some(ix) { ">" } else { " " };
            let arrow = match (row.expands, row.open) {
                (false, _) => "",
                (_, true) => "- ",
                _ => "+ ",
            };
            let space = "  ".repeat(row.depth);
            format!("{mark}{space}{arrow}{} {}", row.name, row.value)
        })
        .collect()
    }
}

impl Workbench {
    pub(super) fn variables_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == OPEN && !self.variables.is_known {
            // Without the view, there is a list to pick from.
            return self.cell_action(id, None, w, cx);
        }
        self.show_side(Sidebar::Debug, w, cx);
        if !self.trust.trusted || !self.variables.is_known {
            return;
        }
        self.variables.is_closed = false;
        let at = self.variables.place().unwrap_or(0);
        self.choose_variable(at, w, cx);
    }

    pub(in crate::workbench) fn choose_variable(
        &mut self,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.variables.choose(at);
        if let Some(focus) = &self.variables.list.focus {
            w.focus(focus, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn receive_variables(
        &mut self,
        is_repl: bool,
        rows: Vec<Variable>,
        cx: &mut Context<Self>,
    ) {
        self.variables.receive(is_repl, rows);
        cx.notify();
    }

    /// A kernel is only asked for variables that someone can see.
    pub(in crate::workbench) fn sync_variables(&self, cx: &mut Context<Self>) {
        if self.variables.is_known {
            let app = cx.weak_entity();
            // By then it is known whether this frame has the list.
            cx.defer(move |cx| {
                let _ = app.update(cx, |app, _| app.tell_variables());
            });
        }
    }

    fn tell_variables(&mut self) {
        let shown = self.variables.is_drawn.take();
        if std::mem::replace(&mut self.variables.is_told, shown) != shown {
            self.send(json!({"type":"notebook","op":"variableView","shown":shown}));
        }
    }

    pub(in crate::workbench) fn open_variable(&self, at: usize, open: bool) {
        if let Some(row) = self.variables.rows.get(at).filter(|row| row.expands) {
            self.send(json!({"type":"notebook","op":"variableOpen","key":row.key,"open":open}));
        }
    }

    pub(in crate::workbench) fn variable_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.variables;
        if event.keystroke.modifiers != Default::default() {
            return;
        }
        let (at, count) = (state.place(), state.rows.len());
        let key = event.keystroke.key.as_str();
        let is_open = at.is_some_and(|at| state.rows[at].open);
        match (key, at) {
            ("right", Some(at)) if is_open => state.choose(at + 1),
            ("right", Some(at)) => self.open_variable(at, true),
            ("left", Some(at)) if !is_open => {
                if let Some(above) = state.above(at) {
                    state.choose(above);
                }
            }
            ("left", Some(at)) => self.open_variable(at, false),
            ("enter" | "space", Some(at)) => self.open_variable(at, !is_open),
            _ => match step(count, at, key) {
                Some(next) => state.choose(next),
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::workbench) fn run_variable(
        &mut self,
        RowCommand { key, id }: &RowCommand,
        cx: &mut Context<Self>,
    ) {
        if id != COPY {
            self.send(json!({"type":"notebook","op":"variableCommand","key":key,"command":id}));
        } else if let Some(row) = self.variables.rows.iter().find(|row| row.key == *key) {
            self.copy_text(row.value.clone(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(list: &[(&str, usize)]) -> Vec<Variable> {
        let row = |(key, depth): &(&str, usize)| Variable {
            key: (*key).into(),
            depth: *depth,
            ..Default::default()
        };
        list.iter().map(row).collect()
    }

    #[test]
    fn the_chosen_row_stays_or_gives_way_to_its_neighbor() {
        let mut state = Variables::default();
        state.receive(false, rows(&[("a", 0), ("b", 0), ("c", 0)]));
        assert!(state.is_known && state.list.chosen.is_none());
        state.choose(2);
        state.receive(false, rows(&[("c", 0), ("d", 0)]));
        assert_eq!(state.place(), Some(0));
        state.choose(1);
        state.receive(false, rows(&[("a", 0)]));
        assert_eq!(state.list.chosen.as_deref(), Some("a"));
        state.receive(false, vec![]);
        assert_eq!(state.list.chosen, None);
    }

    #[test]
    fn left_goes_to_the_row_that_a_row_is_in() {
        let mut state = Variables::default();
        state.receive(
            true,
            rows(&[("a", 0), ("b", 1), ("c", 2), ("d", 1), ("e", 0)]),
        );
        let above: Vec<_> = (0..5).map(|at| state.above(at)).collect();
        assert_eq!(above, [None, Some(0), Some(1), Some(0), None]);
    }

    #[test]
    fn a_row_without_a_value_or_commands_has_no_menu() {
        let mut state = Variables::default();
        state.receive(false, rows(&[("a", 0)]));
        assert!(state.menu(0).is_empty() && state.menu(1).is_empty());
        state.rows[0].value = "1".into();
        assert!(!state.menu(0).is_empty());
    }
}
