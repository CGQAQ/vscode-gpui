//! The Output view: the text of a channel below its filter.
use super::*;

impl Workbench {
    pub(super) fn output_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let text = self.channels.editor.as_ref().map(|editor| {
            Editor::new(editor)
                .context_menu(text_menu(editor))
                .aria_label(format!("Output, {}", self.channels.label()))
                .readonly(true)
                .appearance(false)
                .bordered(false)
                .size_full()
                .font_family(fonts::mono(cx))
                .text_color(rgb(colors.text))
                .text_size(px(12.))
                .line_height(px(18.))
        });
        col()
            .id("output-body")
            .size_full()
            .bg(theme::line(cx, "outputView.background"))
            .child(self.output_bar(cx))
            .child(div().flex_1().min_h_0().w_full().px(px(18.)).children(text))
    }

    /// The filter, and what else can be done with the text.
    fn output_bar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let query = Input::new(&self.channels.query)
            .field(colors)
            .cleanable(true);
        let bar = row()
            .flex_shrink_0()
            .px(px(12.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(div().flex_1().min_w_0().mr(px(6.)).child(query));
        let shown = |name, glyph| icon(self.product_icons.get(name, glyph), 16., colors.icon);
        let tools = self.tool_row("output", "Output", cx, |cx| {
            let bar = row().flex_shrink_0().gap(px(4.));
            let bar = bar.when(self.channels.is_log(), |bar| {
                let hides = self.channels.hidden_levels().contains(&true);
                let (name, glyph) = match hides {
                    true => ("filter-filled", '\u{ebce}'),
                    false => ("filter", '\u{eaf1}'),
                };
                let button = tool_button("output-levels", "Filter by Level", cx)
                    .child(shown(name, icons::drawn(glyph)))
                    .when(hides, |s| s.toggled(cx));
                let button =
                    button.on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                        app.output_levels(event.position(), w, cx);
                    }));
                bar.child(self.in_header(button, cx))
            });
            let more = tool_button("output-more", "More Actions…", cx)
                .child(shown("ellipsis", icons::drawn('\u{ea7c}')))
                .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                    app.output_menu(event.position(), w, cx);
                }));
            let glyph = icons::drawn('\u{ea94}');
            let glyph = self.product_icons.get("go-to-file", glyph);
            // The menu behind the dots always has this one.
            let own = self.toolbar(toolbars::VIEW, cx);
            bar.children(self.head_tool(&own, output::EDITOR, glyph, "Open Output in Editor", cx))
                .child(self.in_header(more, cx))
        });
        bar.child(tools)
    }
}
