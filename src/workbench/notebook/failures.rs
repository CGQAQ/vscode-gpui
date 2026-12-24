//! The place in a cell where its run failed. The host adds it to the problems.
use super::*;
use crate::host::Problem;

pub(super) const ACTIONS: &str = "notebook.cell.openFailureActions";
/// The host's name for these problems.
const OWNER: &str = "workbench.notebook.cellDiagnostics";

fn place(problem: &Problem) -> (Pos, Pos) {
    let at = |line, character| Pos { line, character };
    (
        at(problem.line, problem.character),
        at(problem.end_line, problem.end_character),
    )
}

impl Workbench {
    pub(super) fn failure_of(&self, cell: &Cell) -> Option<&Problem> {
        let path = cell.doc.address.as_deref()?;
        let mut problems = self.problems.iter();
        problems.find(|problem| problem.owner == OWNER && problem.path == path)
    }

    /// Select the place, and show what extensions offer for it.
    pub(super) fn show_failure_actions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let index = book.selection.focus;
        let failure = book.cells.get(index).and_then(|cell| self.failure_of(cell));
        let Some(range) = failure.map(place) else {
            return;
        };
        self.edit_cell_at(index, range, w, cx);
        self.tell_cell();
        self.code_action(code_actions::FIX, &Value::Null, cx);
    }
}
