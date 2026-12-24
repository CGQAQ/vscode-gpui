//! Lines that wrap at a column. The component wraps at the right edge of its
//! text, so the text gets as narrow as the column. The scroll bar and the
//! marks beside it stay at the edge of the editor, and the empty space
//! between them belongs to the text.
use super::*;
use gpui::{
    App, Bounds, CursorStyle, Edges, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, PlatformInput, ScrollEvent, Styled, canvas, point, px,
};

/// The space inside the component on each side, and after the longest line.
const SIDE: f32 = 4.;
const AFTER: f32 = 10.;

impl settings::Settings {
    /// The column for the setting, unless lines wrap elsewhere.
    pub(in crate::workbench) fn wrap_column(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> Option<usize> {
        let value = self.at(path, KEY, language).as_str();
        let column = self.at(path, "editor.wordWrapColumn", language);
        let column = column.as_f64().map_or(80., f64::trunc);
        matches!(value, Some("wordWrapColumn" | "bounded")).then(|| column.clamp(1., 1e6) as usize)
    }
}

/// How wide the component has to be. The numbers beside the text have their
/// width after they were drawn once.
pub(in crate::workbench) fn width(state: &EditorState, column: usize, letter: Pixels) -> Pixels {
    let numbers = state.text_origin_offset().unwrap_or_default();
    // Rounding must not move the last letter.
    numbers + letter * column as f32 + px(2. * SIDE + AFTER + 0.5)
}

/// Lets the scroll bar begin at the edge of the editor again.
pub(in crate::workbench) fn widen(state: &mut EditorState, space: Pixels, width: Pixels) {
    let side = px(SIDE);
    state.set_editor_paddings(Edges {
        top: px(0.),
        right: side + (space - width).max(px(0.)),
        bottom: px(0.),
        left: side,
    });
}

/// Place this first in the editor. A click beside the text counts as one at
/// its edge, and the wheel works there, too. The last pixels belong to the
/// scroll bar.
pub(in crate::workbench) fn beside(
    state: &Entity<EditorState>,
    bar: f32,
) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        move |bounds, w, cx| {
            let edge = state.read(cx).input_bounds().right();
            let from = point(edge + px(SIDE), bounds.top());
            let to = point(bounds.right() - px(bar), bounds.bottom());
            let area = (to.x > from.x).then(|| Bounds::from_corners(from, to));
            area.map(|area| (w.insert_hitbox(area, HitboxBehavior::Normal), edge))
        },
        |_, area, w, _| {
            let Some((area, edge)) = area else {
                return;
            };
            w.set_cursor_style(CursorStyle::IBeam, &area);
            let send = |event: PlatformInput, w: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            };
            let beside = area.clone();
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if phase.capture() && beside.is_hovered(w) {
                    let mut event = event.clone();
                    event.position.x = edge;
                    send(PlatformInput::MouseDown(event), w, cx);
                }
            });
            // The menu opens when the button goes up over the text.
            let beside = area.clone();
            w.on_mouse_event(move |event: &MouseUpEvent, phase, w, cx| {
                if phase.capture() && event.button == MouseButton::Right && beside.is_hovered(w) {
                    let mut event = event.clone();
                    event.position.x = edge;
                    send(PlatformInput::MouseUp(event), w, cx);
                }
            });
            w.on_mouse_event(move |event: &ScrollEvent, phase, w, cx| {
                if phase.capture() && area.should_handle_scroll(w) {
                    let mut event = event.clone();
                    event.position.x = edge;
                    send(PlatformInput::Scroll(event), w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_values_wrap_at_a_column() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.wrap_column(None, ""), None);
        settings.user = json!({KEY: "on", "[markdown]": {KEY: "bounded"}, "[rust]": {
            KEY: "wordWrapColumn", "editor.wordWrapColumn": 100.7
        }, "[go]": {KEY: "bounded", "editor.wordWrapColumn": -3}});
        let column = |language| settings.wrap_column(None, language);
        assert_eq!(column(""), None);
        assert_eq!(column("markdown"), Some(80));
        assert_eq!(column("rust"), Some(100));
        assert_eq!(column("go"), Some(1));
    }
}
