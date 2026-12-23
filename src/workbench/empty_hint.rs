//! What an empty new document says about its language.
use super::*;
use gpui::App;
use std::collections::HashSet;

pub(super) const KEY: &str = "workbench.editor.empty.hint";
pub(super) const HIDE: &str = "editor.action.hideEmptyEditorHint";
pub(super) const KEYS: [(&str, &str); 1] = [(HIDE, "escape")];

/// Documents whose hint is closed.
#[derive(Default)]
pub(super) struct Store(HashSet<u64>);

impl Workbench {
    fn empty_doc(&self, editor: &Entity<EditorState>, cx: &App) -> Option<&Document> {
        if self.settings.get(KEY, "") == "hidden" {
            return None;
        }
        let index = self
            .tabs
            .iter()
            .position(|tab| tab.editor() == Some(editor));
        let index = self.model_index(index?)?;
        let doc = self.tabs[index].doc()?;
        let is_new = doc.path.is_none() && doc.language() == "plaintext";
        let state = editor.read(cx);
        (is_new
            && doc.readonly.is_none()
            && state.is_editable()
            && state.text().len() == 0
            && !state.is_composing()
            && !self.empty_hint.0.contains(&doc.view_id))
        .then_some(doc)
    }

    /// Whether an editor shows the hint.
    pub(super) fn has_empty_hint(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        self.empty_doc(editor, cx).is_some()
    }

    /// Close the hint of this document only.
    pub(super) fn close_empty_hint(&mut self, cx: &mut Context<Self>) {
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let id = editor.and_then(|editor| Some(self.empty_doc(editor, cx)?.view_id));
        if let Some(id) = id {
            self.empty_hint.0.insert(id);
            cx.notify();
        }
    }

    /// Never show the hint again.
    pub(super) fn stop_empty_hint(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.write_preference(false, KEY, json!("hidden"), cx) {
            self.message("error", format!("Could not change {KEY}. {error:#}"), cx);
        }
    }

    /// Escape closes the hint if there is nothing else to close.
    pub(super) fn empty_hint_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.key != "escape"
            || key.modifiers.modified()
            || w.has_pending_keystrokes()
            || self.picker.is_some()
            || self.notices.list.has_toasts()
            || self.language_status.anchor.is_some()
            || cx.has_active_drag()
        {
            return false;
        }
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let has_hint = editor.is_some_and(|editor| {
            editor.focus_handle(cx).is_focused(w)
                && editor.read(cx).selections().len() == 1
                && self.has_empty_hint(editor, cx)
        });
        if !has_hint || self.takes_key(HIDE, key, w, cx) {
            return false;
        }
        self.close_empty_hint(cx);
        true
    }
}
