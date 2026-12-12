use super::*;
use gpui::{Div, Stateful, div, px, rgb};
use gpui_kit::component::input::{Editor, Enter, RopeExt};
use preview::Output;

fn plain(text: SharedString) -> Div {
    div()
        .font_family(if cfg!(target_os = "macos") {
            "Menlo"
        } else {
            "monospace"
        })
        .child(text)
}

fn row() -> Div {
    div().flex().items_center()
}

fn action(
    command: &'static str,
    index: Option<usize>,
    label: &'static str,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    row()
        .id((command, index.unwrap_or(usize::MAX)))
        .h(px(24.))
        .px(px(7.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors.hover)).text_color(rgb(colors.bright)))
        .child(label)
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.cell_action(command, index, window, cx);
        }))
}

impl Notebook {
    pub(in crate::workbench) fn render(&self, cx: &mut Context<Workbench>) -> Div {
        let colors = crate::theme::palette(cx);
        let status = if self.disconnected {
            "Extension host disconnected".to_string()
        } else if self.saving.is_some() {
            "Saving…".to_string()
        } else {
            format!("{}   ·   {} cells", self.view_type, self.cells.len())
        };
        let toolbar = row()
            .flex_shrink_0()
            .h(px(36.))
            .px(px(12.))
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(action("addCode", None, "+ Code", cx))
            .child(action("addMarkdown", None, "+ Markdown", cx))
            .child(div().flex_1())
            .child(div().truncate().text_color(rgb(colors.dim)).child(status));
        let list = div()
            .id(SharedString::from(self.id.clone()))
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.))
            .py(px(12.))
            .when(self.cells.is_empty(), |list| {
                list.child(
                    div()
                        .py(px(20.))
                        .text_color(rgb(colors.dim))
                        .child("Add a code or Markdown cell to start this notebook."),
                )
            })
            .children(self.cells.iter().enumerate().map(|(ix, cell)| {
                let active = self.selected == ix;
                let color = if active { colors.accent } else { colors.border };
                let lines = cell.editor.read(cx).text().lines_len().clamp(2, 18);
                let caption = if cell.markup {
                    "Markdown"
                } else {
                    &cell.language
                };
                let tools = row()
                    .text_size(px(12.))
                    .h(px(31.))
                    .gap(px(6.))
                    .text_color(rgb(colors.dim))
                    .child(format!("[{}]", ix + 1))
                    .when(!cell.markup, |row| {
                        row.child(
                            action(
                                "runCell",
                                Some(ix),
                                if cell.running {
                                    "■  Stop"
                                } else {
                                    "▶  Run"
                                },
                                cx,
                            )
                            .text_color(rgb(if cell.running {
                                0xf48771
                            } else {
                                colors.added
                            })),
                        )
                    })
                    .when(!cell.running && cell.success.is_some(), |row| {
                        let ok = cell.success == Some(true);
                        row.child(
                            div()
                                .text_color(rgb(if ok { colors.added } else { 0xf48771 }))
                                .child(if ok { "✓ Completed" } else { "Failed" }),
                        )
                    })
                    .child(div().flex_1())
                    .child(div().truncate().child(caption.to_owned()))
                    .child(action("deleteCell", Some(ix), "Delete", cx));
                div()
                    .id(("cell", cell.handle))
                    .mb(px(14.))
                    .border_l_2()
                    .border_color(rgb(color))
                    .pl(px(12.))
                    .child(tools)
                    .child(
                        div()
                            .h(px(20. * lines as f32 + 14.))
                            .border_1()
                            .rounded(px(4.))
                            .border_color(rgb(color))
                            .bg(rgb(colors.panel))
                            .overflow_hidden()
                            .p(px(6.))
                            .child(
                                Editor::new(&cell.editor)
                                    .appearance(false)
                                    .bordered(false)
                                    .size_full()
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .text_color(rgb(colors.text)),
                            ),
                    )
                    .when(
                        !cell.output.is_empty() || !cell.rendered.is_empty(),
                        |row| {
                            row.child(
                                div()
                                    .id(("output", cell.handle))
                                    .max_h(px(300.))
                                    .overflow_y_scroll()
                                    .px(px(11.))
                                    .py(px(9.))
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .text_color(rgb(if cell.success == Some(false) {
                                        0xf48771
                                    } else {
                                        colors.text
                                    }))
                                    .when(cell.rendered.is_empty(), |column| {
                                        column.child(plain(cell.output.clone().into()))
                                    })
                                    .children(cell.rendered.iter().enumerate().map(
                                        |(index, part)| {
                                            if let Some(browser) = cell.browsers.get(&index) {
                                                return div()
                                                    .w_full()
                                                    .h(px(browser.height))
                                                    .overflow_hidden()
                                                    .child(browser.panel.element());
                                            }
                                            match part {
                                                Output::Text(text) => plain(text.clone()),
                                                Output::Markdown(text) => {
                                                    div().py(px(4.)).child(text.styled())
                                                }
                                                Output::Raster(raster) => {
                                                    let scale = (720. / raster.width)
                                                        .min(280. / raster.height)
                                                        .min(1.);
                                                    div().py(px(4.)).child(
                                                        gpui::img(raster.image.clone())
                                                            .w(px(raster.width * scale))
                                                            .max_w_full()
                                                            .h(px(raster.height * scale))
                                                            .object_fit(gpui::ObjectFit::Contain),
                                                    )
                                                }
                                            }
                                        },
                                    )),
                            )
                        },
                    )
            }));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .text_size(px(13.))
            .capture_action(cx.listener(|app, action: &Enter, window, cx| {
                if action.shift {
                    cx.stop_propagation();
                    window.prevent_default();
                    app.cell_action("runCell", None, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(toolbar)
            .child(list)
    }
}
