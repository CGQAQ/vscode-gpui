//! What can be done with a value in Variables and Watch.
use super::*;
use gpui::OperatingSystem;
use host::debug::AccessType;
use menus::{
    items::{Fact, flag},
    rows::RowMenu,
};
use values::{Pane, ValueRow};

/// The menus of both lists.
pub(in crate::workbench) const VARIABLES: &str = "DebugVariablesContext";
pub(in crate::workbench) const WATCH: &str = "DebugWatchContext";
pub(in crate::workbench) const HOVER: &str = "DebugHoverContext";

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

impl Debugger {
    /// What the conditions of menus and buttons ask about a value.
    pub(in crate::workbench) fn value_facts(&self, row: &ValueRow) -> [Fact; 7] {
        let item = row.item;
        // The extension of a changed look says itself whether it can change.
        let sets = match item.visualization {
            Some(_) => [item.editable; 2],
            None => self.supports_setting,
        };
        [
            (
                "watchItemType",
                match row.parent {
                    Some(_) => "variable".into(),
                    None => "expression".into(),
                },
            ),
            (
                "variableEvaluateNamePresent",
                flag(item.evaluate_name.is_some()),
            ),
            ("variableIsReadonly", flag(!item.editable)),
            ("debugSetVariableSupported", flag(sets[0])),
            ("debugSetExpressionSupported", flag(sets[1])),
            ("canViewMemory", flag(self.memory_of(item).is_some())),
            ("inDebugMode", flag(self.status != Status::Idle)),
        ]
    }

    /// The menu of a value. A part of the program has none, and in Variables
    /// neither has a name without a value.
    pub(in crate::workbench) fn value_menu(&self, pane: Pane, row: &ValueRow) -> Option<RowMenu> {
        let name = match pane {
            Pane::Variables if row.is_scope() => return None,
            Pane::Variables | Pane::Hover if row.item.value.is_empty() => return None,
            Pane::Variables => VARIABLES,
            Pane::Watch => WATCH,
            Pane::Hover => HOVER,
        };
        Some(RowMenu::new(name).with(self.value_facts(row)))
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

    /// Put an expression before or after another one, or at the end.
    pub(in crate::workbench) fn move_watch(&mut self, name: &str, place: Option<(&str, bool)>) {
        let at = |name: &str| self.watches.iter().position(|row| row.name == name);
        let Some(from) = at(name) else { return };
        let to = place.and_then(|(name, after)| Some(at(name)? + usize::from(after)));
        let to = to.unwrap_or(self.watches.len());
        let row = self.watches.remove(from);
        let to = if from < to { to - 1 } else { to };
        self.watches.insert(to, row);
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
            _ => {
                let mut panes = Pane::ALL.into_iter();
                let focused = panes.find(|pane| self.values_focused(*pane, window));
                focused.unwrap_or(self.debug.last_pane)
            }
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
                    Pane::Variables | Pane::Hover => "variables",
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
    use menus::items::{Facts, TABLE};

    /// The titles of the entries that show. One that can't run ends in "-".
    fn titles(debug: &Debugger, pane: Pane, parent: Option<i64>, item: &Variable) -> String {
        let row = ValueRow {
            trail: vec![],
            parent,
            index: 0,
            item,
            is_open: false,
        };
        let name = match pane {
            Pane::Variables => VARIABLES,
            Pane::Watch => WATCH,
            Pane::Hover => HOVER,
        };
        let facts = Facts::default().with(debug.value_facts(&row));
        let facts = facts.with([("watchExpressionsExist", flag(true))]);
        let entries = TABLE[name].iter().filter(|entry| entry.is_shown(&facts));
        let titles = entries.map(|entry| match entry.is_enabled(&facts) {
            true => entry.title.to_owned(),
            false => format!("{}-", entry.title),
        });
        titles.collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn a_menu_has_only_what_the_value_allows() {
        let mut debug = Debugger {
            status: Status::Paused,
            ..Default::default()
        };
        let plain = Variable {
            value: "1".into(),
            ..Default::default()
        };
        let full = Variable {
            editable: true,
            evaluated: true,
            evaluate_name: Some("box.width".into()),
            ..Default::default()
        };
        let row = ValueRow {
            trail: vec![],
            parent: Some(0),
            index: 0,
            item: &full,
            is_open: false,
        };
        assert!(debug.value_menu(Pane::Variables, &row).is_none());
        assert_eq!(
            titles(&debug, Pane::Variables, Some(1), &plain),
            "Copy Value"
        );
        debug.supports_setting = [false, true];
        assert_eq!(
            titles(&debug, Pane::Variables, Some(1), &full),
            "Set Value, Copy Value, Copy as Expression, Add to Watch"
        );
        debug.supports_setting = [true, false];
        assert_eq!(
            titles(&debug, Pane::Variables, Some(1), &plain),
            "Set Value-, Copy Value"
        );
        assert_eq!(
            titles(&debug, Pane::Watch, Some(1), &plain),
            "Copy All, Add Expression, Set Value-, Copy Value, Remove All Expressions"
        );
        let hover = titles(&debug, Pane::Hover, Some(1), &full);
        assert!(hover.contains("Copy as Expression, Add to Watch"));
        assert!(!hover.contains("Set Value"));
        let root = titles(&debug, Pane::Watch, None, &full);
        assert!(root.contains("Edit Expression") && root.contains("Remove Expression"));
        // An expression changes in another way than a variable.
        assert!(!root.contains("Set Value"));
        debug.supports_setting = [true, true];
        assert!(titles(&debug, Pane::Watch, None, &full).contains("Set Value,"));
    }

    #[test]
    fn a_dragged_expression_goes_above_or_below_another_one() {
        let moved = |name, place| {
            let mut debug = Debugger::default();
            for name in ["a", "b", "c"] {
                debug.watch(name);
            }
            debug.move_watch(name, place);
            let names = debug.watches.iter().map(|row| &*row.name);
            names.collect::<String>()
        };
        assert_eq!(moved("a", Some(("c", false))), "bac");
        assert_eq!(moved("a", Some(("c", true))), "bca");
        assert_eq!(moved("c", Some(("a", false))), "cab");
        assert_eq!(moved("c", Some(("a", true))), "acb");
        assert_eq!(moved("b", Some(("b", true))), "abc");
        assert_eq!(moved("a", None), "bca");
        assert_eq!(moved("gone", None), "abc");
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
