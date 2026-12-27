//! The list of all breakpoints in Run and Debug: the chosen row, its keys and
//! its commands.
use super::*;
use gpui::{Bounds, FocusHandle, KeyDownEvent, OperatingSystem, Pixels};
use std::cell::Cell;

const SWITCH: &str = "debug.toggleBreakpoint";
pub(in crate::workbench) const REMOVE: &str = "debug.removeBreakpoint";
const SIDE: &str = "debug.openBreakpointToSide";
pub(in crate::workbench) const EDIT: &str = "debug.editBreakpoint";
const FUNCTION: &str = "debug.editFunctionBreakpoint";
const FUNCTION_HITS: &str = "debug.editFunctionBreakpointHitCount";
pub(in crate::workbench) const MODE: &str = "debug.editBreakpointMode";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        SWITCH | REMOVE | SIDE | EDIT | FUNCTION | FUNCTION_HITS | MODE | memory_range::EDIT
    )
}

/// The keys of the list, with Ctrl as `cmd-` like in the other tables.
pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let remove = if os == OperatingSystem::Mac {
        "cmd-backspace"
    } else {
        "delete"
    };
    [
        (SWITCH, "space"),
        (REMOVE, remove),
        (SIDE, "cmd-enter"),
        (SIDE, "alt-enter"),
    ]
    .into_iter()
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Row {
    Exception(String),
    Function(String),
    Data(String),
    Instruction(String),
    /// In a source that a program made.
    Generated(String),
    /// All breakpoints of a file.
    File(PathBuf),
    Source(String),
}

impl Row {
    /// The name that conditions have for it.
    pub(in crate::workbench) fn kind(&self) -> &'static str {
        match self {
            Self::Source(_) | Self::Generated(_) => "breakpoint",
            Self::Function(_) => "functionBreakpoint",
            Self::Data(_) => "dataBreakpoint",
            Self::Instruction(_) => "instructionBreakpoint",
            Self::Exception(_) => "exceptionBreakpoint",
            Self::File(_) => "breakpointFolder",
        }
    }
}

/// A list in Run and Debug that works with the keyboard.
pub(in crate::workbench) struct List<T> {
    pub focus: Option<FocusHandle>,
    pub chosen: Option<T>,
    /// Bring the chosen row into view when it is drawn next.
    pub reveal: Rc<Cell<bool>>,
    /// Where the chosen row was drawn.
    pub place: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// What rows need to have, while a search hides the others.
    pub wanted: Option<tree_find::Query>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self {
            focus: None,
            chosen: None,
            reveal: Rc::default(),
            place: Rc::default(),
            wanted: None,
        }
    }
}

impl<T> List<T> {
    pub(in crate::workbench) fn new(cx: &mut App) -> Self {
        Self {
            focus: Some(cx.focus_handle().tab_stop(true)),
            ..Self::default()
        }
    }

    pub(in crate::workbench) fn is_focused(&self, window: &Window) -> bool {
        let focus = self.focus.as_ref();
        focus.is_some_and(|focus| focus.is_focused(window))
    }
}

/// Where a key leads from a row.
pub(in crate::workbench) fn step(count: usize, at: Option<usize>, key: &str) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (key, at) {
        ("home", _) | ("down", None) => 0,
        ("end", _) | ("up", None) => last,
        ("down", Some(at)) => (at + 1).min(last),
        ("up", Some(at)) => at.saturating_sub(1),
        _ => return None,
    })
}

impl Debugger {
    /// What Code - OSS calls the kind of the chosen row.
    pub(in crate::workbench) fn chosen_type(&self) -> &'static str {
        self.list.chosen.as_ref().map_or("", Row::kind)
    }

    /// Whether a breakpoint can have a condition.
    pub(in crate::workbench) fn takes_condition(&self, row: &Row) -> bool {
        match row {
            Row::Exception(filter) => (self.exceptions.iter())
                .any(|point| point.filter == *filter && point.supports_condition),
            Row::File(_) => false,
            _ => self
                .active_session()
                .is_none_or(|session| session.conditions),
        }
    }

    pub(in crate::workbench) fn rows(&self) -> Vec<Row> {
        self.rows_with(self.file_rows())
    }

    /// The same with the breakpoints of closed files.
    pub(super) fn all_rows(&self) -> Vec<Row> {
        self.rows_with(self.all_file_rows())
    }

    fn rows_with(&self, files: Vec<Row>) -> Vec<Row> {
        let exceptions = self.exceptions.iter();
        let functions = self.functions.iter();
        let data = self.data.iter();
        let instructions = self.instructions.iter();
        let generated = self.generated.iter();
        exceptions
            .map(|point| Row::Exception(point.filter.clone()))
            .chain(functions.map(|point| Row::Function(point.id.clone())))
            .chain(data.map(|point| Row::Data(point.id.clone())))
            .chain(generated.map(|point| Row::Generated(point.id.clone())))
            .chain(files)
            .chain(instructions.map(|point| Row::Instruction(point.id.clone())))
            .collect()
    }
}

impl Workbench {
    pub(in crate::workbench) fn choose_point(
        &mut self,
        row: Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.debug.list.chosen = Some(row);
        if let Some(focus) = &self.debug.list.focus {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    /// The names that a shortcut can ask for.
    pub(in crate::workbench) fn point_context(&self, window: &Window) -> [(&'static str, bool); 3] {
        [
            ("breakpointsFocused", self.points_focused(window)),
            ("breakpointsExist", self.debug.has_points()),
            ("watchExpressionsExist", !self.debug.watches.is_empty()),
        ]
    }

    pub(in crate::workbench) fn points_focused(&self, window: &Window) -> bool {
        self.debug.list.is_focused(window)
    }

    pub(in crate::workbench) fn point_list_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.points_focused(window) {
            return;
        }
        let list = list_commands::List::Points;
        if event.keystroke.modifiers != Default::default() {
            if self.type_to(list, event, cx) {
                cx.stop_propagation();
            }
            return;
        }
        let rows = self.debug.shown_points();
        let chosen = self.debug.list.chosen.as_ref();
        let at = rows.iter().position(|row| Some(row) == chosen);
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            if let Some(at) = at {
                self.open_point_row(&rows[at], true, window, cx);
            }
        } else if let ("left" | "right", Some(Row::File(path))) = (key, at.map(|at| &rows[at])) {
            self.debug.fold_file(path, Some(key == "right"));
            cx.notify();
        } else if let ("left", Some(Row::Source(id)), true) =
            (key, at.map(|at| &rows[at]), self.debug.is_tree)
        {
            let path = self.debug.point(id).map(|point| point.path.clone());
            self.debug.list.chosen = path.map(Row::File);
            self.debug.list.reveal.set(true);
            cx.notify();
        } else if tree_find::moves(key) {
            if let Some(next) = tree_find::step(self.stops(list), rows.len(), at, key) {
                self.debug.go_in(list, next);
                cx.notify();
            }
        } else if !self.type_to(list, event, cx) {
            return;
        }
        cx.stop_propagation();
    }

    /// Show what a row stands for. The first click keeps the focus in the list.
    pub(in crate::workbench) fn open_point_row(
        &mut self,
        row: &Row,
        leave: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match row {
            Row::Source(id) => {
                let placement = host::Placement {
                    preserve_focus: !leave,
                    preview: Some(!leave),
                    ..Default::default()
                };
                self.open_point(id, placement, window, cx);
            }
            Row::File(path) => {
                self.debug.fold_file(path, None);
                cx.notify();
            }
            Row::Instruction(id) => self.open_instruction_point(id, window, cx),
            Row::Generated(id) if self.require_trust_in_folder(cx) => {
                self.send(json!({"type":"debug","action":"revealGenerated","id":id,
                    "sessionId":self.debug.session_id}));
            }
            _ => {}
        }
    }

    pub(super) fn point_list_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self.debug.list.chosen.clone() {
            self.row_command(id, &row, window, cx);
        }
    }

    pub(in crate::workbench) fn row_command(
        &mut self,
        id: &str,
        row: &Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (id, row) {
            (SWITCH, Row::Exception(filter)) => {
                let mut filters = self.debug.exceptions.iter();
                if let Some(index) = filters.position(|point| &point.filter == filter) {
                    self.edit_exception(index, false, window, cx);
                }
            }
            (
                SWITCH,
                Row::Function(id)
                | Row::Data(id)
                | Row::Instruction(id)
                | Row::Generated(id)
                | Row::Source(id),
            ) => {
                let on = self.debug.is_on(id);
                if let Some(on) = on {
                    let change = self.debug.switch(std::slice::from_ref(id), !on);
                    self.change_points(&change, cx);
                }
            }
            (SWITCH, Row::File(path)) => {
                let points = self.debug.points_in(path);
                let enable = tree::state(&points) != Some(true);
                let ids: Vec<_> = points.iter().map(|point| point.id.clone()).collect();
                let change = self.debug.switch(&ids, enable);
                self.change_points(&change, cx);
            }
            (REMOVE, Row::File(path)) => {
                let points = self.debug.points_in(path).into_iter();
                let ids = points.map(|point| point.id.clone()).collect();
                self.change_points(&Change::remove(ids), cx);
            }
            (MODE, row) => self.edit_mode(row, cx),
            (memory_range::EDIT, row @ Row::Data(_)) => self.ask_memory(Some(row), window, cx),
            (
                REMOVE,
                Row::Function(id)
                | Row::Data(id)
                | Row::Instruction(id)
                | Row::Generated(id)
                | Row::Source(id),
            ) => {
                let is_chosen = self.debug.list.chosen.as_ref() == Some(row);
                let at = self.debug.rows().iter().position(|other| other == row);
                self.change_points(&Change::remove(vec![id.clone()]), cx);
                // The next row takes the place of the removed one.
                if is_chosen {
                    let rows = self.debug.rows();
                    self.debug.list.chosen =
                        at.and_then(|at| rows.get(at).or(rows.last())).cloned();
                }
            }
            (SIDE, Row::Source(id)) => {
                let placement = host::Placement {
                    column: Some(-2),
                    ..Default::default()
                };
                self.open_point(id, placement, window, cx);
            }
            (EDIT, Row::Source(id)) => {
                if let Some(edit) = self.debug.point(id).map(BreakpointEdit::of) {
                    self.edit_point(&edit, window, cx);
                }
            }
            // As in VS Code, this entry asks for the name.
            (FUNCTION, Row::Function(id)) => {
                let edit = FunctionEdit::at(id, FunctionField::FunctionName);
                self.edit_function(&edit, window, cx);
            }
            (EDIT, Row::Function(id)) => {
                let edit = FunctionEdit::at(id, FunctionField::Condition);
                self.edit_function(&edit, window, cx);
            }
            (FUNCTION_HITS, Row::Function(id)) => {
                let edit = FunctionEdit::at(id, FunctionField::HitCondition);
                self.edit_function(&edit, window, cx);
            }
            (EDIT, Row::Data(id)) => {
                self.edit_data(&DataEdit::at(id, DataField::Condition), window, cx);
            }
            (FUNCTION_HITS, Row::Data(id)) => {
                self.edit_data(&DataEdit::at(id, DataField::HitCondition), window, cx);
            }
            (EDIT, Row::Exception(filter)) => {
                let mut filters = self.debug.exceptions.iter();
                if let Some(index) = filters.position(|point| &point.filter == filter) {
                    self.edit_exception(index, true, window, cx);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_walk_through_the_rows_and_stop_at_the_ends() {
        assert_eq!(step(0, None, "down"), None);
        assert_eq!(step(3, None, "down"), Some(0));
        assert_eq!(step(3, None, "up"), Some(2));
        assert_eq!(step(3, Some(1), "down"), Some(2));
        assert_eq!(step(3, Some(2), "down"), Some(2));
        assert_eq!(step(3, Some(0), "up"), Some(0));
        assert_eq!(step(3, Some(0), "end"), Some(2));
        assert_eq!(step(3, Some(2), "home"), Some(0));
        assert_eq!(step(3, Some(2), "x"), None);
    }

    #[test]
    fn functions_and_data_come_before_the_files() {
        let debug = Debugger {
            points: vec![Breakpoint::new("a.js".into(), 1)],
            data: vec![DataBreakpoint {
                id: "d".into(),
                ..Default::default()
            }],
            functions: vec![FunctionBreakpoint {
                id: "f".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let source = Row::Source(debug.points[0].id.clone());
        let wanted = [Row::Function("f".into()), Row::Data("d".into()), source];
        assert_eq!(debug.rows(), wanted);
    }
}
