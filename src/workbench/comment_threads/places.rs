//! Which editors show discussions. All that somebody can see have the icons
//! beside their lines. A discussion has one text field, so it is only in one
//! editor of its text: in the one that was used last. The sides of a
//! comparison count as editors, and cells of notebooks have a view of their
//! own for theirs.
use super::*;
use crate::workbench::{diff::DiffEditor, editor_switch::Order, halves::Other};

/// An editor that can show discussions, and the name of its text.
type Reviewed<'a> = (&'a Entity<EditorState>, &'a Path);

impl Workbench {
    /// The editors of a tab that can have comments. The one with the cursor
    /// comes first.
    fn reviewed_in(&self, ix: usize) -> impl Iterator<Item = Reviewed<'_>> {
        let tab = self.tabs.get(ix);
        let own = tab.and_then(|tab| {
            let key = match tab {
                Tab::Doc(doc) => doc.key(),
                Tab::Linked(view) => view.key.as_deref(),
                Tab::Virtual(doc) => Some(Path::new(&doc.uri)),
                _ => None,
            };
            Some((tab.editor()?, key?))
        });
        let single = match tab {
            Some(Tab::Diff(diff, _)) => Some(&**diff),
            _ => None,
        };
        let list = match tab {
            Some(Tab::Changes(page)) => Some(&page.list),
            _ => None,
        };
        let listed = list.into_iter().flat_map(|list| {
            // The chosen file is in here twice, and the first one counts.
            list.chosen().into_iter().chain(list.on_screen())
        });
        let compared = single.into_iter().chain(listed);
        own.into_iter()
            .chain(compared.flat_map(DiffEditor::reviewed))
    }

    /// The editor of the active tab that commands for comments are about.
    pub(in crate::workbench) fn review_editor(&self) -> Option<&Entity<EditorState>> {
        let (editor, _) = self.reviewed_in(self.active).next()?;
        Some(editor)
    }

    /// The comparison that this editor is a side of.
    pub(super) fn compared_review(&self) -> Option<&DiffEditor> {
        match self.tabs.get(self.active)? {
            Tab::Diff(diff, _) => Some(diff),
            Tab::Changes(page) => page.list.chosen(),
            _ => None,
        }
    }

    pub(in crate::workbench) fn has_commenters(&self) -> bool {
        !self.comments.data.controllers.is_empty() && self.commenting()
    }

    /// The text of a tab, if it can have comments.
    pub(super) fn reviewed(&self, ix: usize) -> Option<&Path> {
        let (_, text) = self.reviewed_in(ix).next()?;
        Some(text)
    }

    /// Whether the active tab shows this discussion somewhere.
    pub(super) fn has_in_front(&self, thread: &Thread) -> bool {
        if thread.in_cell() {
            let tab = self.tabs.get(self.active);
            let book = tab.filter(|tab| matches!(tab, Tab::Notebook(_)));
            let mut cells = book.into_iter().flat_map(Tab::texts);
            return cells.any(|doc| doc.key() == Some(thread.text()));
        }
        let mut texts = self.reviewed_in_front();
        texts.any(|(_, text)| text == thread.text())
    }

    /// The editors of the tab in front. The one on the right of a comparison is
    /// a tab in its tab.
    fn reviewed_in_front(&self) -> impl Iterator<Item = Reviewed<'_>> {
        let front = self.groups.outer(self.active);
        let tabs = (0..self.tabs.len()).filter(move |ix| self.groups.outer(*ix) == front);
        tabs.flat_map(|ix| self.reviewed_in(ix))
    }

    /// The text of an editor that shows comments.
    pub(super) fn text_with_reviews(&self, editor: &Entity<EditorState>) -> Option<&Path> {
        if !self.has_commenters() {
            return None;
        }
        let mut all = (0..self.tabs.len()).flat_map(|ix| self.reviewed_in(ix));
        if let Some((_, text)) = all.find(|(own, _)| *own == editor) {
            return Some(text);
        }
        let mut views = self.halves.iter().filter_map(|half| match &half.other {
            Other::View(view) => Some(view),
            Other::Defaults(_) => None,
        });
        let view = views.find(|view| view.editor == *editor)?;
        view.key.as_deref()
    }

    /// Whether the open discussions of a text are in this editor.
    pub(super) fn holds_reviews(&self, editor: &Entity<EditorState>, text: &Path) -> bool {
        let home = |ix: usize| {
            let mut editors = self.reviewed_in(ix);
            Some(editors.find(|(_, own)| *own == text)?.0)
        };
        let is_in = |ix: usize| home(ix) == Some(editor);
        if home(self.active).is_some() {
            return is_in(self.active);
        }
        let tabs = 0..self.tabs.len();
        let mut shown = tabs.filter(|ix| self.groups.visible(*ix) && home(*ix).is_some());
        let Some(first) = shown.next() else {
            return false;
        };
        let rest: Vec<_> = shown.collect();
        if rest.is_empty() {
            return is_in(first);
        }
        let order = self.groups.editor_order(Order::Recent);
        let place = |ix: usize| order.iter().position(|one| *one == self.groups.outer(ix));
        let place = |ix: &usize| place(*ix).unwrap_or(usize::MAX);
        let last = std::iter::once(first).chain(rest).min_by_key(place);
        last.is_some_and(is_in)
    }

    pub(in crate::workbench) fn has_reviews(&self, editor: &Entity<EditorState>) -> bool {
        let text = self.text_with_reviews(editor);
        text.is_some_and(|text| self.holds_reviews(editor, text))
    }

    /// Go to an editor by its number. Another one can have its place then.
    pub(in crate::workbench) fn enter_editor(
        &mut self,
        editor: EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_ours = |tab: &Tab| match tab {
            Tab::Notebook(_) => tab.texts().any(|doc| doc.editor.entity_id() == editor),
            // These have two sides, and one of them gets the cursor.
            Tab::Diff(..) | Tab::Changes(_) => false,
            _ => tab.editor().is_some_and(|own| own.entity_id() == editor),
        };
        if self.tabs.get(self.active).is_some_and(is_ours) {
            return true;
        }
        if let Some(ix) = self.tabs.iter().position(is_ours) {
            self.activate(ix, w, cx);
        } else if let Some(tab) = self.tab_beside(editor) {
            self.take_half(tab, w, cx);
        } else {
            return self.enter_side(editor, w, cx);
        }
        true
    }

    /// The side of a comparison with this discussion becomes the one with the
    /// cursor, if the comparison is in front.
    pub(super) fn enter_reviewed_side(&mut self, key: Key, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.groups.outer(self.active);
        if !matches!(self.tabs.get(ix), Some(Tab::Diff(..) | Tab::Changes(_))) {
            return;
        }
        let Some(text) = self.comments.thread(key).map(Thread::text) else {
            return;
        };
        let side = self.reviewed_in_front().find(|(_, own)| *own == text);
        if let Some(editor) = side.map(|(editor, _)| editor.entity_id()) {
            self.enter_side(editor, w, cx);
        }
    }

    /// A click into the text field of a discussion makes its editor the
    /// active one, and the field keeps the keyboard.
    pub(in crate::workbench) fn write_in(
        &mut self,
        editor: EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.comments.focused_input(w, cx) else {
            return;
        };
        let was = self.active;
        if self.enter_editor(editor, w, cx)
            && (was != self.active || self.comments.focused_input(w, cx).is_none())
            && let Some(input) = self.comments.forms.get(&form)
        {
            w.focus(&input.focus_handle(cx), cx);
        }
    }
}
