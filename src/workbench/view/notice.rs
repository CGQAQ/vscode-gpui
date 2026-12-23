//! A question in the corner that waits for an answer and leaves the focus
//! where it is.
use super::*;

fn card(
    id: &'static str,
    level: &str,
    text: impl Into<SharedString>,
    status_height: f32,
    cx: &Context<Workbench>,
) -> (Stateful<Div>, Div) {
    let colors = theme::palette(cx);
    let card = col()
        .id(id)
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
        .border_color(rgb(colors.input_border));
    let head = row()
        .gap(px(10.))
        .child(severity(level))
        .child(div().flex_1().min_w_0().child(text.into()));
    (card, head)
}

impl Workbench {
    /// What the developer tools ask or report. It stays until it is answered.
    pub(super) fn tool_card(
        &self,
        status_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (text, answers) = self.developer.card()?;
        let level = match self.developer.is_hunting() {
            true => "info",
            false => "warn",
        };
        let (card, head) = card("tool-notice", level, text, status_height, cx);
        let answers = answers.into_iter().map(|(id, title)| {
            button_base(id, title, cx)
                .on_click(cx.listener(move |app, _, w, cx| app.answer_tool_card(id, w, cx)))
        });
        let answers: Vec<_> = answers.collect();
        Some(
            card.child(head).child(
                row()
                    .gap(px(8.))
                    .flex_wrap()
                    .justify_end()
                    .children(answers),
            ),
        )
    }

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
        let (card, head) = card("recommendation-notice", "info", text, status_height, cx);
        Some(
            card.child(
                head.child(
                    tool_button("close-recommendations", "Close", cx)
                        .child(icon(close, 16., colors.text))
                        .on_click(
                            cx.listener(|app, _, w, cx| app.answer_recommendations("close", w, cx)),
                        ),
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
