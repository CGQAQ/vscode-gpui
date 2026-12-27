//! What is true of the notebook in front, for keys and their conditions.
use super::*;
use gpui_kit::component::input::RopeExt;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct State {
    /// Whether the list of cells or the text of one has the keyboard.
    pub list: bool,
    pub text: bool,
    /// Whether the editor is optimized for screen readers.
    pub reader: bool,
    /// Whether the outputs of the cell have it.
    pub in_output: bool,
    /// Whether all outputs of the cell are selected.
    pub all_outputs: bool,
    /// Whether the place is known where the cell failed.
    pub failure: bool,
    /// Whether the find box is open, and whether it has the keyboard.
    pub finding: bool,
    pub in_box: bool,
    pub view_type: String,
    pub language: String,
    pub cell: bool,
    /// Whether several cells are selected.
    pub several: bool,
    pub markup: bool,
    pub editing: bool,
    pub running: bool,
    pub success: Option<bool>,
    pub outputs: bool,
    pub any_outputs: bool,
    pub any_running: bool,
    pub kernel: bool,
    pub interruptible: bool,
    pub variables: bool,
    /// How many kernels fit, how many commands can find another one, and
    /// whether the extension with the kernels isn't installed.
    pub kernels: String,
    pub sources: String,
    pub missing: bool,
    pub input_hidden: bool,
    pub output_hidden: bool,
    pub lines: Option<bool>,
    /// Whether text is selected, or at more than one place.
    pub selection: bool,
    pub cursors: bool,
    /// Whether the last cell that ran has failed.
    pub failed: bool,
    /// Whether the cell has one button for all of its outputs.
    pub one_button: bool,
    /// Where the buttons of a cell are.
    pub tools: &'static str,
    /// Whether the cursor is at the start or the end of its line.
    pub line_start: bool,
    pub line_end: bool,
    /// Whether the cursor is in the first or last row, and at its end.
    pub first_row: bool,
    pub last_row: bool,
    pub at_start: bool,
    pub at_end: bool,
    /// Whether cursors can be in several cells. They are 1 while matches are
    /// selected, and 2 after an edit.
    pub cell_cursors: bool,
    pub cursors_state: u8,
    /// The setting that lets Up and Down leave a cell.
    pub leaves_cell: bool,
    /// Whether an arrow key led to this cell from the text of another one.
    pub walked: bool,
    /// Whether there is a box below the cells, whether that is the last cell
    /// of a REPL, and whether it has the keyboard.
    pub interactive: bool,
    pub repl: bool,
    pub asks: bool,
    /// Whether Shift+Enter runs the box, and Enter starts a new line.
    pub with_shift: bool,
    /// Whether suggestions are on the screen.
    pub suggests: bool,
}

impl State {
    /// The value of a VS Code context key. Nothing means that it is not one
    /// of notebooks.
    pub(in crate::workbench) fn get<'a>(state: Option<&'a Self>, key: &str) -> Option<&'a str> {
        if key == "interactiveInputCursorAtBoundary" {
            return Some(match state.filter(|s| s.asks) {
                Some(s) if s.at_start && s.at_end => "both",
                Some(s) if s.at_start => "top",
                Some(s) if s.at_end => "bottom",
                _ => "none",
            });
        }
        if key == "isCompositeNotebook" {
            let yes = state.is_some_and(|s| s.interactive);
            return Some(if yes { "true" } else { "false" });
        }
        if key == "kernelHasVariableProvider" {
            let yes = state.is_some_and(|s| s.variables);
            return Some(if yes { "true" } else { "false" });
        }
        let cursors = state.map_or(0, |s| s.cursors_state);
        if key == "isNotebookMultiSelect" {
            return Some(if cursors > 0 { "true" } else { "false" });
        }
        if key == "notebookMultiSelectCursorState" {
            return Some(["0", "1", "2"][usize::from(cursors.min(2))]);
        }
        if !key.starts_with("notebook") {
            return None;
        }
        let Some(s) = state else {
            return Some(match key {
                "notebookType" | "notebookCellType" | "notebookCellExecutionState" => "",
                "notebookKernelCount" | "notebookKernelSourceCount" => "0",
                _ => "false",
            });
        };
        let yes = match key {
            "notebookType" => return Some(&s.view_type),
            "notebookKernelCount" => return Some(&s.kernels),
            "notebookKernelSourceCount" => return Some(&s.sources),
            "notebookMissingKernelExtension" => s.missing,
            "notebookCellType" => {
                return Some(match (s.cell, s.markup) {
                    (false, _) => "",
                    (true, true) => "markup",
                    (true, false) => "code",
                });
            }
            "notebookCellExecutionState" => {
                return Some(match (s.running, s.success) {
                    _ if s.markup || !s.cell => "",
                    (true, _) => "executing",
                    (_, Some(true)) => "succeeded",
                    (_, Some(false)) => "failed",
                    (_, None) => "idle",
                });
            }
            "notebookCellLineNumbers" => {
                return Some(match s.lines {
                    Some(true) => "on",
                    Some(false) => "off",
                    None => "inherit",
                });
            }
            "notebookCellToolbarLocation" => return Some(s.tools),
            "notebookEditorCursorAtBoundary" => {
                return Some(edges(s.text, s.first_row, s.last_row, ["top", "bottom"]));
            }
            "notebookEditorCursorAtLineBoundary" => {
                return Some(edges(s.text, s.line_start, s.line_end, ["start", "end"]));
            }
            "notebookLastCellFailed" => s.failed,
            "notebookCursorNavigationMode" => s.walked,
            "notebookUseConsolidatedOutputButton" => s.one_button,
            "notebookEditorFocused" => s.list || s.text || s.in_box || s.in_output,
            "notebookOutputFocused" => s.in_output,
            "notebookFindWidgetFocused" => s.in_box,
            "notebookCellListFocused" | "notebookCellFocused" => s.cell && (s.list || s.text),
            "notebookCellEditorFocused" => s.cell && s.text,
            "notebookEditable" => !s.interactive,
            "notebookCellEditable" => s.cell && !s.interactive,
            "notebookCellMarkdownEditMode" => s.markup && s.editing,
            "notebookCellHasOutputs" => s.outputs,
            "notebookCellHasErrorDiagnostics" => s.failure,
            "notebookHasOutputs" => s.any_outputs,
            "notebookCellExecuting" => s.running,
            "notebookHasRunningCell" | "notebookHasSomethingRunning" => s.any_running,
            "notebookKernelSelected" => s.kernel,
            "notebookInterruptibleKernel" => s.interruptible,
            "notebookCellInputIsCollapsed" => s.input_hidden,
            "notebookCellOutputIsCollapsed" => s.output_hidden,
            _ => return None,
        };
        Some(if yes { "true" } else { "false" })
    }
}

/// The name of the end that a cursor has reached.
fn edges(typing: bool, first: bool, last: bool, names: [&'static str; 2]) -> &'static str {
    match (typing && first, typing && last) {
        (true, true) => "both",
        (true, _) => names[0],
        (_, true) => names[1],
        _ => "none",
    }
}

impl Workbench {
    /// The editor of the selected cell.
    pub(in crate::workbench) fn focused_cell(&self) -> Option<&Entity<EditorState>> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        Some(&book.chosen()?.editor)
    }

    pub(in crate::workbench) fn focused_cell_language(&self) -> Option<&str> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        Some(&book.chosen()?.language)
    }

    pub(in crate::workbench) fn notebook_state(&self, w: &Window, cx: &App) -> Option<State> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        let options = self
            .settings
            .notebook(book.path.as_deref(), &book.view_type);
        let running = book.cells.iter().any(|cell| cell.running);
        let mut state = State {
            list: book.has_list_keys(w),
            in_output: book.in_outputs(w, cx),
            finding: book.finds(),
            in_box: book.in_find_box(w, cx),
            view_type: book.view_type.clone(),
            several: book.selection.indices().len() > 1,
            any_outputs: book.cells.iter().any(Cell::has_output),
            any_running: running || book.kernel.busy,
            kernel: book.kernel.selected,
            interruptible: book.kernel.interruptible,
            variables: book.kernel.variables,
            kernels: book.kernel.kernels.to_string(),
            sources: book.kernel.sources.to_string(),
            missing: book.kernel.missing,
            // Then the arrows stay in the text, so that it can be read.
            leaves_cell: options.leaves_cell && !self.reader_optimized(),
            reader: self.reader_optimized(),
            cell_cursors: self.has_cell_cursors() && !book.is_interactive(),
            cursors_state: book.session.as_deref().map_or(0, cursors::Session::state),
            interactive: book.is_interactive(),
            repl: book.is_repl(),
            with_shift: self.settings.get(interactive::WITH_SHIFT, "") == true,
            failed: (book.last_failed)
                .is_some_and(|failed| book.cells.iter().any(|cell| cell.handle == failed)),
            one_button: options.output_button,
            tools: match options.cell_tools {
                options::Side::Left => "left",
                options::Side::Right => "right",
                options::Side::Hidden => "hidden",
            },
            suggests: self.completion.menu().is_some(),
            ..Default::default()
        };
        let Some(cell) = book.chosen() else {
            return Some(state);
        };
        state.language = cell.language.clone();
        if book.asks() {
            state.asks = cell.editor.focus_handle(cx).is_focused(w);
            state.look_at(cell.editor.read(cx));
            return Some(state);
        }
        state.cell = true;
        state.walked = book.selection.walked;
        state.markup = cell.markup;
        state.editing = cell.look.editing;
        state.running = cell.running;
        state.success = cell.success;
        state.outputs = cell.has_output();
        state.all_outputs = book.all_outputs == Some(cell.handle);
        state.failure = self.failure_of(cell).is_some();
        state.input_hidden = cell.look.input;
        state.output_hidden = cell.look.output;
        state.lines = cell.look.lines;
        if cell.editor.focus_handle(cx).is_focused(w) {
            state.text = true;
            state.look_at(cell.editor.read(cx));
        }
        Some(state)
    }
}

impl State {
    /// Where the cursor is in the text that has the keyboard.
    fn look_at(&mut self, editor: &EditorState) {
        self.selection = !editor.selected_range().is_empty();
        self.cursors = editor.selections().len() > 1;
        let (at, len) = (editor.cursor(), editor.text().len());
        self.at_start = at == 0;
        self.at_end = at == len;
        let line = editor.text().offset_to_point(at).row;
        self.line_start = at == editor.text().line_start_offset(line);
        self.line_end = at == editor.text().line_end_offset(line);
        // Long lines of Markdown take several rows.
        let row = |at: usize| Some(editor.range_to_bounds(&(at..at))?.origin.y);
        let same = |other: usize| match (row(at), row(other)) {
            (Some(row), Some(other)) => Some(row == other),
            _ => None,
        };
        let line = editor.cursor_position().line as usize;
        let last = editor.text().lines_len().saturating_sub(1);
        self.first_row = line == 0 && same(0).unwrap_or(true);
        self.last_row = line == last && same(len).unwrap_or(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_have_the_values_of_vs_code() {
        let state = State {
            text: true,
            cell: true,
            markup: true,
            editing: true,
            view_type: "jupyter-notebook".into(),
            ..Default::default()
        };
        let get = |key| State::get(Some(&state), key);
        assert_eq!(get("notebookCellType"), Some("markup"));
        assert_eq!(get("notebookType"), Some("jupyter-notebook"));
        for key in [
            "notebookEditorFocused",
            "notebookCellListFocused",
            "notebookCellEditorFocused",
            "notebookCellEditable",
            "notebookCellMarkdownEditMode",
        ] {
            assert_eq!(get(key), Some("true"), "{key}");
        }
        assert_eq!(get("notebookCellHasOutputs"), Some("false"));
        assert_eq!(get("notebookOutputFocused"), Some("false"));
        assert_eq!(get("notebookCellLineNumbers"), Some("inherit"));
        assert_eq!(get("notebookCellExecutionState"), Some(""));
        // Unknown keys must not make a condition true by a negation.
        assert_eq!(get("notebookInlineChatFocused"), None);
        assert_eq!(get("editorFocus"), None);
        let list = State {
            list: true,
            cell: true,
            success: Some(false),
            ..Default::default()
        };
        let get = |key| State::get(Some(&list), key);
        assert_eq!(get("notebookCellEditorFocused"), Some("false"));
        assert_eq!(get("notebookCellExecutionState"), Some("failed"));
        assert_eq!(State::get(None, "notebookEditorFocused"), Some("false"));
        assert_eq!(State::get(None, "notebookCellType"), Some(""));
        // Cursors in several cells count from 0, as in VS Code.
        assert_eq!(
            State::get(None, "notebookMultiSelectCursorState"),
            Some("0")
        );
        assert_eq!(State::get(None, "isNotebookMultiSelect"), Some("false"));
        let typing = State {
            cursors_state: 2,
            ..list.clone()
        };
        let get = |key| State::get(Some(&typing), key);
        assert_eq!(get("notebookMultiSelectCursorState"), Some("2"));
        assert_eq!(get("isNotebookMultiSelect"), Some("true"));
    }
}
