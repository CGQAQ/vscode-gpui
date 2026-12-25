//! The two halves of a split tab, with a divider between them.
use super::*;
use crate::workbench::halves::Other;

impl Workbench {
    /// How wide the half with the editor of a tab is.
    pub(super) fn half_width(&self, ix: usize, width: f32) -> f32 {
        let half = self.half(ix).filter(|_| !self.stacks_halves());
        half.map_or(width, |half| match half.second {
            true => width * (1. - half.share),
            false => width * half.share,
        })
    }

    /// Put the other half beside the editor of a tab.
    pub(super) fn with_half(&self, ix: usize, own: Div, width: f32, cx: &mut Context<Self>) -> Div {
        let Some(half) = self.half(ix) else {
            return own;
        };
        let (Some(doc), Some((editor, path, language))) = (self.text_of(ix), self.other_half(ix))
        else {
            return own;
        };
        let (local, context) = match &half.other {
            Other::View(_) => (Some(doc), self.document_context(doc)),
            Other::Defaults(_) => {
                let context = gpui::KeyContext::parse("CodeTextEditor ReadOnly");
                (None, context.unwrap_or_default())
            }
        };
        let tab = self.half_id(ix);
        let target = editor.entity_id();
        let focus = editor.focus_handle(cx);
        // The mouse must have ended a selection before the halves change
        // their roles. A menu opens on the press, so it can't wait for that.
        let release = {
            let focus = focus.clone();
            move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                if focus.is_focused(w) && !app.is_current_half(tab, target) {
                    cx.defer_here(w, move |app, w, cx| app.take_half(tab, w, cx));
                }
            }
        };
        let outside = release.clone();
        let beside = editor.clone();
        let content = self.source_editor(editor, path, language, local, true, cx);
        let other = div()
            .flex_1()
            .min_h_0()
            .pl(px(10.))
            .relative()
            .overflow_hidden()
            .key_context(context)
            .capture_action(cx.listener(
                move |app, _: &gpui_kit::component::input::Copy, window, cx| {
                    app.copy_from_editor(target, false, window, cx);
                },
            ))
            .capture_any_mouse_down(cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                app.press_beside(&beside, event, w, cx);
                if event.button == MouseButton::Right {
                    cx.defer_here(w, move |app, w, cx| {
                        if !app.is_current_half(tab, target) {
                            app.take_half(tab, w, cx);
                        }
                    });
                }
            }))
            .capture_any_mouse_up(cx.listener(move |app, _, w, cx| release(app, w, cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| outside(app, w, cx)),
            )
            .child(content)
            .children(local.and_then(|doc| self.lens_layer(editor, doc, cx)))
            .children(local.and_then(|doc| self.define_overlay(editor, doc, cx)));
        let room = width - self.half_width(ix, width);
        let room = if self.stacks_halves() { width } else { room };
        let aside = self.minimap_room(path, language, local, room);
        let other = self.with_finder(editor, (room, aside), other, cx);

        let colors = theme::palette(cx);
        let stacked = self.stacks_halves();
        let line = match stacked {
            true => "sideBySideEditor.horizontalBorder",
            false => "sideBySideEditor.verticalBorder",
        };
        let line = theme::named_color(cx, line, colors.editor).unwrap_or(colors.border);
        let (first, second) = if half.second {
            (other, own)
        } else {
            (own, other)
        };
        let part = |name| {
            col()
                .id(name)
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .border_color(rgb(line))
        };
        let first = part("first-half").flex_shrink_0().child(first);
        let second = part("second-half").flex_1().child(second);
        let divider = div().id("halves-divider").absolute().occlude();
        let share = relative(half.share);
        let (both, first, second, divider) = if stacked {
            (
                col(),
                first.h(share),
                second.border_t_1(),
                divider
                    .left_0()
                    .right_0()
                    .top(share)
                    .mt(px(-2.))
                    .h(px(5.))
                    .cursor_row_resize(),
            )
        } else {
            (
                row(),
                first.w(share),
                second.border_l_1(),
                divider
                    .top_0()
                    .bottom_0()
                    .left(share)
                    .ml(px(-2.))
                    .w(px(5.))
                    .cursor_col_resize(),
            )
        };
        let area = half.area.clone();
        both.relative()
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(
                gpui::canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(first)
            .child(second)
            .child(divider.hover(|s| s.bg(rgb(colors.accent))).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        app.even_halves(tab);
                        app.resizing = None;
                    } else {
                        app.resizing = Some(Resize::Halves(tab));
                    }
                    cx.notify();
                }),
            ))
    }
}
