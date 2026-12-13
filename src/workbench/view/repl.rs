use super::*;
use gpui_kit::component::input::Textarea;

fn symbol(kind: &str) -> char {
    match kind {
        "function" | "method" | "constructor" => '\u{ea8c}',
        "variable" => '\u{ea88}',
        "field" => '\u{eb5f}',
        "class" | "interface" => '\u{eb5b}',
        "module" => '\u{eb61}',
        "property" => '\u{ea8b}',
        "keyword" => '\u{eb62}',
        _ => '\u{ea93}',
    }
}

impl Workbench {
    pub(super) fn debug_console(&self, height: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let output = div()
            .id("debug-console")
            .px(px(18.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when_some(self.repl.scroll(), |s, scroll| s.track_scroll(scroll))
            .children(
                self.repl
                    .output()
                    .iter()
                    .map(|line| div().child(line.clone())),
            );
        let mut panel = col()
            .size_full()
            .font_family("Menlo")
            .text_size(px(12.))
            .child(output);
        if !self.repl.enabled() {
            return panel;
        }
        if let Some(menu) = self.repl.menu.as_ref().filter(|m| !m.items.is_empty()) {
            let id = menu.id;
            let popup = div()
                .id("console-completions")
                .occlude()
                .overflow_y_scroll()
                .track_scroll(&menu.scroll)
                .ml(px(30.))
                .mr(px(12.))
                .max_w(px(430.))
                .max_h(px((height - 70.).clamp(24., 150.)))
                .border_1()
                .border_color(rgb(colors.input_border))
                .rounded(px(4.))
                .bg(rgb(colors.picker))
                .text_color(rgb(colors.text))
                .shadow_lg()
                .children(menu.items.iter().enumerate().map(|(ix, item)| {
                    let selected = ix == menu.selected;
                    row()
                        .id(("console-item", ix))
                        .w_full()
                        .h(px(23.))
                        .px(px(6.))
                        .gap(px(6.))
                        .cursor_pointer()
                        .when(selected, |s| {
                            s.bg(rgb(colors.active)).text_color(rgb(colors.active_text))
                        })
                        .when(!selected, |s| s.hover(|s| s.bg(rgb(colors.hover))))
                        .when_some(icons::codicon(symbol(&item.kind)), |s, svg| {
                            s.child(icon(
                                &svg,
                                15.,
                                if selected {
                                    colors.active_text
                                } else {
                                    colors.link
                                },
                            ))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(item.label.clone()),
                        )
                        .child(
                            div()
                                .max_w(relative(0.6))
                                .truncate()
                                .text_color(rgb(if selected {
                                    colors.active_text
                                } else {
                                    colors.dim
                                }))
                                .child(item.detail.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |app, _, w, cx| {
                                w.prevent_default();
                                cx.stop_propagation();
                                app.choose_console_item(id, ix, w, cx);
                            }),
                        )
                }));
            panel = panel.child(popup);
        }
        panel.child(
            row()
                .flex_shrink_0()
                .gap(px(6.))
                .px(px(12.))
                .py(px(3.))
                .border_t_1()
                .border_color(rgb(colors.border))
                .child(icon(icons::CHEVRON_RIGHT, 14., colors.link))
                .child(
                    div().flex_1().min_w_0().child(
                        Textarea::new(&self.repl.input)
                            .appearance(false)
                            .bordered(false),
                    ),
                ),
        )
    }
}
