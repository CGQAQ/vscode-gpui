use super::*;
use crate::workbench::view::{
    control_layer, cursor_layer, lines, notebook_button, pointer, selection_layer,
};
use gpui::{Div, Stateful, div, px, rgb};
use gpui_kit::component::{
    Sizable,
    input::{self, Editor, RopeExt},
};
use options::Side;
use parts::row;
use preview::Output;

fn action(
    command: &'static str,
    handle: Option<u64>,
    label: impl Into<SharedString>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    let button = row()
        .id((command, handle.unwrap_or(u64::MAX)))
        .h(px(24.))
        .px(px(7.))
        .flex_shrink_0()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors.hover)).text_color(rgb(colors.bright)))
        .child(label.into());
    parts::runs(button, command, handle, cx)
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
        let options = app.settings.notebook(self.path.as_deref(), &self.view_type);
        let is_wide = width >= 700.;
        if is_wide && !self.cells.is_empty() {
            available -= 66.;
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
            .when(options.in_toolbar, |row| {
                row.child(action("addCode", None, "+ Code", cx))
                    .child(action("addMarkdown", None, "+ Markdown", cx))
            })
            .when(is_wide && !self.cells.is_empty() && !kernel.busy, |row| {
                row.child(action("notebook.execute", None, "Run All", cx))
            })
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
        let hidden = self.hidden();
        let mut sections = self.all_sections();
        let list = div()
            .id(SharedString::from(self.id.clone()))
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.))
            .py(px(12.))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|app, _, w, cx| app.touch_list(w, cx)),
            )
            .when(self.cells.is_empty(), |list| {
                list.child(
                    div()
                        .py(px(20.))
                        .text_color(rgb(colors.dim))
                        .child("Add a code or Markdown cell to start this notebook."),
                )
                .child(parts::gap(None, &options, cx))
            })
            .children(self.cells.iter().enumerate().map(|(ix, cell)| {
                // Positions in the list are those of the cells.
                if hidden.contains(&ix) {
                    return div().id(("cell", cell.handle));
                }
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
                let section = sections.remove(&ix);
                let heading = row()
                    .id(("cell-heading", handle))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)));
                let own_tools = if options.cell_tools == Side::Hidden || width < 500. {
                    vec![]
                } else {
                    parts::tools(cell, &options, !kernel.busy, cx)
                };
                let shown = options.cell_tools != Side::Hidden;
                let mut buttons =
                    row()
                        .gap(px(6.))
                        .flex_shrink_0()
                        .children(own_tools)
                        .when(shown, |row| {
                            row.children(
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
                            ))
                        });
                let mut left = None;
                if options.cell_tools == Side::Left {
                    left = Some(std::mem::replace(&mut buttons, row()));
                }
                let tools = parts::selects(heading, handle, cx)
                    .text_size(px(12.))
                    .h(px(31.))
                    .gap(px(6.))
                    .text_color(rgb(colors.dim))
                    .when_some(section.as_ref(), |row, (_, folded)| {
                        row.child(parts::arrow(handle, *folded, cx))
                    })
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
                        .when(options.run_menu, |row| {
                            row.child(parts::run_arrow(handle, cx))
                        })
                    })
                    .when(!cell.running && cell.success.is_some(), |row| {
                        let ok = cell.success == Some(true);
                        row.child(
                            div()
                                .text_color(rgb(if ok { colors.added } else { 0xf48771 }))
                                .child(if ok { "✓ Completed" } else { "Failed" }),
                        )
                    })
                    .children(left)
                    .child(div().flex_1())
                    .child(div().min_w_0().truncate().child(caption.to_owned()))
                    .child(buttons);
                let numbers = cell.look.has_lines(&options);
                let look = app.settings.lines(path, &cell.language, false);
                let look = look.in_cell(numbers);
                let cursor = app.cursor_shape(path, &cell.language, None);
                let letters = app.letters(path, &cell.language, cx);
                let tab_size = app.settings.tab_size(path, &cell.language).tab_size;
                let mouse = app.settings.mouse(path, &cell.language, tab_size);
                let text = pointer::Text {
                    brackets: app.brackets.of(cell.editor.entity_id()).cloned(),
                    has_link: std::rc::Rc::new(|_, _| false),
                };
                let keys = pointer::keys(&app.pointer, &cell.editor, div());
                let keys = app.keys_of(&cell.editor, cx).all(keys);
                let typing = self.in_text && ix == self.selection.focus;
                let shows_text = cell.shows_text();
                let text_box = shows_text.then(|| {
                    div()
                        .h(px(metrics.height * lines as f32 + 14.))
                        .border_1()
                        .rounded(px(4.))
                        .border_color(rgb(if typing { colors.accent } else { colors.border }))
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
                                Default::default(),
                            ))
                            .children(
                                (app.control_letters.is_shown(cell.editor.entity_id()))
                                    .then(|| control_layer::under(&cell.editor, letters.clone())),
                            )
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
                                    .when(numbers, |editor| {
                                        let count = cell.editor.read(cx).text().lines_len();
                                        editor.gutter_style(lines::gutter(
                                            &look,
                                            count,
                                            letters.size,
                                        ))
                                    })
                                    .text_color(rgb(colors.text)),
                            )
                            .when(numbers, |area| {
                                area.child(lines::over(&cell.editor, look, letters.clone()))
                            })
                            .child(typing::layer(&cell.editor, cx.weak_entity()))
                            .child(pointer::after(&app.pointer, &cell.editor, mouse, text))
                            .children(
                                (app.control_letters.is_shown(cell.editor.entity_id()))
                                    .then(|| control_layer::over(&cell.editor, letters.clone())),
                            )
                            .children(cursor_layer::layer(
                                &cell.editor,
                                cursor,
                                &letters,
                                &app.cursor_blink,
                                &app.cursor_trips,
                            )),
                        )
                });
                let text_box = match text_box {
                    Some(text) => text.into_any_element(),
                    None if cell.look.input => parts::collapsed_text(cell, cx).into_any_element(),
                    None => {
                        let view = markup.clone().style(parts::markdown(cell, cx));
                        parts::selects(div().id(("formatted", handle)), handle, cx)
                            .px(px(11.))
                            .py(px(4.))
                            .child(view)
                            .into_any_element()
                    }
                };
                let count = section.filter(|(_, folded)| *folded);
                let count = count.map(|(section, _)| section.len() - 1);
                let scrolls = cell.look.is_scrolling(&options);
                let output = cell.has_output().then(|| {
                    if cell.look.output {
                        return parts::collapsed_output(handle, cx);
                    }
                    let red = cell.success == Some(false);
                    let area = div()
                        .id(("output", handle))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |app, _, _, cx| app.touch_output(handle, cx)),
                        )
                        .px(px(11.))
                        .py(px(9.))
                        .text_color(rgb(if red { 0xf48771 } else { colors.text }))
                        .when(cell.rendered.is_empty(), |column| {
                            column.child(parts::printed(
                                &cell.output,
                                0,
                                handle,
                                &printed,
                                &options,
                                scrolls,
                                cx,
                            ))
                        })
                        .children(cell.rendered.iter().enumerate().map(|(index, part)| {
                            if let Some(browser) = cell.browsers.get(&index) {
                                return div()
                                    .w_full()
                                    .h(px(browser.height))
                                    .overflow_hidden()
                                    .child(browser.panel.element());
                            }
                            match part {
                                Output::Text(text) => parts::printed(
                                    text, index, handle, &printed, &options, scrolls, cx,
                                ),
                                Output::Markdown(text) => {
                                    markup.clone().style(div()).py(px(4.)).child(text.styled())
                                }
                                Output::Raster(raster) => {
                                    let scale =
                                        (720. / raster.width).min(280. / raster.height).min(1.);
                                    div().py(px(4.)).child(
                                        gpui::img(raster.image.clone())
                                            .w(px(raster.width * scale))
                                            .max_w_full()
                                            .h(px(raster.height * scale))
                                            .object_fit(gpui::ObjectFit::Contain),
                                    )
                                }
                            }
                        }));
                    // Pages of renderers have a size of their own.
                    let most = if cell.browsers.is_empty() {
                        scrolls.then_some(printed.line * options.text_lines as f32 + 18.)
                    } else {
                        Some(300.)
                    };
                    area.when_some(most, |area, most| area.max_h(px(most)).overflow_y_scroll())
                });
                let frame = div()
                    .border_l_2()
                    .border_color(rgb(color))
                    .pl(px(12.))
                    .child(tools)
                    .child(text_box)
                    .when_some(
                        cell.status
                            .as_deref()
                            .filter(|bar| shows_text && bar.visible(visibility, ix, cell)),
                        |row, bar| row.child(bar.render(app, width, cx)),
                    )
                    .children(output);
                div()
                    .id(("cell", handle))
                    .relative()
                    .when(ix == 0, |cell| {
                        let top = parts::gap(None, &options, cx);
                        cell.child(top.absolute().top(px(-13.)))
                    })
                    .child(frame)
                    .when_some(count, |cell, count| {
                        cell.child(parts::folded(handle, count, cx))
                    })
                    .child(parts::gap(Some(handle), &options, cx))
            }));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .text_size(px(13.))
            .key_context("Notebook")
            .on_action(cx.listener(Workbench::notebook_key))
            .children(self.list.as_ref().map(|list| {
                let run = |id| {
                    move |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
                        app.notebook_command(id, w, cx);
                    }
                };
                let (undo, redo) = (run("undo"), run("redo"));
                let (copy, cut) = (run("notebook.cell.copy"), run("notebook.cell.cut"));
                let (paste, all) = (run("notebook.cell.paste"), run(keys::ALL));
                div()
                    .key_context("NotebookList")
                    .track_focus(list)
                    .on_action(cx.listener(move |app, _: &input::Undo, w, cx| undo(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Redo, w, cx| redo(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Copy, w, cx| copy(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Cut, w, cx| cut(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Paste, w, cx| paste(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::SelectAll, w, cx| all(app, w, cx)))
            }))
            .when(options.toolbar, |page| page.child(toolbar))
            .child(list)
            .on_children_prepainted(cx.processor(
                move |app, _: Vec<gpui::Bounds<gpui::Pixels>>, w, cx| {
                    app.sync_notebook_viewport(&notebook);
                    app.sync_cells(&notebook, w, cx);
                },
            ))
    }
}
