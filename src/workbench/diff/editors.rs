//! The sides of a comparison as editors, for extensions.
use super::*;
use crate::workbench::EditorState;
use gpui::Entity;
use gpui_kit::component::input::Rope;

pub(in crate::workbench) struct SideEditor<'a> {
    pub is_new: bool,
    /// The address of its text.
    pub uri: &'a str,
    /// It has the cursors, once somebody put one there.
    pub editor: Option<&'a Entity<EditorState>>,
    /// The part of the text in sight.
    pub shown: Option<Range<Pos>>,
}

fn side(is_new: bool) -> Side {
    if is_new { Side::New } else { Side::Old }
}

impl DiffEditor {
    /// Both sides, without one that is an editor of its own in the tab.
    pub(in crate::workbench) fn editors(&self) -> impl Iterator<Item = SideEditor<'_>> {
        let is_ready = !self.is_waiting() && self.cells.is_none();
        let model = self.state.model();
        let view = self.viewport().or(self.state.sight.get());
        let sides = [(false, &self.original), (true, &self.modified)];
        let sides = sides.into_iter().filter(move |(is_new, uri)| {
            is_ready && !uri.is_empty() && self.typed_side() != Some(side(*is_new))
        });
        sides.map(move |(is_new, uri)| SideEditor {
            is_new,
            uri,
            editor: self.editor_of(is_new),
            shown: view.and_then(|view| {
                let rows = view.first..view.end;
                match is_new {
                    true => model.modified_range(rows, view.layout),
                    false => model.original_range(rows, view.layout),
                }
            }),
        })
    }

    pub(in crate::workbench) fn editor_of(&self, is_new: bool) -> Option<&Entity<EditorState>> {
        self.text(side(is_new)).map(|doc| &doc.editor)
    }

    pub(in crate::workbench) fn document_of(
        &self,
        is_new: bool,
    ) -> Option<&crate::workbench::Document> {
        self.text(side(is_new))
    }

    pub(in crate::workbench) fn text_of(&self, is_new: bool) -> Rope {
        self.state.text(side(is_new))
    }

    /// The lines of a side in sight, if this is its editor.
    pub(in crate::workbench) fn lines_in_sight(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<Range<usize>> {
        let side = self.editors().find(|side| side.editor == Some(editor))?;
        let shown = side.shown?;
        Some(shown.start.line..shown.end.line + 1)
    }

    /// Select a part of the side with this editor, and scroll there.
    pub(in crate::workbench) fn select_in(
        &self,
        editor: &Entity<EditorState>,
        (from, to): (Pos, Pos),
        cx: &mut Context<Workbench>,
    ) {
        crate::workbench::multi_cursor::set(editor, (from, to), &[], cx);
        let is_new = self.editor_of(true) == Some(editor);
        self.reveal_in(is_new, from.min(to), from.max(to), 2);
        cx.notify();
    }

    /// Scroll to a part of a side as an extension wants it.
    pub(in crate::workbench) fn reveal_in(&self, is_new: bool, start: Pos, end: Pos, kind: u8) {
        let state = &self.state;
        let layout = state.layout();
        let model = state.model();
        let source = if is_new { &model.new } else { &model.old };
        let Some(last) = source.len().checked_sub(1) else {
            return;
        };
        // A trailing newline has a final caret position but no separate diff row.
        let lines = [start.line.min(last), end.line.min(last)];
        let row = |line| match is_new {
            true => model.modified_row(line, layout),
            false => model.original_row(line, layout),
        };
        let [Some(first), Some(last)] = lines.map(row) else {
            return;
        };
        let lines = match is_new {
            true => lines,
            // Hidden parts are the same on both sides.
            false => [first, last].map(|row| model.modified_before(row, layout)),
        };
        regions::reveal(&mut state.regions.borrow_mut().list, lines);
        let visible = self.viewport().filter(|v| v.layout == layout);
        let (row, strategy) = match kind {
            3 => (first, ScrollStrategy::Top),
            0 | 2 if visible.is_some_and(|v| v.first <= first && last < v.end) => return,
            _ if visible.is_some_and(|v| last - first >= v.end - v.first) => {
                (first, ScrollStrategy::Top)
            }
            1 | 2 => (first.midpoint(last), ScrollStrategy::Center),
            _ if visible.is_some_and(|v| first < v.first) => (first, ScrollStrategy::Top),
            _ => (last, ScrollStrategy::Bottom),
        };
        state.scroll_to(row, strategy);
    }
}
