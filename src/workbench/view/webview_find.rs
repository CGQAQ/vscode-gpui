//! A page in an editor and the widget that searches it.
use super::*;
use crate::workbench::webviews;

const WIDTH: f32 = 310.;
const RIGHT: f32 = 28.;

impl Workbench {
    pub(in crate::workbench) fn web_page(&self, pane: &WebPane, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .size_full()
            .when(pane.searchable, |s| {
                s.key_context(match pane.shown_find() {
                    Some(_) => "WebviewEditor WebviewFound",
                    None => "WebviewEditor",
                })
            })
            .child(pane.panel.element())
            .children(self.page_find_widget(pane, cx))
    }

    fn page_find_widget(&self, pane: &WebPane, cx: &mut Context<Self>) -> Option<Div> {
        let find = pane.shown_find()?;
        let colors = theme::palette(cx);
        let back = theme::named_color(cx, "editorWidget.background", colors.editor)
            .unwrap_or(colors.picker);
        let named = |key, other| theme::named_color(cx, key, back).unwrap_or(other);
        let moves = find.moves(cx);
        let glyph = |name, glyph| self.product_icons.get(name, icons::drawn(glyph)).to_vec();
        let buttons = [
            (
                webviews::PREVIOUS,
                "Previous Match",
                glyph("arrow-up", '\u{eaa1}'),
                moves,
            ),
            (
                webviews::NEXT,
                "Next Match",
                glyph("arrow-down", '\u{ea9a}'),
                moves,
            ),
            (webviews::CLOSE, "Close", glyph("close", '\u{ea76}'), true),
        ];
        let buttons = buttons.map(|(id, title, art, enabled)| {
            let tint = if enabled { colors.text } else { colors.dim };
            tool_button(id, title, cx)
                .size(px(22.))
                .child(icon(&art, 16., tint))
                .when(!enabled, |s| s.opacity(0.5).cursor_default())
                .when(enabled, |s| {
                    s.on_click(cx.listener(move |app, _, w, cx| app.page_find(id, w, cx)))
                })
        });
        Some(
            div()
                .absolute()
                .top_0()
                .right(px(RIGHT))
                .w(px(WIDTH))
                .max_w(relative(0.8))
                .key_context("WebviewFind")
                .occlude()
                .bg(rgb(back))
                .text_color(rgb(named("editorWidget.foreground", colors.text)))
                .text_size(px(12.))
                .border_1()
                .border_color(rgb(named("widget.border", colors.input_border)))
                .rounded_b(px(4.))
                .raised(colors)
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
                )
                .children(webview_cutout(cx)),
        )
    }
}
