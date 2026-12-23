//! A file that is closed and opened again still knows its undo steps, as long
//! as it is the same on disk.
use super::*;

const SETTING: &str = "files.restoreUndoStack";
/// How much text the closed editors may hold.
const MOST: usize = 20 * 1024 * 1024;

struct Kept {
    path: PathBuf,
    editor: Entity<EditorState>,
    text: SharedString,
    crlf: bool,
    eol_history: document::EolHistory,
}

/// The last one was closed last.
#[derive(Default)]
pub(super) struct Closed {
    files: VecDeque<Kept>,
    /// Open editors that brought undo steps with them.
    reused: std::collections::BTreeSet<u64>,
}

impl Workbench {
    /// Keep the editor of a closed file for later.
    pub(super) fn keep_undo(&mut self, doc: Document, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = doc.path else {
            return;
        };
        let wanted = self.settings.at(Some(&path), SETTING, "") != false;
        let reused = self.kept_undo.reused.remove(&doc.view_id);
        if !wanted || !(reused || doc.edits.changed()) {
            return;
        }
        let text = doc.saved.text.clone();
        if doc.text != text {
            // The changes that were not saved can come back with an undo.
            doc.editor
                .update(cx, |state, cx| state.replace_all(text.clone(), w, cx));
        }
        let closed = &mut self.kept_undo.files;
        closed.retain(|kept| kept.path != path);
        closed.push_back(Kept {
            path,
            editor: doc.editor,
            text,
            crlf: doc.saved.crlf,
            eol_history: doc.eol_history,
        });
        let mut size: usize = closed.iter().map(|kept| kept.text.len()).sum();
        while size > MOST
            && let Some(kept) = closed.pop_front()
        {
            size -= kept.text.len();
        }
    }

    /// The editor that this file had, with its undo steps.
    pub(super) fn take_undo(
        &mut self,
        path: &Path,
        saved: &document::FileContents,
        cx: &gpui::App,
    ) -> Option<(Entity<EditorState>, document::EolHistory)> {
        let closed = &mut self.kept_undo.files;
        let at = closed.iter().position(|kept| kept.path == path)?;
        let kept = closed.remove(at)?;
        let same = kept.crlf == saved.crlf
            && kept.text == saved.text
            && kept.editor.read(cx).value() == saved.text;
        if !same || self.settings.at(Some(path), SETTING, "") == false {
            return None;
        }
        self.kept_undo
            .reused
            .insert(kept.editor.entity_id().as_u64());
        Some((kept.editor, kept.eol_history))
    }
}
