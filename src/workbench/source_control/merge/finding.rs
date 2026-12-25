//! The find box is over the text of a merge that was used last. In the sides
//! and in the base it can only search.
use super::*;

/// Where the keys of the find box work besides the result.
pub(super) const CONTEXT: &str = "MergeSide";

impl MergeEditor {
    /// The text that was used last. The base can be hidden since then.
    pub(super) fn used(&self) -> usize {
        match self.panes.last.get() {
            BASE_PANE if !self.layout.show_base => RESULT,
            last => last,
        }
    }

    fn focused(&self, w: &Window, cx: &gpui::App) -> Option<usize> {
        let focused = |editor: &Entity<EditorState>| editor.focus_handle(cx).is_focused(w);
        self.panes.editors.iter().position(focused)
    }
}

impl Workbench {
    fn merge_in(&self, ix: usize) -> Option<&MergeEditor> {
        self.merge_for(self.tabs.get(ix)?.doc()?)
    }

    pub(in crate::workbench) fn is_beside_result(
        &self,
        doc: &Document,
        editor: &Entity<EditorState>,
    ) -> bool {
        let merge = self.merge_for(doc);
        doc.editor != *editor && merge.is_some_and(|merge| merge.panes.editors.contains(editor))
    }

    /// The other texts of a merge with this result.
    pub(in crate::workbench) fn beside_result(
        &self,
        doc: &Document,
    ) -> impl Iterator<Item = &Entity<EditorState>> {
        let editors = self.merge_for(doc).map(|merge| merge.panes.editors.iter());
        let result = doc.editor.entity_id();
        (editors.into_iter().flatten()).filter(move |editor| editor.entity_id() != result)
    }

    /// Another text of a merge than its result, if that was used last.
    pub(in crate::workbench) fn merge_side_used(
        &self,
        ix: usize,
    ) -> Option<(&Entity<EditorState>, &Path)> {
        let merge = self.merge_in(ix)?;
        let used = Some(merge.used()).filter(|&used| used != RESULT)?;
        Some((&merge.panes.editors[used], merge.review.path()))
    }

    /// Whether another text of the merge in front has the keyboard.
    pub(in crate::workbench) fn in_merge_side(&self, w: &Window, cx: &gpui::App) -> bool {
        let focused = self.active_merge().and_then(|merge| merge.focused(w, cx));
        focused.is_some_and(|ix| ix != RESULT)
    }

    /// The next frame would notice this too, but a command comes first.
    pub(in crate::workbench) fn follow_merge_focus(&mut self, w: &Window, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let key = doc.map(|doc| doc.editor.entity_id().as_u64());
        if let Some(merge) = key.and_then(|key| self.git_merges.get_mut(&key))
            && let Some(focused) = merge.focused(w, cx)
            && focused != merge.panes.last.get()
        {
            merge.use_editor(focused, cx);
        }
    }

    /// Make room above the text that has the find box.
    pub(in crate::workbench) fn sync_merges(&mut self, cx: &mut Context<Self>) {
        for merge in self.git_merges.values_mut() {
            let rows = |ix: usize| {
                let finder = finder::of(merge.panes.editors[ix].entity_id(), cx)?;
                let rows = finder.read(cx).rows_above(cx);
                (rows > 0).then_some((ix, rows))
            };
            let room = (0..4).find_map(rows);
            merge.panes.make_room(room, merge.layout, cx);
        }
    }
}
