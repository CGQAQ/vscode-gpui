//! Tips for breakpoints beside the numbers, and a faint icon under the mouse
//! where a click makes one.
use super::*;
use crate::workbench::{
    debug::{
        Tone,
        beside::{Beside, line_at},
        glyph,
    },
    decorations::Icons,
    fonts::Letters,
};
use decoration_layer::COLUMN;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, HitboxBehavior, MouseMoveEvent, Pixels, canvas, point,
    size,
};

/// The editor draws the icons of lines in this size, as a part of their height.
const ICON: f32 = 0.6;
const HINT: &str = "Click to add a breakpoint";

/// One place in the column, over the icon that the editor draws there.
fn place(id: &'static str, row: usize, top: Pixels, height: Pixels, tip: String) -> Stateful<Div> {
    div()
        .id((id, row))
        .absolute()
        .left_0()
        .top(top)
        .w_full()
        .h(height)
        .cursor_pointer()
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
}

impl Workbench {
    pub(in crate::workbench) fn point_marks_layer(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        lines: lines::Lines,
        icons: Icons,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Beside { points, stop, adds } = self.points_beside(state.entity_id())?;
        let text = self.text_behind(state.entity_id())?;
        if !(self.settings).has_icon_column(text.place(), text.language())
            || points.is_empty() && !adds
        {
            return None;
        }
        let owner = cx.weak_entity();
        let (state, letters) = (state.clone(), letters.clone());
        let watched = state.clone();
        #[cfg(feature = "smoke")]
        let (seen, target) = (owner.clone(), state.entity_id());
        let layer = canvas(
            move |_, w, cx| {
                let editor = state.read(cx);
                let height = editor.line_height()?;
                let left = lines::numbers_left(editor, &lines, &letters, w)? - height * COLUMN;
                let area = editor.input_bounds();
                let edge = area.left() + editor.text_origin_offset()?;
                let margin = Bounds::from_corners(
                    point(left, area.top()),
                    point(edge.max(left), area.bottom()),
                );
                let top = |row| Some(editor.row_bounds(row)?.top() - area.top());
                let visible = guide_layer::visible_rows(editor, editor.visible_row_range()?);
                let visible = visible.collect::<Vec<_>>();
                let marks = points.iter().filter(|(row, _)| visible.contains(row));
                let marks = marks
                    .filter_map(|(row, tip)| {
                        Some(place("point", *row, top(*row)?, height, tip.clone()))
                    })
                    .collect::<Vec<_>>();
                let near = line_at(editor, w.mouse_position()).map(|(row, _)| row);
                let free = near.filter(|row| adds && !points.iter().any(|(other, _)| other == row));
                let hint = free.and_then(|row| {
                    let app = owner.upgrade()?;
                    let (has_tests, has_picture) = app.read(cx).taken(&state, row, cx);
                    if has_tests {
                        return None;
                    }
                    let hint = place("point-hint", row, top(row)?, height, HINT.into());
                    if stop == Some(row) || has_picture && icons == Icons::Column {
                        return Some(hint);
                    }
                    let picture = icon(
                        glyph("debug/breakpoint.svg"),
                        f32::from(height) * ICON,
                        Tone::On.color(cx),
                    );
                    let picture = picture.opacity(0.4);
                    Some(hint.flex().items_center().child(picture))
                });
                let hitbox = w.insert_hitbox(margin, HitboxBehavior::Normal);
                let room = size(height * COLUMN, area.size.height);
                let lane = |marks: Vec<Stateful<Div>>, w: &mut Window, cx: &mut App| {
                    let lane = div().relative().w(room.width).h(room.height);
                    let mut lane = lane.overflow_hidden().children(marks).into_any_element();
                    let space = room.map(AvailableSpace::Definite);
                    lane.prepaint_as_root(margin.origin, space, w, cx);
                    lane
                };
                let marks = lane(marks, w, cx);
                let hint: Option<AnyElement> = hint.map(|hint| lane(vec![hint], w, cx));
                Some((marks, hint, hitbox, near))
            },
            move |_, shown, w, cx| {
                let Some((mut marks, hint, hitbox, near)) = shown else {
                    return;
                };
                marks.paint(w, cx);
                // Something else can lie over the numbers.
                let near = near.filter(|_| hitbox.is_hovered(w));
                #[cfg(feature = "smoke")]
                let _ = seen.update(cx, |app, _| {
                    let shown = near.filter(|_| hint.is_some()).map(|row| (target, row));
                    let last = &mut app.debug.hint;
                    if shown.is_some() || last.is_some_and(|(id, _)| id == target) {
                        *last = shown;
                    }
                });
                if near.is_some()
                    && let Some(mut hint) = hint
                {
                    hint.paint(w, cx);
                }
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let now = hitbox
                        .is_hovered(w)
                        .then(|| line_at(watched.read(cx), event.position));
                    if now.flatten().map(|(row, _)| row) != near {
                        w.refresh();
                    }
                });
            },
        );
        Some(layer.absolute().inset_0().size_full())
    }

    /// Whether a row has tests, or a picture of an extension.
    fn taken(&self, editor: &Entity<EditorState>, row: usize, cx: &App) -> (bool, bool) {
        let drawn = self.decorations.drawn(editor.entity_id(), cx);
        let has_picture =
            drawn.is_some_and(|drawn| drawn.needs_lane(editor.read(cx).text(), &[row]));
        (self.tests_take(editor, row, cx).is_some(), has_picture)
    }
}
