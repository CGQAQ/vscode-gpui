//! A question in the corner that waits for an answer and leaves the focus
//! where it is.
use super::*;

impl Workbench {
    /// Asks about the extensions that this workspace recommends.
    pub(super) fn recommendation_card(
        &self,
        status_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let text = self.recommendation_notice()?;
        let colors = theme::palette(cx);
        let answer = |id: &'static str, title, cx: &mut Context<Self>| {
            button_base(id, title, cx)
                .on_click(cx.listener(move |app, _, w, cx| app.answer_recommendations(id, w, cx)))
        };
        let close = self.product_icons.get("close", icons::CLOSE);
        Some(
            col()
                .id("recommendation-notice")
                .absolute()
                .bottom(px(status_height + 11.))
                .right(px(12.))
                .w(px(430.))
                .gap(px(10.))
                .p(px(12.))
                .rounded(px(5.))
                .bg(rgb(colors.picker))
                .shadow_lg()
                .occlude()
                .children(webview_cutout(cx))
                .border_1()
                .border_color(rgb(colors.input_border))
                .child(
                    row()
                        .gap(px(10.))
                        .child(severity("info"))
                        .child(div().flex_1().min_w_0().child(text))
                        .child(
                            tool_button("close-recommendations", "Close", cx)
                                .child(icon(close, 16., colors.text))
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.answer_recommendations("close", w, cx)
                                })),
                        ),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .flex_wrap()
                        .justify_end()
                        .child(answer("install", "Install", cx))
                        .child(answer("show", "Show Recommendations", cx))
                        .child(answer("never", "Don't Show Again for this Repository", cx)),
                ),
        )
    }
}
