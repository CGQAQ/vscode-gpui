//! What of a notebook is in its file. Once undo has brought all of that back,
//! nothing is left to save.
use super::*;

/// The cells of the file. Undo gives a deleted cell its old handle again.
#[derive(Debug, PartialEq)]
pub(super) struct Kept(Vec<(u64, bool, String, SharedString)>);

impl Notebook {
    fn cells_now(&self) -> Kept {
        let cells = self.cells.iter();
        let cells = cells.map(|cell| {
            let (language, text) = (cell.language.clone(), cell.sent.clone());
            (cell.handle, cell.markup, language, text)
        });
        Kept(cells.collect())
    }

    /// The file has what the cells show.
    pub(super) fn keep(&mut self) {
        self.dirty = false;
        self.kept = Some(self.cells_now());
    }

    /// Something changed that undo does not bring back, such as an output.
    pub(super) fn changed_for_good(&mut self) {
        self.soil(true);
        self.kept = None;
    }

    fn is_back(&self) -> bool {
        let kept = self.kept.as_ref().filter(|_| self.dirty && !self.saving());
        kept.is_some_and(|kept| kept.0.len() == self.cells.len() && *kept == self.cells_now())
    }
}

impl Workbench {
    /// After a change of the user that can be one of undo.
    pub(in crate::workbench) fn settle_notebook(&mut self, ix: usize) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        if book.is_back() {
            book.dirty = false;
            let event = json!({"type":"notebook", "op":"clean", "id":book.id,
                "revision":book.revision});
            self.send(event);
        }
    }
}
