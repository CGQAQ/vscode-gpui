use super::*;
use crate::workbench::accessible_view::{HELP, HIDDEN, NEXT, PREVIOUS};

impl Workbench {
    /// The Accessible View above everything but lists and menus.
    pub(super) fn accessible_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let shown = self.accessible_view()?;
        let colors = theme::palette(cx);
        let area = window.viewport_size();
        let width = (f32::from(area.width) * 0.62).clamp(280., 800.);
        let height = (f32::from(area.height) * 0.6).clamp(160., 560.);
        let left = (f32::from(area.width) - width) / 2.;
        // Out of sight it still has the keyboard, and a screen reader reads it.
        let hidden = self.settings.get(HIDDEN, "") == true;
        let left = if hidden { -2. * width } else { left };
        let text = Editor::new(shown.editor)
            .context_menu(text_menu(shown.editor))
            .readonly(true)
            .appearance(false)
            .bordered(false)
            .size_full()
            .aria_label(shown.label)
            .font_family(fonts::mono(cx))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .line_height(px(20.));
        let button =
            |command: &'static str, name, glyph, title: &'static str, cx: &mut Context<Self>| {
                let glyph = self.product_icons.get(name, icons::drawn(glyph));
                self.fixed_tool(command, glyph, title, cx)
            };
        let bar = row()
            .flex_shrink_0()
            .h(px(32.))
            .pl(px(14.))
            .pr(px(6.))
            .gap(px(2.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(label(shown.title.clone()).flex_1().min_w_0())
            .child(self.tool_row("accessible-view", &shown.title, cx, |cx| {
                row()
                    .gap(px(2.))
                    .when(shown.several, |bar| {
                        bar.child(button(PREVIOUS, "arrow-up", '\u{eaa1}', "Previous", cx))
                            .child(button(NEXT, "arrow-down", '\u{ea9a}', "Next", cx))
                    })
                    .when(!shown.help, |bar| {
                        bar.child(button(HELP, "question", '\u{eb32}', "Help", cx))
                    })
                    .child({
                        let close = tool_button("accessible-close", "Close", cx)
                            .child(icon(
                                self.product_icons.get("close", icons::CLOSE),
                                16.,
                                colors.text,
                            ))
                            .on_click(
                                cx.listener(|app, _, w, cx| app.leave_accessible_view(w, cx)),
                            );
                        self.in_header(close, cx)
                    })
            }));
        Some(
            col()
                .id("accessible-view")
                .key_context("AccessibleView")
                .absolute()
                .left(px(left))
                .top(px(48.))
                .w(px(width))
                .h(px(height))
                .rounded(px(6.))
                .bg(rgb(colors.picker))
                .border_1()
                .border_color(rgb(colors.input_border))
                .shadow_lg()
                .occlude()
                .children(webview_cutout(cx))
                // A click on the edge must not take the keyboard away.
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .child(bar)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .px(px(10.))
                        .py(px(6.))
                        .child(text),
                ),
        )
    }
}
