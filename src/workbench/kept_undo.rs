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

impl Workbench {
    /// Keep the editor of a closed file for later.
    pub(super) fn keep_undo(&mut self, mut doc: Document, w: &mut Window, cx: &mut Context<Self>) {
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
            let turned = doc.crlf != doc.saved.crlf;
            (doc.eol_history).text_changed(&doc.text, &text, turned);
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

    /// Closed files with a step of a change in several files.
    pub(super) fn kept_links(
        &self,
        id: u64,
    ) -> impl Iterator<Item = (&Path, &document::EolHistory)> {
        let files = self.kept_undo.files.iter();
        let files = files.filter(move |kept| kept.eol_history.has_link(id));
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
    ) -> Option<(Entity<EditorState>, document::EolHistory)> {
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
