//! The tests of a text with an editor beside its line numbers.
use super::*;
use crate::workbench::{Workbench, view::test_marks::Lane};
use gpui::{AvailableSpace, Bounds, canvas, point, size};

/// The buttons are above the editor, like the controls of hidden lines.
pub(super) fn layer(
    app: &Workbench,
    state: &Rc<State>,
    rows: &Rc<Rows>,
    right: &Right,
    style: Style,
    cx: &mut Context<Workbench>,
) -> Option<Div> {
    let (editor, side) = (right.editor.entity_id(), right.side);
    let marks = app.tests_beside(editor)?.clone();
    if style.gutter == px(0.) || marks.is_empty() {
        return None;
    }
    let (state, rows, owner) = (state.clone(), rows.clone(), cx.entity());
    let tall = px(style.tall);
    let before = match style.layout {
        Layout::Split => px(0.),
        Layout::Unified => style.old_gutter,
    };
    let layer = canvas(
        move |area, w, cx| {
            let (model, layout) = (state.model(), state.layout());
            let left = state.area(side).left() + before;
            let top = state.top();
            let place = |line: usize| {
                let row = rows.display(model.side_row(side, line, layout)?);
                Some(area.top() + tall * (row as f32 - top))
            };
            let folded = rows.folded();
            let mut shown: Vec<_> = (marks.iter().map(|placed| placed.row))
                .filter(|line| !folded.iter().any(|lines| lines.contains(line)))
                .filter_map(|line| Some((line, place(line)?)))
                .filter(|(_, top)| *top + tall > area.top() && *top < area.bottom())
                .collect();
            shown.dedup();
            let lane = Lane {
                left,
                wide: extras::ICONS,
                height: tall,
                area: Bounds::new(point(left, area.top()), area.size),
                rows: shown,
            };
            let room = size(lane.wide, area.size.height).map(AvailableSpace::Definite);
            let corner = point(left, area.top());
            let mut buttons =
                owner.update(cx, |app, cx| app.test_buttons(editor, &marks, &lane, cx));
            buttons.prepaint_as_root(corner, room, w, cx);
            buttons
        },
        |_, mut buttons, w, cx| buttons.paint(w, cx),
    );
    Some(div().absolute().inset_0().child(layer.size_full()))
}
