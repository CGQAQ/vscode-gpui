//! The widget that searches the page of an extension.
use super::*;
use crate::workbench::details::find;

const WIDTH: f32 = 310.;
const RIGHT: f32 = 28.;

impl Workbench {
    pub(super) fn details_find(&self, page: &ExtensionPage, cx: &mut Context<Self>) -> Option<Div> {
        let find = page.shown_find()?;
        let colors = theme::palette(cx);
        let back = theme::named_color(cx, "editorWidget.background", colors.editor)
            .unwrap_or(colors.picker);
        let named = |key, other| theme::named_color(cx, key, back).unwrap_or(other);
        let glyph = |name, glyph| self.product_icons.get(name, icons::drawn(glyph)).to_vec();
        let (up, down) = ('\u{eaa1}', '\u{ea9a}');
        let buttons = [
            (
                find::PREVIOUS,
                "Previous Match",
                glyph("arrow-up", up),
                find.found,
            ),
            (
                find::NEXT,
                "Next Match",
                glyph("arrow-down", down),
                find.found,
            ),
            (find::CLOSE, "Close", glyph("close", '\u{ea76}'), true),
        ];
        let buttons = buttons.map(|(id, title, art, enabled)| {
            let tint = if enabled { colors.text } else { colors.dim };
            tool_button(id, title, cx)
                .size(px(22.))
                .child(icon(&art, 16., tint))
                .when(!enabled, |s| s.opacity(0.5).cursor_default())
                .when(enabled, |s| {
                    s.on_click(cx.listener(move |app, _, w, cx| app.find_in_details(id, w, cx)))
                })
        });
        Some(
            div()
                .absolute()
                .top_0()
                .right(px(RIGHT))
                .w(px(WIDTH))
                .max_w(gpui::relative(0.8))
                .key_context("ExtensionFind")
                .occlude()
                .bg(rgb(back))
                .text_color(rgb(named("editorWidget.foreground", colors.text)))
                .text_size(px(12.))
                .border_1()
                .border_color(rgb(named("widget.border", colors.input_border)))
                .rounded_b(px(4.))
                .shadow_md()
                .p(px(4.))
                .child(
                    row()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&find.query).field(colors)),
                        )
                        .children(buttons),
                ),
        )
    }
}
