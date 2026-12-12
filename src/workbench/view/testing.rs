use super::*;

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"><path d="M8 2h8m-6 0v7l-7 11q-1 2 2 2h14q3 0 2-2L14 9V2M7 14h10"/></svg>"#;
pub(super) const RUN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 2v12l10-6z"/></svg>"#;
pub(super) const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="3" width="10" height="10" rx="1.5"/></svg>"#;

impl Workbench {
    pub(super) fn testing_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let body = col().flex_1().min_h_0().text_size(px(13.));
        if self.testing.items.is_empty() {
            return body
                .px(px(16.))
                .gap(px(12.))
                .child("No tests discovered. Open a project with a testing extension enabled.")
                .child(button("extensions", "Show Extensions", cx));
        }
        body.child(
            uniform_list(
                "testing-tree",
                self.testing.items.len(),
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    range.map(|ix| app.test_row(ix, cx)).collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
        .when(!self.testing.output.is_empty(), |body| {
            body.child(
                col()
                    .h(relative(0.35))
                    .border_t_1()
                    .border_color(rgb(colors.border))
                    .p(px(10.))
                    .gap(px(8.))
                    .child(label("TEST RESULTS"))
                    .child(
                        div()
                            .id("test-output")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(self.testing.output.clone()),
                    ),
            )
        })
    }

    fn test_row(&self, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let item = &self.testing.items[ix];
        let (mark, tint) = match item.state.as_str() {
            "passed" => ("✓", colors.added),
            "failed" | "errored" => ("✕", 0xe8675e),
            "running" => ("●", colors.link),
            "queued" => ("…", colors.dim),
            "skipped" => ("⊘", colors.dim),
            _ if !item.error.is_empty() => ("!", 0xe8675e),
            _ => ("○", colors.dim),
        };
        let id = item.id.clone();
        let toggle = item.expandable;
        let path = item.path.clone();
        let pos = Pos {
            line: item.line,
            character: item.column,
        };
        let title = if item.error.is_empty() {
            format!("{} — {}", item.label, item.state)
        } else {
            item.error.clone()
        };
        row()
            .id(("test", ix))
            .w_full()
            .h(px(24.))
            .pl(px(4. + item.depth as f32 * 12.))
            .pr(px(6.))
            .gap(px(4.))
            .hover(|s| s.bg(rgb(colors.hover)))
            .cursor_pointer()
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .on_click(cx.listener(move |app, _, window, cx| {
                if toggle {
                    app.test_action("toggle", Some(&id), cx);
                } else if let Some(path) = &path {
                    app.open_file(path, Some(pos), window, cx);
                }
            }))
            .child(div().w(px(14.)).flex_shrink_0().when(toggle, |s| {
                s.child(icon(
                    if item.expanded {
                        icons::CHEVRON_DOWN
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    14.,
                    colors.sidebar_text,
                ))
            }))
            .child(div().text_color(rgb(tint)).child(mark))
            .child(div().truncate().child(item.label.clone()))
            .when_some(item.description.clone(), |s, description| {
                s.child(
                    div()
                        .truncate()
                        .text_color(rgb(colors.dim))
                        .child(description),
                )
            })
            .child(spacer())
            .when_some(item.duration, |s, duration| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(format!("{duration} ms")),
                )
            })
            .when(item.runnable && !self.testing.running, |s| {
                let id = item.id.clone();
                s.child(
                    row()
                        .id(("run-test", ix))
                        .size(px(20.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(3.))
                        .hover(|s| s.bg(rgb(colors.selected)))
                        .tooltip(|w, cx| Tooltip::new("Run Test").build(w, cx))
                        .child(icon(RUN, 15., colors.added))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.test_action("run", Some(&id), cx);
                        })),
                )
            })
    }
}
