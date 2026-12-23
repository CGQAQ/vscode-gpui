use super::*;
use crate::workbench::view::{cursor_layer, lines, notebook_button, pointer, selection_layer};
use gpui::{Div, Stateful, div, px, rgb};
use gpui_kit::component::{
    Sizable,
    input::{self, Editor, RopeExt},
};
use preview::Output;

fn row() -> Div {
    div().flex().items_center()
}

fn action(
    command: &'static str,
    handle: Option<u64>,
    label: impl Into<SharedString>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    row()
        .id((command, handle.unwrap_or(u64::MAX)))
        .h(px(24.))
        .px(px(7.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors.hover)).text_color(rgb(colors.bright)))
        .child(label.into())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            let index = if let Some(handle) = handle {
                let Some(Tab::Notebook(book)) = this.tabs.get(this.active) else {
                    return;
                };
                let Some(ix) = book.cells.iter().position(|cell| cell.handle == handle) else {
                    return;
                };
                Some(ix)
            } else {
                None
            };
            this.cell_action(command, index, window, cx);
        }))
}

impl Notebook {
    pub(in crate::workbench) fn render(
        &self,
        app: &Workbench,
        width: f32,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = crate::theme::palette(cx);
        let selected = self.selection.indices();
        let running = selected.iter().any(|&index| self.cells[index].running);
        let status = if self.disconnected {
            "Extension host disconnected".to_string()
        } else if self.saving.is_some() {
            "Saving…".to_string()
        } else if selected.len() > 1 {
            format!("{} of {} selected", selected.len(), self.cells.len())
        } else {
            format!("{}   ·   {} cells", self.view_type, self.cells.len())
        };
        let kernel = &self.kernel;
        let show_selector = !self.disconnected && width >= 430.;
        let show_variables = kernel.variables && !kernel.busy && width >= 575.;
        let show_stop = kernel.busy && kernel.interruptible;
        let show_save = self.path.is_none() && !self.disconnected && width >= 600.;
        let mut available = if show_save { width - 86. } else { width };
        if show_selector {
            available -= 156.;
        }
        if show_variables || show_stop {
            available -= 86.;
        }
        let (primary, trailing) = app.notebook_buttons(&self.id, available);
        let offset = primary.len();
        let toolbar = row()
            .flex_shrink_0()
            .h(px(36.))
            .px(px(12.))
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(action("addCode", None, "+ Code", cx))
            .child(action("addMarkdown", None, "+ Markdown", cx))
            .when(self.cells.len() > 1, |row| {
                row.child(action("selectAllCells", None, "Select All", cx))
            })
            .children(
                primary
                    .into_iter()
                    .enumerate()
                    .map(|(i, button)| notebook_button(i, button, cx)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(colors.dim))
                    .child(status),
            )
            .when(show_save, |row| {
                row.child(action("saveNotebookAs", None, "Save As…", cx))
            })
            .when(show_stop, |row| {
                row.child(
                    action("notebook.interruptExecution", None, "■  Stop", cx)
                        .text_color(rgb(0xf48771)),
                )
            })
            .when(show_variables, |row| {
                row.child(action("notebook.openVariablesView", None, "Variables", cx))
            })
            .when(show_selector, |row| {
                let label = if kernel.started {
                    "Running…"
                } else if kernel.busy {
                    "Pending…"
                } else if kernel.detecting {
                    "Detecting Kernels…"
                } else {
                    kernel.label.as_deref().unwrap_or("Select Kernel")
                };
                row.child(
                    action("notebook.selectKernel", None, label.to_owned(), cx)
                        .max_w(px(152.))
                        .truncate(),
                )
            })
            .children(
                trailing
                    .into_iter()
                    .enumerate()
                    .map(|(i, button)| notebook_button(offset + i, button, cx)),
            );
        let cell_buttons = app.notebook_cell_buttons(&self.id, width);
        let visibility = app
            .settings
            .at(self.path.as_deref(), "notebook.showCellStatusBar", "")
            .as_str();
        let notebook = self.id.clone();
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
                let included = selected.contains(&ix);
                let multiple = included && selected.len() > 1;
                let color = if included {
                    colors.accent
                } else {
                    colors.border
                };
                let stop = if multiple { running } else { cell.running };
                let handle = cell.handle;
                let path = self.path.as_deref();
                let metrics = app.metrics(path, &cell.language);
                let printed = app.settings.output_font(metrics, cx);
                let markup = app.settings.markup_font(metrics, cx);
                let lines = cell.editor.read(cx).text().lines_len().clamp(2, 18);
                let caption = if cell.markup {
                    "Markdown"
                } else {
                    &cell.language
                };
                let tools = row()
                    .id(("cell-heading", handle))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .on_click(
                        cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                            let modifiers = event.modifiers();
                            app.select_cell_header(
                                handle,
                                modifiers.shift,
                                modifiers.secondary(cx),
                                window,
                                cx,
                            );
                        }),
                    )
                    .text_size(px(12.))
                    .h(px(31.))
                    .gap(px(6.))
                    .text_color(rgb(colors.dim))
                    .child(
                        div()
                            .when(ix == self.selection.focus, |d| {
                                d.text_color(rgb(colors.bright))
                            })
                            .child(format!("[{}]", ix + 1)),
                    )
                    .when(!cell.markup && !kernel.busy, |row| {
                        row.child(
                            action(
                                "runCell",
                                Some(handle),
                                match (multiple, stop) {
                                    (true, true) => "■  Stop Selected",
                                    (true, false) => "▶  Run Selected",
                                    (false, true) => "■  Stop",
                                    (false, false) => "▶  Run",
                                },
                                cx,
                            )
                            .text_color(rgb(if stop {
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
                    .child(div().min_w_0().truncate().child(caption.to_owned()))
                    .children(
                        cell_buttons
                            .row(ix, handle)
                            .into_iter()
                            .enumerate()
                            .map(|(i, button)| notebook_button(i, button, cx)),
                    )
                    .child(action(
                        "deleteCell",
                        Some(handle),
                        if multiple {
                            "Delete Selected"
                        } else {
                            "Delete"
                        },
                        cx,
                    ));
                let look = app.settings.lines(path, &cell.language, false).in_cell();
                let cursor = app.cursor_shape(path, &cell.language, None);
                let letters = app.letters(path, &cell.language, cx);
                let mouse = app.settings.mouse(path, &cell.language);
                let tab_size = app.settings.tab_size(path, &cell.language).tab_size;
                let text = pointer::Text {
                    brackets: app.brackets.of(cell.editor.entity_id()).cloned(),
                    has_link: std::rc::Rc::new(|_, _| false),
                };
                let keys = pointer::keys(&app.pointer, &cell.editor, div())
                    .capture_action({
                        let enter = app.editor_key_handler(&cell.editor, Workbench::enter, cx);
                        move |key: &input::Enter, w, cx| {
                            if key.secondary {
                                cx.propagate();
                            } else {
                                enter(key, w, cx);
                            }
                        }
                    })
                    .capture_action(app.editor_key_handler::<input::IndentInline>(
                        &cell.editor,
                        Workbench::tab,
                        cx,
                    ))
                    .capture_action(app.editor_key_handler::<input::Backspace>(
                        &cell.editor,
                        Workbench::backspace,
                        cx,
                    ))
                    .capture_action(app.editor_key_handler::<input::Undo>(
                        &cell.editor,
                        Workbench::replays,
                        cx,
                    ))
                    .capture_action(app.editor_key_handler::<input::Redo>(
                        &cell.editor,
                        Workbench::replays,
                        cx,
                    ));
                div()
                    .id(("cell", cell.handle))
                    .mb(px(14.))
                    .border_l_2()
                    .border_color(rgb(color))
                    .pl(px(12.))
                    .child(tools)
                    .child(
                        div()
                            .h(px(metrics.height * lines as f32 + 14.))
                            .border_1()
                            .rounded(px(4.))
                            .border_color(rgb(color))
                            .bg(rgb(colors.panel))
                            .overflow_hidden()
                            .p(px(6.))
                            .child(
                                clipboard::actions(
                                    keys,
                                    &cell.editor,
                                    &app.pointer,
                                    app.clipboard(path, &cell.language, tab_size),
                                )
                                .relative()
                                .size_full()
                                .child(lines::under(&cell.editor, look, !cursor.is_native()))
                                .child(selection_layer::layer(
                                    &cell.editor,
                                    letters.clone(),
                                    app.settings.selection_style(path, &cell.language),
                                    &app.echoes,
                                ))
                                .child(pointer::before(&app.pointer, &cell.editor, mouse))
                                .child(
                                    Editor::new(&cell.editor)
                                        .appearance(false)
                                        .bordered(false)
                                        // The box around it has the space.
                                        .xsmall()
                                        .size_full()
                                        .font(letters.font.clone())
                                        .text_size(letters.size)
                                        .line_height(px(metrics.height))
                                        .text_color(rgb(colors.text)),
                                )
                                .child(typing::layer(&cell.editor, cx.weak_entity()))
                                .child(pointer::after(&app.pointer, &cell.editor, mouse, text))
                                .children(cursor_layer::layer(
                                    &cell.editor,
                                    cursor,
                                    &letters,
                                    &app.cursor_blink,
                                    &app.cursor_trips,
                                )),
                            ),
                    )
                    .when_some(
                        cell.status
                            .as_deref()
                            .filter(|bar| bar.visible(visibility, ix, cell)),
                        |row, bar| row.child(bar.render(app, width, cx)),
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
                                    .text_color(rgb(if cell.success == Some(false) {
                                        0xf48771
                                    } else {
                                        colors.text
                                    }))
                                    .when(cell.rendered.is_empty(), |column| {
                                        let text = SharedString::from(cell.output.clone());
                                        column.child(printed.clone().style(div()).child(text))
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
                                                Output::Text(text) => {
                                                    printed.clone().style(div()).child(text.clone())
                                                }
                                                Output::Markdown(text) => markup
                                                    .clone()
                                                    .style(div())
                                                    .py(px(4.))
                                                    .child(text.styled()),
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
            .capture_action(cx.listener(|app, action: &input::Enter, window, cx| {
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
            .on_children_prepainted(cx.processor(
                move |app, _: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    app.sync_notebook_viewport(&notebook);
                },
            ))
    }
}
