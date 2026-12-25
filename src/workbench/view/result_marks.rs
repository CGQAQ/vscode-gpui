//! The matches of a Search Editor in the text of its results.
use super::{selection_layer::Rows, *};
use fonts::Letters;
use gpui::{BorderStyle, ContentMask, canvas, fill, outline, rgba};
use std::{ops::Range, rc::Rc};

impl Workbench {
    /// The matches in this text, if it belongs to a Search Editor.
    pub(super) fn result_marks(
        &self,
        state: &Entity<EditorState>,
        letters: Letters,
    ) -> Option<impl IntoElement + use<>> {
        let marks = self.tabs.iter().find_map(|tab| match tab {
            Tab::Search(page) if page.doc.editor == *state => Some(page.marks.clone()),
            _ => None,
        })?;
        Some(layer(state, letters, marks))
    }
}

fn layer(
    state: &Entity<EditorState>,
    letters: Letters,
    marks: Rc<Vec<Range<usize>>>,
) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            let editor = state.read(cx);
            let Some(layout) = guide_layer::Layout::new(editor, &letters, w) else {
                return;
            };
            let rows = Rows::new(editor, &letters, w).cut(layout.clip);
            let shown = rows.shown();
            let first = marks.partition_point(|mark| mark.end < shown.start);
            let inside = marks[first..].iter();
            let inside = inside.take_while(|mark| mark.start <= shown.end);
            let pieces = inside.flat_map(|mark| rows.pieces(mark, false, w));
            let pieces: Vec<_> = pieces.map(|piece| piece.bounds()).collect();
            let color = |name, usual| rgba(theme::ink(cx, name, usual, usual));
            let ground = color("searchEditor.findMatchBackground", 0xea5c0038);
            let line = color("searchEditor.findMatchBorder", 0);
            let style = match cx.global::<theme::Active>().kind.as_str() {
                "hcDark" | "hcLight" => BorderStyle::Dashed,
                _ => BorderStyle::Solid,
            };
            let mask = ContentMask {
                bounds: layout.clip,
            };
            w.with_content_mask(Some(mask), |w| {
                for piece in pieces {
                    w.paint_quad(fill(piece, ground));
                    if line.a > 0. {
                        w.paint_quad(outline(piece, line, style));
                    }
                }
            });
        },
    )
    .absolute()
    .size_full()
}
