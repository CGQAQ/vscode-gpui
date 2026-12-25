//! Clicks on the arrow beside a line that fold more than one part: with Shift
//! or the middle button the parts inside, with Alt those beside it.
use super::{
    commands::{Changes, Folds},
    leave_closed,
};
use gpui::{App, Entity, MouseButton, MouseDownEvent};
use gpui_kit::component::input::{EditorState, GutterColumn, InputHitArea};

/// Whether the click was one of those. The component does the plain ones.
pub(in crate::workbench) fn press(
    editor: &Entity<EditorState>,
    event: &MouseDownEvent,
    cx: &mut App,
) -> bool {
    let keys = event.modifiers;
    let middle = event.button == MouseButton::Middle;
    if !middle && (event.button != MouseButton::Left || !keys.alt && !keys.shift) {
        return false;
    }
    let state = editor.read(cx);
    let Some(hit) = state.hit_test(event.position) else {
        return false;
    };
    let InputHitArea::Gutter { column, .. } = hit.area else {
        return false;
    };
    let line = hit.row.filter(|_| column == Some(GutterColumn::FoldIcons));
    let closed = state.display_map().folded_ranges();
    let closed = closed.iter().map(|fold| fold.start_line).collect();
    let folds = Folds::new(state.fold_candidates(), closed);
    let changes = line.map_or_else(Changes::new, |line| folds.pressed(line, keys.alt));
    if changes.is_empty() {
        return false;
    }
    editor.update(cx, |state, cx| {
        for (line, closes) in changes {
            state.set_folded(line, closes, cx);
        }
        leave_closed(state, cx);
    });
    true
}
