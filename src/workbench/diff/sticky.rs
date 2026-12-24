//! The first lines of the blocks around the modified text stay at the top, as
//! in an editor. Their numbers belong to the list.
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
        let editor = self.right.as_ref()?.editor.clone();
        let mut panes = workbench.sticky.panes.iter();
        let pane = panes.find(|pane| pane.editor == editor)?;
        let (session, frame) = (pane.session, pane.frame.clone());
        let (state, owner) = (self.state.clone(), cx.weak_entity());
        let family = cx.theme().mono_font_family.clone();
        let numbers = canvas(
            move |_, w, cx| {
                let rows = frame.borrow().rows.clone();
                let height = rows.last()?.bounds.bottom() - rows[0].bounds.top();
                let area = state.area(Side::New);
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
                let column = column.bg(rgb(gutter)).text_size(px(line::TEXT));
                let column = column.line_height(px(LINE)).font_family(family);
                let column = column.children(rows.iter().map(|row| {
                    let (line, shown) = (row.start, row.bounds.size.height);
                    let owner = owner.clone();
                    // The last one goes out at the top of its place.
                    let number = style.number(Some(line), style.gutter);
                    let number = number.absolute().left(before).top(shown - px(LINE));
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
                            let end = event.modifiers.shift;
                            let _ = owner.update(cx, |app, cx| {
                                app.sticky_goto(session, line, end, false, w, cx);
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
