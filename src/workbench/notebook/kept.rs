//! What of a notebook is in its file. Once undo has brought all of that back,
//! nothing is left to save.
use super::*;

/// The cells of the file, and the changes of its metadata. Undo gives a
/// deleted cell its old handle again.
#[derive(Debug, PartialEq)]
pub(super) struct Kept(Vec<(u64, bool, String, SharedString)>, Vec<usize>);

impl Notebook {
    fn cells_now(&self) -> Kept {
        let cells = self.cells.iter();
        let cells = cells.map(|cell| {
            let (language, text) = (cell.language.clone(), cell.sent.clone());
            (cell.handle, cell.markup, language, text)
        });
        Kept(cells.collect(), self.history.metadata.clone())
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

/// A name for the undo steps of a cell in a closed notebook. Nothing on disk
/// is below a file.
pub(super) fn place(book: &Path, number: usize, markup: bool, language: &str) -> PathBuf {
    book.join(format!("{number} {markup} {language}"))
}

impl Workbench {
    /// Undo in a cell still works when the notebook opens again.
    pub(in crate::workbench) fn keep_notebook(
        &mut self,
        mut book: Notebook,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = book.path.clone().filter(|_| !book.is_interactive()) else {
            return;
        };
        let saved = match book.kept.take() {
            Some(saved) => saved,
            None if book.dirty => return,
            None => book.cells_now(),
        };
        let mut open: BTreeMap<_, _> = (book.cells.into_iter())
            .map(|cell| (cell.handle, cell))
            .collect();
        let cells = saved.0.into_iter().enumerate();
        let cells = cells.filter_map(|(number, (handle, markup, language, text))| {
            let cell = open.remove(&handle)?;
            let same = cell.markup == markup && cell.language == language;
            same.then(|| (place(&path, number, markup, &language), cell.doc, text))
        });
        self.keep_cell_steps(&path, cells.collect(), w, cx);
    }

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
