//! Tips for the controls that fold code. The numbers are drawn with them.
use super::*;
use gpui::{AvailableSpace, canvas};

const EXPAND: &str = "Click to expand the range.";
const COLLAPSE: &str = "Click to collapse the range.";

/// Place this over the editor.
pub(in crate::workbench) fn layer(
    state: &Entity<EditorState>,
    lines: lines::Lines,
) -> Option<impl IntoElement + use<>> {
    if !lines.has_controls() {
        return None;
    }
    let state = state.clone();
    let layer = canvas(
        move |area, w, cx| {
            let folds = lines::folds(state.read(cx), &lines, w);
            let tips = folds.into_iter().map(|(row, bounds, folded)| {
                let tip = if folded { EXPAND } else { COLLAPSE };
                let at = bounds.origin - area.origin;
                div()
                    .id(("fold-tip", row))
                    .absolute()
                    .left(at.x)
                    .top(at.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            });
            let tips = tips.collect::<Vec<_>>();
            if tips.is_empty() {
                return None;
            }
            let layer = div()
                .relative()
                .size_full()
                .overflow_hidden()
                .children(tips);
            let mut layer = layer.into_any_element();
            let room = area.size.map(AvailableSpace::Definite);
            layer.prepaint_as_root(area.origin, room, w, cx);
            Some(layer)
        },
        |_, layer, w, cx| {
            if let Some(mut layer) = layer {
                layer.paint(w, cx);
            }
        },
    );
    Some(layer.absolute().inset_0().size_full())
}
