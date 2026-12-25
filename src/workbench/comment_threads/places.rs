//! Which editors show discussions. All that somebody can see have the icons
//! beside their lines. A discussion has one text field, so it is only in one
//! editor of its text: in the one that was used last.
use super::*;
use crate::workbench::{editor_switch::Order, halves::Other};

impl Workbench {
    /// The text of a tab, if it can have comments.
    pub(super) fn reviewed(&self, ix: usize) -> Option<&Path> {
        match self.tabs.get(ix)? {
            Tab::Doc(doc) => doc.key(),
            Tab::Linked(view) => view.key.as_deref(),
            Tab::Virtual(doc) => Some(Path::new(&doc.uri)),
            _ => None,
        }
    }

    /// The text of an editor that shows comments.
    pub(super) fn text_with_reviews(&self, editor: &Entity<EditorState>) -> Option<&Path> {
        if self.comments.data.controllers.is_empty() || !self.commenting() {
            return None;
        }
        let mut tabs = self.tabs.iter();
        if let Some(ix) = tabs.position(|tab| tab.editor() == Some(editor)) {
            return self.reviewed(ix);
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
        let is_in = |ix: usize| self.tabs[ix].editor() == Some(editor);
        if self.reviewed(self.active) == Some(text) {
            return is_in(self.active);
        }
        let tabs = 0..self.tabs.len();
        let mut shown =
            tabs.filter(|ix| self.groups.visible(*ix) && self.reviewed(*ix) == Some(text));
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
        let is_ours = |tab: &Tab| tab.editor().is_some_and(|own| own.entity_id() == editor);
        if self.tabs.get(self.active).is_some_and(is_ours) {
            return true;
        }
        if let Some(ix) = self.tabs.iter().position(is_ours) {
            self.activate(ix, w, cx);
        } else if let Some(tab) = self.tab_beside(editor) {
            self.take_half(tab, w, cx);
        } else {
            return false;
        }
        true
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
