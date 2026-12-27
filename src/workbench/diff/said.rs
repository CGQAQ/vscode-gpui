//! What tests say behind the lines of a modified text that has no editor, like
//! the files of a list where nobody types.
use super::*;
use crate::workbench::{
    Workbench,
    test_notes::Home,
    view::test_notes::{Spot, spot},
};
use gpui::{App, Bounds, Window, point};

/// Place this over the lines.
pub(super) fn layer(
    app: &Workbench,
    diff: &DiffEditor,
    cx: &mut Context<Workbench>,
) -> Option<impl IntoElement + use<>> {
    let home = Home::Still(diff.version);
    if diff.types_modified() {
        return None;
    }
    let notes = app.notes_at(home)?.iter();
    let rows: Vec<_> = notes.map(|note| (note.row, note.is_error())).collect();
    let state = diff.state.clone();
    let letters = state.letters();
    let size = letters.size;
    let spots = move |_: &Workbench, _: &Window, _: &App| -> Option<(Bounds<Pixels>, Vec<Spot>)> {
        let mut clip = state.area(Side::New);
        // Only the list knows how much of a file is in sight.
        let view = state.select.frame.get();
        (clip.origin.y, clip.size.height) = (view.origin.y, view.size.height);
        let ends = rows.iter().filter_map(|&(row, is_error)| {
            let (end, line) = state.line_end(Side::New, row)?;
            let end = point(end, line.top());
            spot(row, is_error, end, px(state.tall()), size, clip)
        });
        Some((clip, ends.collect()))
    };
    Some(app.notes_canvas(home, spots, &letters, cx))
}
