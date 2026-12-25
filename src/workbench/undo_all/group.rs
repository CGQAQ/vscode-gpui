//! An extension can change cells, texts and files with one edit. The host sends
//! one part after the other, and Undo takes back all of them.
use super::*;
use std::collections::BTreeMap;

/// Edits whose parts still arrive. Another extension can edit in between.
#[derive(Default)]
pub(super) struct Wholes {
    /// By the number of the edit, the change that its last texts are in, or 0.
    open: BTreeMap<u64, u64>,
    /// The edit that the next change is a part of, or 0.
    now: u64,
}

impl Wholes {
    /// The change for the texts that arrive now.
    pub fn place(&mut self) -> Option<&mut u64> {
        self.open.get_mut(&self.now)
    }

    /// The texts since the last operation. Later ones are another change.
    fn take(&mut self, group: u64) -> u64 {
        self.open.get_mut(&group).map_or(0, std::mem::take)
    }
}

impl Workbench {
    /// Parts of this edit follow until the end.
    pub(in crate::workbench) fn begin_edits(&mut self, group: u64) {
        self.linked_undo.wholes.open.insert(group, 0);
    }

    /// What comes next is a part of this edit, or of none.
    pub(in crate::workbench) fn go_on_with(&mut self, group: u64) {
        self.linked_undo.wholes.now = group;
    }

    /// Explorer has the operations with whole folders. Undo has to take back
    /// everything in order, so the texts become steps there as well.
    pub(in crate::workbench) fn texts_to_explorer(&mut self, group: u64) {
        if !self.undoes_files() {
            return;
        }
        let id = self.linked_undo.wholes.take(group);
        let mut changes = self.linked_undo.changes.iter_mut();
        if let Some(change) = changes.find(|change| change.id == id) {
            change.operation = true;
            let title = change.title.clone();
            self.explorer.did_texts(title, id, group);
        }
    }

    pub(in crate::workbench) fn end_edits(&mut self, group: u64) {
        if self.explorer.has_steps(group) {
            self.texts_to_explorer(group);
        }
        let id = self.linked_undo.wholes.open.remove(&group);
        let Some(id) = id.filter(|id| *id != 0) else {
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

    /// The host is gone, and nothing follows.
    pub(in crate::workbench) fn end_all_edits(&mut self) {
        self.linked_undo.wholes.now = 0;
        let groups = self.linked_undo.wholes.open.keys().copied();
        for group in groups.collect::<Vec<_>>() {
            self.end_edits(group);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_belong_to_the_edit_that_they_are_a_part_of() {
        let mut wholes = Wholes::default();
        wholes.open.extend([(1, 0), (2, 0)]);
        assert_eq!(wholes.place(), None);
        wholes.now = 1;
        *wholes.place().unwrap() = 7;
        wholes.now = 2;
        assert_eq!(wholes.place(), Some(&mut 0));
        wholes.now = 3;
        assert_eq!(wholes.place(), None);
        // Texts after an operation are a change of their own.
        assert_eq!((wholes.take(1), wholes.take(1)), (7, 0));
        wholes.now = 1;
        assert_eq!(wholes.place(), Some(&mut 0));
    }
}
