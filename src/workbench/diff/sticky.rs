//! The first lines of the blocks around a text with an editor stay at the top,
//! as in other editors. Their numbers belong to the list.
use super::*;
use crate::workbench::Tab;
use gpui::{AnyElement, AvailableSpace, MouseButton, canvas};

impl Workbench {
    /// The editor of a comparison with such lines. As in Code OSS there are
    /// none while unchanged lines are hidden.
    pub(in crate::workbench) fn sticky_inside(&self, ix: usize) -> Option<usize> {
        let Tab::Diff(diff, _) = self.tabs.get(ix)? else {
            return None;
        };
        let inner = self.groups.inner(ix).filter(|_| diff.is_live())?;
        (diff.state.options.get().hide.is_none()).then_some(inner)
    }
}

impl DiffEditor {
    pub(super) fn sticky_numbers(
        &self,
        workbench: &Workbench,
        style: Style,
        cx: &mut Context<Workbench>,
    ) -> Option<impl IntoElement + use<>> {
        let right = self.right.as_ref()?;
        let (editor, side) = (right.editor.clone(), right.side);
        let mut panes = workbench.sticky.panes.iter();
        let pane = panes.find(|pane| pane.editor == editor)?;
        let (session, frame) = (pane.session, pane.frame.clone());
        let (state, owner) = (self.state.clone(), cx.weak_entity());
        let letters = state.letters();
        let numbers = canvas(
            move |_, w, cx| {
                let rows = frame.borrow().rows.clone();
                let height = rows.last()?.bounds.bottom() - rows[0].bounds.top();
                let area = state.area(side);
                let origin = gpui::point(area.left(), rows[0].bounds.top());
                let before = match style.layout {
                    Layout::Split => px(0.),
                    Layout::Unified => style.old_gutter,
                };
                let width = before + style.gutter + px(line::SIGN);
                let back = style.colors.editor;
                let back = theme::color(cx, "editorStickyScroll.background", back, back);
                let gutter = theme::color(cx, "editorStickyScrollGutter.background", back, back);
                let column = div().relative().size_full().overflow_hidden();
                let column = column.bg(rgb(gutter)).text_size(letters.size);
                let column = column.line_height(px(style.tall)).font(letters.font);
                let column = column.children(rows.iter().map(|row| {
                    let (line, shown) = (row.start, row.bounds.size.height);
                    let owner = owner.clone();
                    // The last one goes out at the top of its place.
                    let ends = owner.upgrade().is_some_and(|app| {
                        let app = app.read(cx);
                        app.sticky.shows_end(session, line)
                    });
                    let shown_line = if ends { row.end } else { line };
                    let number = style.number(Some(shown_line), style.gutter);
                    let number = number.absolute().left(before).top(shown - px(style.tall));
                    div()
                        .absolute()
                        .left_0()
                        .top(row.bounds.top() - origin.y)
                        .w_full()
                        .h(shown)
                        .overflow_hidden()
                        .cursor_pointer()
                        .child(number)
                        .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            let keys = event.modifiers;
                            let _ = owner.update(cx, |app, cx| {
                                app.click_sticky((session, line), None, keys, w, cx);
                            });
                        })
                }));
                let mut column = column.into_any_element();
                let room = gpui::size(width, height).map(AvailableSpace::Definite);
                column.prepaint_as_root(origin, room, w, cx);
                Some(column)
            },
            |_, column: Option<AnyElement>, w, cx| {
                if let Some(mut column) = column {
                    column.paint(w, cx);
                }
            },
        );
        Some(numbers.absolute().size_0())
    }
}
