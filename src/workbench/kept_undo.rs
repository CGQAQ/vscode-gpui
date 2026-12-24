//! A file that is closed and opened again still knows its undo steps, as long
//! as it is the same on disk.
use super::*;

const SETTING: &str = "files.restoreUndoStack";
/// How much text the closed editors may hold.
const MOST: usize = 20 * 1024 * 1024;

/// An editor with its undo steps.
pub(super) type Reused = (Entity<EditorState>, document::EolHistory);

struct Kept {
    path: PathBuf,
    editor: Entity<EditorState>,
    text: SharedString,
    crlf: bool,
    eol_history: document::EolHistory,
    /// It is a cell, and the path is only a name for it.
    cell: bool,
}

impl Kept {
    fn has_text(&self, text: &str, cx: &gpui::App) -> bool {
        self.text == text && self.editor.read(cx).value() == text
    }
}

/// The last one was closed last.
#[derive(Default)]
pub(super) struct Closed {
    files: VecDeque<Kept>,
    /// Open editors that brought undo steps with them.
    reused: std::collections::BTreeSet<u64>,
}

/// How many files that were closed long ago make room for another one. A file
/// that never fits is not kept.
fn crowded(sizes: &[usize], new: usize) -> Option<usize> {
    let room = MOST.checked_sub(new)?;
    let mut size: usize = sizes.iter().sum();
    let mut old = 0;
    while size > room {
        size -= sizes[old];
        old += 1;
    }
    Some(old)
}

impl Workbench {
    /// Keep the editor of a closed file for later.
    pub(super) fn keep_undo(&mut self, doc: Document, w: &mut Window, cx: &mut Context<Self>) {
        self.keep_steps(doc, false, w, cx);
    }

    fn keep_steps(
        &mut self,
        mut doc: Document,
        cell: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = doc.path else {
            return;
        };
        let wanted = self.settings.at(Some(&path), SETTING, "") != false;
        let reused = self.kept_undo.reused.remove(&doc.view_id);
        if !wanted || !(reused || doc.edits.changed()) {
            return;
        }
        let text = doc.saved.text.clone();
        let closed = &mut self.kept_undo.files;
        closed.retain(|kept| kept.path != path);
        let sizes: Vec<_> = closed.iter().map(|kept| kept.text.len()).collect();
        let Some(old) = crowded(&sizes, text.len()) else {
            return;
        };
        closed.drain(..old);
        if doc.text != text {
            // The changes that were not saved can come back with an undo.
            let turned = doc.crlf != doc.saved.crlf;
            (doc.eol_history).text_changed(&doc.text, &text, turned);
            doc.editor
                .update(cx, |state, cx| state.replace_all(text.clone(), w, cx));
        }
        self.kept_undo.files.push_back(Kept {
            path,
            editor: doc.editor,
            text,
            crlf: doc.saved.crlf,
            eol_history: doc.eol_history,
            cell,
        });
    }

    /// Keep the texts of the cells in a closed notebook, as they are in its
    /// file.
    pub(super) fn keep_cell_steps(
        &mut self,
        path: &Path,
        cells: Vec<(PathBuf, Document, SharedString)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget_cell_steps(path);
        for (key, mut doc, text) in cells {
            doc.path = Some(key);
            doc.saved.text = text;
            doc.saved.crlf = doc.crlf;
            self.keep_steps(doc, true, w, cx);
        }
    }

    /// The editors of cells that are the same in the file as before.
    pub(super) fn take_cell_steps(
        &mut self,
        path: &Path,
        cells: impl Iterator<Item = (u64, PathBuf, String)>,
        cx: &gpui::App,
    ) -> std::collections::HashMap<u64, Reused> {
        let mut found = std::collections::HashMap::new();
        for (handle, key, text) in cells {
            let files = &mut self.kept_undo.files;
            let same = |kept: &Kept| kept.path == key && kept.has_text(&text, cx);
            if let Some(kept) = files.iter().position(same).and_then(|at| files.remove(at)) {
                let id = kept.editor.entity_id().as_u64();
                self.kept_undo.reused.insert(id);
                found.insert(handle, (kept.editor, kept.eol_history));
            }
        }
        self.forget_cell_steps(path);
        found
    }

    fn forget_cell_steps(&mut self, path: &Path) {
        let is_cell = |kept: &Kept| kept.cell && kept.path.starts_with(path);
        self.kept_undo.files.retain(|kept| !is_cell(kept));
    }

    /// Closed files with a step of a change in several files.
    pub(super) fn kept_links(
        &self,
        id: u64,
    ) -> impl Iterator<Item = (&Path, &document::EolHistory)> {
        let files = self.kept_undo.files.iter();
        let files = files.filter(move |kept| !kept.cell && kept.eol_history.has_link(id));
        files.map(|kept| (&*kept.path, &kept.eol_history))
    }

    /// The steps of closed files go along when these are renamed.
    pub(super) fn move_kept_undo(&mut self, old: &Path, new: &Path) {
        let files = &mut self.kept_undo.files;
        files.retain(|kept| !kept.path.starts_with(new) || kept.path.starts_with(old));
        for kept in files.iter_mut() {
            if let Ok(rest) = kept.path.strip_prefix(old) {
                // Joining an empty path would add a separator.
                kept.path = match rest.as_os_str().is_empty() {
                    true => new.to_owned(),
                    false => new.join(rest),
                };
            }
        }
    }

    /// Whether a closed file that is opened now gets its undo steps back.
    pub(super) fn keeps_undo_of(
        &self,
        path: &Path,
        saved: &document::FileContents,
        cx: &gpui::App,
    ) -> bool {
        let kept = self.kept_undo.files.iter().find(|kept| kept.path == path);
        // A text of one line opens with the line ending of the settings.
        let crlf = match saved.text.contains('\n') {
            true => saved.crlf,
            false => (self.settings).default_crlf(Some(path), document::language(path)),
        };
        kept.is_some_and(|kept| kept.crlf == crlf && kept.has_text(&saved.text, cx))
            && self.settings.at(Some(path), SETTING, "") != false
    }

    /// The editor that this file had, with its undo steps.
    pub(super) fn take_undo(
        &mut self,
        path: &Path,
        saved: &document::FileContents,
        cx: &gpui::App,
    ) -> Option<Reused> {
        let same = self.keeps_undo_of(path, saved, cx);
        let closed = &mut self.kept_undo.files;
        let at = closed.iter().position(|kept| kept.path == path)?;
        let kept = closed.remove(at)?;
        if !same {
            return None;
        }
        self.kept_undo
            .reused
            .insert(kept.editor.entity_id().as_u64());
        Some((kept.editor, kept.eol_history))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_were_closed_first_make_room() {
        let part = MOST / 4;
        assert_eq!(crowded(&[], MOST), Some(0));
        assert_eq!(crowded(&[part, part, part], part), Some(0));
        assert_eq!(crowded(&[part, part, part], part + 1), Some(1));
        assert_eq!(crowded(&[1, part * 3, part], part), Some(2));
        assert_eq!(crowded(&[part, 0], MOST), Some(1));
        // The others stay if this one would not fit alone.
        assert_eq!(crowded(&[part], MOST + 1), None);
    }
}
