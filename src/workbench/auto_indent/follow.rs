//! Typing in editors that no document keeps a record of: a separate window
//! and the cells of a notebook.
use super::*;
use document::Before;
use gpui::Subscription;
use std::{cell::RefCell, rc::Rc};

/// What an editor held before the change it is about to report.
pub(in crate::workbench) struct Follower {
    typing: Rc<completions::Typing>,
    last: RefCell<Before>,
    selections: RefCell<Ranges>,
}

impl Follower {
    pub(in crate::workbench) fn attach(
        editor: &Entity<EditorState>,
        cx: &mut Context<Workbench>,
    ) -> (Rc<Self>, Subscription) {
        let typing = completions::Typing::attach(editor, cx);
        let state = editor.read(cx);
        let follower = Rc::new(Self {
            typing,
            last: RefCell::new(Before::editor(state)),
            selections: RefCell::new(state.selections()),
        });
        let edits = cx.subscribe(editor, |app, editor, event, cx| {
            app.note_edits(&editor, event, cx);
        });
        (follower, edits)
    }

    /// The text has changed. This can change it once more.
    pub(in crate::workbench) fn changed(
        &self,
        app: &mut Workbench,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        app.take_line_break(editor);
        let new = Before::editor(editor.read(cx));
        let text = new.text.clone();
        let old = self.last.replace(new);
        if let Some((_, typed)) = self.typing.take() {
            app.after_typing(editor, &old, &text, typed, w, cx);
        }
    }

    /// The editor has something new to show. True if a selection moved.
    pub(in crate::workbench) fn observed(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut App,
    ) -> bool {
        pairs::check(editor, cx);
        let state = editor.read(cx);
        if state.is_composing() || *self.selections.borrow() == state.selections() {
            return false;
        }
        self.selections.replace(state.selections());
        // A typed character still needs the state before it.
        if !self.typing.pending() {
            self.last.replace(Before::editor(state));
        }
        true
    }
}
