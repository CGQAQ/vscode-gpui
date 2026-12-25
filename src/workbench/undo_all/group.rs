//! An extension can change cells, texts and files with one edit. The host sends
//! one part after the other, and Undo takes back all of them.
use super::*;

impl Workbench {
    /// Parts of one edit follow until the end.
    pub(in crate::workbench) fn begin_edits(&mut self) {
        let linked = &mut self.linked_undo;
        // A replacement in many files has its own steps.
        if linked.joined.is_none() {
            linked.joined = Some(0);
            linked.grouped = true;
        }
    }

    pub(in crate::workbench) fn end_edits(&mut self) {
        if !std::mem::take(&mut self.linked_undo.grouped) {
            return;
        }
        let Some(id) = self.linked_undo.joined.take() else {
            return;
        };
        self.linked_undo.current = 0;
        let places = self.tabs.iter().filter(|tab| match tab {
            Tab::Notebook(book) => book.has_link(id),
            Tab::Linked(_) | Tab::Twin(_) => false,
            tab => tab.text().is_some_and(|doc| doc.eol_history.has_link(id)),
        });
        let places = places.count();
        let changes = &mut self.linked_undo.changes;
        // Undo in one place needs nothing else than the steps there. Without
        // any place there is nowhere to undo it.
        changes.retain(|change| {
            change.id != id || places > 1 || places == 1 && change.files.is_some()
        });
    }

    /// The last steps of these notebooks belong together.
    pub(in crate::workbench) fn link_books(&mut self, books: &[usize]) {
        let link = self.link(vec![], books.len());
        for &ix in books.iter().filter(|_| link != 0) {
            if let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) {
                book.link_step(link);
            }
        }
    }
}
