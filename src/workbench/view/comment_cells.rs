//! Discussions about cells of a notebook, below what a cell has printed. As in
//! Code OSS they are always open, and nothing is beside the lines of a cell.
use super::*;
use crate::workbench::document::Document;
use comment_threads_view::notes_height;
use gpui::AnyElement;
use host::review_comments::Thread;

impl Workbench {
    pub(in crate::workbench) fn cell_comments(
        &self,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let threads = self.comments.data.threads.iter();
        let mine = |t: &&Thread| t.in_cell() && Some(t.text()) == doc.key();
        let threads: Vec<_> = threads.filter(mine).collect();
        // Another editor of the notebook can have the text fields.
        let mut books = self
            .tabs
            .iter()
            .filter(|tab| matches!(tab, Tab::Notebook(_)));
        if threads.is_empty()
            || !self.commenting()
            || !books.any(|tab| tab.texts().any(|own| own.editor == doc.editor))
        {
            return vec![];
        }
        let widgets = threads.into_iter().map(|thread| {
            let (key, count) = (thread.key(), thread.comments.len());
            div()
                .mt(px(6.))
                .h(px(self.review_height(thread)))
                .child(self.comment_widget(thread, (doc.editor.entity_id(), false), cx))
                .on_children_prepainted(cx.processor(move |app, _: Vec<_>, _, cx| {
                    let scroll = app.comments.scroll.get(&key);
                    if let Some(height) = scroll.and_then(|scroll| notes_height(scroll, count)) {
                        app.measured_comments(vec![(key, height)], cx);
                    }
                }))
                .into_any_element()
        });
        widgets.collect()
    }
}
