//! What can be done with a value in Variables and Watch.
use super::*;
use gpui::OperatingSystem;
use host::debug::AccessType;
use values::{Pane, ValueRow};

const COPY: &str = "workbench.debug.viewlet.action.copyValue";
const COPY_EXPRESSION: &str = "debug.copyEvaluatePath";
const ADD: &str = "debug.addToWatchExpressions";
const SET: &str = "debug.setVariable";
const SET_WATCHED: &str = "debug.setWatchExpression";
const RENAME: &str = "debug.renameWatchExpression";
const REMOVE: &str = "debug.removeWatchExpression";
const COPY_WATCHED: &str = "debug.copyWatchExpression";
const COPY_ALL: &str = "workbench.debug.viewlet.action.copyAllWatchExpressions";
const ON_READ: &str = "debug.breakWhenValueIsRead";
const ON_CHANGE: &str = "debug.breakWhenValueChanges";
const ON_ACCESS: &str = "debug.breakWhenValueIsAccessed";
const CLOSE_VARIABLES: &str = "variables.collapse";
const CLOSE_WATCHED: &str = "watch.collapse";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        COPY | COPY_EXPRESSION
            | ADD
            | SET
            | SET_WATCHED
            | RENAME
            | REMOVE
            | COPY_WATCHED
            | COPY_ALL
            | ON_READ
            | ON_CHANGE
            | ON_ACCESS
            | memory::VIEW
            | CLOSE_VARIABLES
            | CLOSE_WATCHED
    )
}

/// The keys of both lists: the command, the key with Ctrl as `cmd-`, and the list.
pub(super) fn keys(os: OperatingSystem) -> [(&'static str, &'static str, &'static str); 5] {
    let (edit, remove) = match os {
        OperatingSystem::Mac => ("enter", "cmd-backspace"),
        _ => ("f2", "delete"),
    };
    [
        (COPY, "cmd-c", "Variables || Watch"),
        (SET, edit, "Variables"),
        (COPY_WATCHED, "cmd-alt-c", "Watch"),
        (RENAME, edit, "Watch"),
        (REMOVE, remove, "Watch"),
    ]
}

/// The entries for a value. What cannot be done with it is left out.
fn entries(pane: Pane, row: &ValueRow) -> Vec<Vec<(&'static str, &'static str)>> {
    let is_expression = row.parent.is_none();
    let has_name = row.item.evaluate_name.is_some();
    let when = |can: bool, title, id| can.then_some((title, id));
    let groups = match pane {
        Pane::Variables if row.is_scope() => vec![],
        Pane::Variables => vec![
            vec![when(row.item.editable, "Set Value…", SET)],
            vec![
                when(true, "Copy Value", COPY),
                when(has_name, "Copy as Expression", COPY_EXPRESSION),
            ],
            vec![when(has_name, "Add to Watch", ADD)],
        ],
        Pane::Watch => vec![
            vec![
                when(true, "Add Expression…", "debug.watchAdd"),
                when(is_expression, "Edit Expression…", RENAME),
                when(is_expression, "Copy Expression", COPY_WATCHED),
                when(row.item.editable, "Set Value…", SET_WATCHED),
                when(!is_expression || row.item.evaluated, "Copy Value", COPY),
                when(has_name, "Copy as Expression", COPY_EXPRESSION),
                when(true, "Copy All", COPY_ALL),
            ],
            vec![
                when(is_expression, "Remove Expression", REMOVE),
                when(true, "Remove All Expressions", "debug.watchClear"),
            ],
        ],
    };
    let groups = groups
        .into_iter()
        .map(|g| g.into_iter().flatten().collect());
    groups.filter(|group: &Vec<_>| !group.is_empty()).collect()
}

impl Debugger {
    pub(in crate::workbench) fn value_menu(&self, pane: Pane, row: &ValueRow) -> NativeMenu {
        let mut menu = NativeMenu::new();
        for group in entries(pane, row) {
            if !menu.is_empty() {
                menu = menu.separator();
            }
            for (title, id) in group {
                menu = menu.menu(title, Box::new(Cmd(id)));
            }
        }
        if self.memory_of(row.item).is_some() {
            if !menu.is_empty() {
                menu = menu.separator();
            }
            menu = menu.menu("View Binary Data", Box::new(Cmd(memory::VIEW)));
        }
        if self.data_target(row.parent, row.item).is_some() {
            menu = menu
                .separator()
                .menu("Break on Value Read", Box::new(Cmd(ON_READ)))
                .menu("Break on Value Change", Box::new(Cmd(ON_CHANGE)))
                .menu("Break on Value Access", Box::new(Cmd(ON_ACCESS)));
        }
        menu
    }

    /// Put an expression into Watch, or find the row that it has already.
    fn watch(&mut self, expression: &str) -> bool {
        let is_new = !self.watches.iter().any(|row| row.name == expression);
        if is_new {
            self.watches.push(Variable::pending(expression.to_owned()));
        }
        self.watch.list.chosen = Some(vec![expression.to_owned()]);
        self.watch.list.reveal.set(true);
        is_new
    }

    /// Remove an expression. The next one takes its place as the chosen row.
    fn unwatch(&mut self, expression: &str) {
        let Some(at) = self.watches.iter().position(|row| row.name == expression) else {
            return;
        };
        self.watches.remove(at);
        let chosen = self.watch.list.chosen.as_ref();
        if chosen.is_some_and(|trail| trail[0] == expression) {
            let next = self.watches.get(at).or(self.watches.last());
            self.watch.list.chosen = next.map(|row| vec![row.name.clone()]);
        }
    }

    fn watched_text(&self) -> String {
        let rows = self.watches.iter();
        let rows: Vec<_> = rows
            .map(|row| format!("{}: {}", row.name, row.value))
            .collect();
        rows.join("\n")
    }
}

impl Workbench {
    pub(in crate::workbench) fn add_watch(&mut self, expression: &str, cx: &mut Context<Self>) {
        let expression = expression.trim();
        if !expression.is_empty() {
            self.unfold(Inner::Watch);
            if self.debug.watch(expression) {
                self.request_watch(expression);
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn remove_watch(&mut self, expression: &str, cx: &mut Context<Self>) {
        self.debug.unwatch(expression);
        cx.notify();
    }

    pub(super) fn value_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pane = match id {
            SET | CLOSE_VARIABLES => Pane::Variables,
            SET_WATCHED | RENAME | REMOVE | COPY_WATCHED | COPY_ALL | CLOSE_WATCHED => Pane::Watch,
            _ if self.values_focused(Pane::Watch, window) => Pane::Watch,
            _ if self.values_focused(Pane::Variables, window) => Pane::Variables,
            _ => self.debug.last_pane,
        };
        match id {
            CLOSE_VARIABLES | CLOSE_WATCHED => {
                self.debug.close_values(pane);
                return cx.notify();
            }
            COPY_ALL => return self.copy_text(self.debug.watched_text(), cx),
            _ => {}
        }
        let Some(row) = self.debug.chosen_value(pane) else {
            return;
        };
        let (parent, name) = (row.parent, row.item.name.clone());
        let expression = row.item.evaluate_name.clone();
        let access = match id {
            ON_READ => Some(AccessType::Read),
            ON_CHANGE => Some(AccessType::Write),
            ON_ACCESS => Some(AccessType::ReadWrite),
            _ => None,
        };
        if access.is_some() {
            if let Some(mut target) = self.debug.data_target(parent, row.item) {
                target.access = access;
                self.add_data(&target, window, cx);
            }
            return;
        }
        match id {
            memory::VIEW => {
                self.debug.last_pane = pane;
                self.view_memory(window, cx);
            }
            COPY => self.copy_value(pane, cx),
            COPY_EXPRESSION => {
                if let Some(expression) = expression {
                    self.copy_text(expression, cx);
                }
            }
            ADD => {
                if let Some(expression) = expression {
                    self.add_watch(&expression, cx);
                }
            }
            SET | SET_WATCHED if row.item.editable => match row.item.visualization {
                Some(handle) => self.variable_action("editVisualization", handle),
                None => self.edit_debug_value(parent, &name, window, cx),
            },
            RENAME if parent.is_none() => self.edit_watch(Some(&name), window, cx),
            REMOVE if parent.is_none() => self.remove_watch(&name, cx),
            COPY_WATCHED => self.copy_text(name, cx),
            _ => {}
        }
    }

    /// The list can show a short form. The debugger knows the whole value.
    fn copy_value(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let Some(row) = self.debug.chosen_value(pane).filter(|r| !r.is_scope()) else {
            return;
        };
        let item = row.item;
        // Only text that names the value is safe to evaluate again.
        let expression = match row.parent {
            None if item.evaluated => Some(&item.name),
            None => None,
            Some(_) => item.evaluate_name.as_ref(),
        };
        match (expression, &self.debug.context) {
            (Some(expression), Some(context)) => {
                let view = match pane {
                    Pane::Variables => "variables",
                    Pane::Watch => "watch",
                };
                self.send(
                    json!({"type":"debug","action":"copyValue","context":context,
                    "sessionId":self.debug.session_id,"view":view,"expression":expression,
                    "value":item.value}),
                );
            }
            (None, Some(_)) => self.copy_text(item.value.clone(), cx),
            _ => {}
        }
    }

    pub(in crate::workbench) fn show_lazy(&self, parent: i64, index: usize) {
        self.send(
            json!({"type":"debug","action":"lazy","parent":parent,"index":index,
            "sessionId":self.debug.session_id,"context":self.debug.context}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(pane: Pane, parent: Option<i64>, item: &Variable) -> Vec<Vec<&'static str>> {
        let row = ValueRow {
            trail: vec![],
            parent,
            index: 0,
            item,
            is_open: false,
        };
        let groups = entries(pane, &row).into_iter();
        groups
            .map(|group| group.into_iter().map(|(title, _)| title).collect())
            .collect()
    }

    #[test]
    fn a_menu_has_only_what_the_value_allows() {
        let plain = Variable::default();
        let full = Variable {
            editable: true,
            evaluated: true,
            evaluate_name: Some("box.width".into()),
            ..Default::default()
        };
        assert!(titles(Pane::Variables, Some(0), &full).is_empty());
        assert_eq!(
            titles(Pane::Variables, Some(1), &plain),
            [["Copy Value"].as_slice()]
        );
        assert_eq!(
            titles(Pane::Variables, Some(1), &full),
            [
                ["Set Value…"].as_slice(),
                &["Copy Value", "Copy as Expression"],
                &["Add to Watch"]
            ]
        );
        let child = titles(Pane::Watch, Some(1), &plain);
        assert_eq!(child[0], ["Add Expression…", "Copy Value", "Copy All"]);
        assert_eq!(child[1], ["Remove All Expressions"]);
        // Without a value there is nothing to copy.
        let root = titles(Pane::Watch, None, &plain);
        assert!(root[0].contains(&"Edit Expression…") && !root[0].contains(&"Copy Value"));
        assert!(root[1].contains(&"Remove Expression"));
    }

    #[test]
    fn watch_has_each_expression_once_and_keeps_a_row_chosen() {
        let mut debug = Debugger::default();
        assert!(debug.watch("a"));
        assert!(debug.watch("b"));
        assert!(debug.watch("c"));
        assert!(!debug.watch("b"));
        let chosen = |debug: &Debugger| debug.watch.list.chosen.clone().map(|t| t.join("/"));
        assert_eq!(chosen(&debug).as_deref(), Some("b"));
        debug.unwatch("b");
        assert_eq!(chosen(&debug).as_deref(), Some("c"));
        debug.unwatch("c");
        assert_eq!(chosen(&debug).as_deref(), Some("a"));
        debug.watches[0].value = "7".into();
        assert_eq!(debug.watched_text(), "a: 7");
        debug.unwatch("a");
        assert_eq!(chosen(&debug), None);
    }
}
