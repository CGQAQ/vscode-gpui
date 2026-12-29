use super::*;
use crate::workbench::locale::say;
use crate::workbench::view::{
    control_layer, cursor_layer, decoration_layer, file_drop, fold_tips, guide_layer, hover_card,
    lines, notebook_button, pointer, roles::Spoken, selection_layer,
};
use gpui::{AnyElement, Div, Role, Stateful, div, px, rgb};
use gpui_kit::component::{
    Sizable,
    input::{self, Editor, RopeExt},
};
use options::{Shows, Side};
use parts::row;

/// What the cells of a frame have in common.
struct Frame {
    width: f32,
    options: options::Options,
    /// By the index of their heading, and whether each is folded.
    sections: BTreeMap<usize, (std::ops::Range<usize>, bool)>,
}

fn stop_color(cx: &App) -> u32 {
    theme::named(cx, "debugIcon.stopForeground", theme::palette(cx).editor)
}

fn action(
    command: &'static str,
    handle: Option<u64>,
    label: impl Into<SharedString>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    let label = label.into();
    // Without the picture before the name.
    let name = label.trim_start_matches(|c: char| !c.is_alphanumeric());
    let button = row()
        .id((command, handle.unwrap_or(u64::MAX)))
        .named(Role::Button, name.to_owned())
        .h(px(24.))
        .px(px(7.))
        .flex_shrink_0()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.hovered(colors).text_color(rgb(colors.bright)))
        .child(div().min_w_0().truncate().child(label));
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
        let status = if self.disconnected {
            "Extension host disconnected".to_string()
        } else if self.saving.is_some() {
            say("Saving…").to_string()
        } else if selected.len() > 1 {
            format!("{} of {} selected", selected.len(), self.cells.len())
        } else {
            let count = self.cells.len();
            let unit = if count == 1 { "cell" } else { "cells" };
            format!("{}   ·   {count} {unit}", self.view_type)
        };
        let kernel = &self.kernel;
        let show_selector = !self.disconnected && width >= 430.;
        let show_variables = kernel.variables && !kernel.busy && width >= 575.;
        let show_stop = kernel.busy;
        let stop = match kernel.interruptible {
            true => "notebook.interruptExecution",
            false => "notebook.cancelExecution",
        };
        let show_save = self.is_draft() && !self.disconnected && width >= 600.;
        let mut available = if show_save { width - 86. } else { width };
        if show_selector {
            available -= 156.;
        }
        if show_variables || show_stop {
            available -= 86.;
        }
        let mut options = app.settings.notebook(self.path.as_deref(), &self.view_type);
        let interactive = self.is_interactive();
        if interactive {
            (options.between, options.in_toolbar, options.toolbar) = (false, false, true);
        }
        // Without the margins and the button for the rest.
        available -= 51.;
        let others = match options.labels {
            layout::Labels::Dynamic => app.notebook_buttons(&self.id, f32::MAX).0.len(),
            _ => 0,
        };
        let room = available - 27. * others as f32;
        let (own, taken) = self.own_buttons(&options, room);
        let left = available - taken;
        let (primary, trailing) = app.notebook_buttons(&self.id, left);
        // What has a button isn't in the menu of the others.
        let mut shown: Vec<_> = own
            .iter()
            .map(|own| cell_menu::listed(own.command))
            .collect();
        shown.extend(show_stop.then_some(stop));
        shown.extend(show_variables.then_some("notebook.openVariablesView"));
        shown.extend(show_selector.then_some("notebook.selectKernel"));
        let has_more = !interactive || app.has_more_tools(&self.id, left);
        let offset = primary.len();
        let by_key = |id: &str, button, cx: &App| {
            app.in_header_as(format!("notebook-{}-{id}", self.view), button, cx)
        };
        let extra = |i: usize, button: menus::NotebookButton, cx: &mut Context<Workbench>| {
            let id = format!("notebook-{}-{}", self.view, button.label);
            match button.enabled {
                true => app.in_header_as(id, notebook_button(i, button, cx), cx),
                false => app.resting(id, notebook_button(i, button, cx), cx),
            }
        };
        let own_action = |command: &'static str, label: &str, cx: &mut Context<Workbench>| {
            by_key(command, action(command, None, label.to_owned(), cx), cx)
        };
        let toolbar = app.tool_row(
            format!("notebook-tools-{}", self.view),
            "Notebook",
            cx,
            |cx| {
                row()
                    .flex_shrink_0()
                    .h(px(36.))
                    .px(px(12.))
                    .gap(px(4.))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .children(own.into_iter().map(|own| match own.enabled {
                        true => by_key(own.command, layout::button(own, cx), cx),
                        false => {
                            let id = format!("notebook-{}-{}", self.view, own.command);
                            app.resting(id, layout::button(own, cx), cx)
                        }
                    }))
                    .children(
                        primary
                            .into_iter()
                            .enumerate()
                            .map(|(i, button)| extra(i, button, cx)),
                    )
                    .when(has_more, |row| {
                        let more = cell_menu::more_of_toolbar(app, shown, left, cx);
                        row.child(by_key("more", more, cx))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child(status),
                    )
                    .when(show_save, |row| {
                        row.child(own_action("saveNotebookAs", "Save As…", cx))
                    })
                    .when(show_stop, |row| {
                        let stop = own_action(stop, "■  Stop", cx);
                        row.child(stop.text_color(rgb(stop_color(cx))))
                    })
                    .when(show_variables, |row| {
                        row.child(own_action("notebook.openVariablesView", "Variables", cx))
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
                        row.child(own_action("notebook.selectKernel", label, cx).max_w(px(152.)))
                    })
                    .children(
                        trailing
                            .into_iter()
                            .enumerate()
                            .map(|(i, button)| extra(offset + i, button, cx)),
                    )
            },
        );
        let toolbar = toolbar.when(!interactive, |bar| {
            bar.on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.table_menu_at("NotebookToolbarContext", event.position, w, cx);
                }),
            )
        });
        let view = self.view.clone();
        let frame = Frame {
            width,
            options,
            sections: self.all_sections(),
        };
        let draw = move |book: &Self, app: &Workbench, cells: &[usize], cx: &mut Context<_>| {
            book.cells_at(app, &frame, cells, cx)
        };
        let sheet = self.sheet(draw, cx);
        let headings = self.headings_view(options.indents_headings, cx);
        let all_keys = parts::Keys {
            app,
            view: &self.view,
        };
        let list = div()
            .id(SharedString::from(self.view.clone()))
            .track_scroll(self.scroll.handle())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(page::SIDE))
            .py(px(page::END))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|app, _, w, cx| app.touch_list(w, cx)),
            )
            .when(self.cells.is_empty() && !interactive, |list| {
                list.child(
                    div()
                        .py(px(20.))
                        .text_color(rgb(colors.dim))
                        .child("Add a code or Markdown cell to start this notebook."),
                )
                .child(parts::gap(None, &options, Some(all_keys), cx))
            })
            .child(sheet);
        let cell = self.cells.get(self.selection.focus);
        let has_outputs = cell.is_some_and(|cell| cell.has_output() && !cell.look.output);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .text_size(px(13.))
            .key_context("Notebook")
            .capture_key_down(cx.listener({
                let view = self.view.clone();
                move |app, event: &gpui::KeyDownEvent, w, cx| {
                    if matches!(&*event.keystroke.key, "enter" | "space") {
                        app.lead_with(&view, w, cx);
                    }
                }
            }))
            .when(options.toolbar, |page| page.child(toolbar))
            .on_action(cx.listener(Workbench::notebook_key))
            .on_action(cx.listener(Workbench::filter_find))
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
                    .id("notebook-list")
                    .rows("Notebook", self.cells.len())
                    .reads(self.current_cell(cx))
                    .key_context("NotebookList")
                    .track_focus(list)
                    .on_action(cx.listener(move |app, _: &input::Undo, w, cx| undo(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Redo, w, cx| redo(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Copy, w, cx| copy(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Cut, w, cx| cut(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::Paste, w, cx| paste(app, w, cx)))
                    .on_action(cx.listener(move |app, _: &input::SelectAll, w, cx| all(app, w, cx)))
            }))
            // The keyboard stays while a cell that runs has no output yet.
            .when_some(
                self.outputs.as_ref().filter(|_| !has_outputs),
                |page, outputs| {
                    let place = div().key_context("NotebookOutput");
                    page.child(place.track_focus(outputs))
                },
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .children(headings)
                    .child(list)
                    .children(app.find_box(self, width, cx)),
            )
            .children(self.prompt_box(app, &options, cx))
            .on_children_prepainted(cx.processor(
                move |app, _: Vec<gpui::Bounds<gpui::Pixels>>, w, cx| {
                    app.sync_notebook_viewport(&view);
                    app.sync_cells(&view, w, cx);
                    app.sync_selected_outputs(&view, w, cx);
                    app.settle_place(&view, w, cx);
                    app.sync_headings(&view, w, cx);
                    app.sync_run_times(&view, cx);
                    app.show_reached(&view, w, cx);
                },
            ))
    }

    /// Some cells of the page.
    fn cells_at(
        &self,
        app: &Workbench,
        frame: &Frame,
        cells: &[usize],
        cx: &mut Context<Workbench>,
    ) -> Vec<AnyElement> {
        let Frame {
            width,
            options,
            sections,
        } = frame;
        let (width, kernel, interactive) = (*width, &self.kernel, self.is_interactive());
        let colors = crate::theme::palette(cx);
        let selected = self.selection.indices();
        let running = selected.iter().any(|&index| self.cells[index].running);
        let cell_buttons = app.notebook_cell_buttons(&self.id, width);
        let mut cell_tools = cell_menu::Tools::new(app, self, options);
        let visibility = app
            .settings
            .at(self.path.as_deref(), "notebook.showCellStatusBar", "")
            .as_str();
        let find = self.finder();
        let searched = crate::theme::ink(
            cx,
            "editor.findRangeHighlightBackground",
            0x3a3d4166,
            0xb4b4b44d,
        );
        let pointed = crate::theme::ink(
            cx,
            "notebook.symbolHighlightBackground",
            0xffffff0b,
            0xfdff0033,
        );
        let all_keys = parts::Keys {
            app,
            view: &self.view,
        };
        let mut drawn = Vec::with_capacity(cells.len());
        for &ix in cells {
            let cell = &self.cells[ix];
            let included = selected.contains(&ix);
            let multiple = included && selected.len() > 1;
            let color = if included {
                colors.accent
            } else {
                colors.border
            };
            let stop = if multiple { running } else { cell.running };
            let handle = cell.handle;
            // Outputs don't follow the settings for the texts of cells.
            let path = self.path.as_deref();
            let metrics = app.metrics(path, &cell.language);
            let printed = app.settings.output_font(metrics, cx);
            let markup = app.settings.markup_font(metrics, cx);
            let caption = if cell.markup {
                "Markdown"
            } else {
                &cell.language
            };
            let bulb = app.language_bulb(self, ix, cx);
            let section = sections.get(&ix).cloned();
            let focused = ix == self.selection.focus;
            let keys = focused.then_some(all_keys);
            let list_focus = self.list.as_ref().filter(|_| focused);
            let bar = app.row_buttons(format!("notebook-cell-{}", self.view), list_focus, &handle);
            let group = SharedString::from(format!("cell-{handle}"));
            let mut heading = row()
                .id(("cell-heading", handle))
                .cursor_pointer()
                .hover(|s| s.hovered(colors));
            if options.drags && !self.disconnected {
                heading = self.draggable(heading, ix);
            }
            let shown =
                options.cell_tools != Side::Hidden && (focused || options.tools != Shows::Never);
            // In the order that they have in the row.
            let arrow = section.as_ref().map(|(_, folded)| *folded);
            let arrow = arrow.filter(|_| options.arrows != Shows::Never);
            let arrow = arrow.map(|folded| {
                let hides = options.arrows == Shows::Hover && !folded && !focused;
                let arrow = app.beside_text("fold", parts::arrow(handle, folded, cx), cx);
                arrow.when(hides, |arrow| {
                    let group = group.clone();
                    arrow.invisible().group_hover(group, |s| s.visible())
                })
            });
            let adds_runs = !cell.markup
                && (app.cell_run_menu(&self.id, (ix, handle), NativeMenu::new())).is_some();
            let runs = !cell.markup && !kernel.busy && !interactive;
            let run = runs.then(|| {
                let label = match (multiple, stop) {
                    (true, true) => "■  Stop Selected",
                    (true, false) => "▶  Run Selected",
                    (false, true) => "■  Stop",
                    (false, false) => "▶  Run",
                };
                let button = action("runCell", Some(handle), label, cx);
                let button = button.text_color(rgb(match stop {
                    true => stop_color(cx),
                    false => theme::named(cx, "debugIcon.startForeground", colors.editor),
                }));
                app.beside_text("run", button, cx)
            });
            let run_menu = options.run_menu && self.can_run();
            let run_more = (runs && (run_menu || adds_runs)).then(|| {
                let cell = (ix, handle);
                let button = parts::run_arrow(&self.id, cell, run_menu, cx);
                app.beside_text("run-more", button, cx)
            });
            let own_tools = if !shown || width < 500. || interactive {
                vec![]
            } else {
                cell_tools.draw(cell, section.is_some(), cx)
            };
            let mut buttons =
                row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .children(own_tools)
                    .when(shown, |row| {
                        row.children(cell_buttons.row(ix, handle).into_iter().enumerate().map(
                            |(i, button)| {
                                let (id, enabled) = (button.label.clone(), button.enabled);
                                let button = notebook_button(i, button, cx);
                                match enabled {
                                    true => app.beside_text(id, button, cx),
                                    false => button,
                                }
                            },
                        ))
                        .when(!interactive || cell_buttons.has_more(ix, handle), |row| {
                            let button = cell_menu::more_of_cell(app, handle, width, cx);
                            row.child(app.beside_text("more", button, cx))
                        })
                        .child({
                            let label = match multiple {
                                true => "Delete Selected",
                                false => "Delete",
                            };
                            let button = action("deleteCell", Some(handle), label, cx);
                            app.beside_text("delete", button, cx)
                        })
                    });
            if !focused {
                let buttons_there = buttons.invisible();
                buttons = buttons_there.group_hover(group.clone(), |s| s.visible());
            }
            let mut left = None;
            if options.cell_tools == Side::Left {
                left = Some(std::mem::replace(&mut buttons, row()));
            }
            let tools = parts::selects(heading, handle, cx)
                .text_size(px(12.))
                .h(px(31.))
                .gap(px(6.))
                .text_color(rgb(colors.dim))
                .children(arrow)
                .children(cell.count(kernel).map(|count| {
                    div()
                        .when(focused, |d| d.text_color(rgb(colors.bright)))
                        .child(count)
                }))
                .children(run)
                .children(run_more)
                .children(timing::view(cell, options, cx))
                .children(left)
                .child(div().flex_1())
                .children(bulb)
                .child(div().min_w_0().truncate().child(caption.to_owned()))
                .child(buttons);
            // A button gives the other keys back to the list.
            let tools = div()
                .key_context("NotebookList")
                .child(bar.close(tools, cx));
            let shows_text = cell.shows_text();
            let typing = self.in_text && !self.asks() && ix == self.selection.focus;
            let border = if typing { colors.accent } else { colors.border };
            let text_box = shows_text.then(|| self.text_box(app, cell, options, border, cx));
            let text_box = match text_box {
                Some(text) => text.into_any_element(),
                None if cell.look.input => parts::collapsed_text(cell, keys, cx).into_any_element(),
                None => {
                    let view = markup.clone().style(parts::markdown(cell, find, cx));
                    parts::selects(div().id(("formatted", handle)), handle, cx)
                        .px(px(11.))
                        .py(px(4.))
                        .child(view)
                        .into_any_element()
                }
            };
            let count = section.filter(|(_, folded)| *folded);
            let count = count.map(|(section, _)| section.len() - 1);
            // More space at the left of code than of Markdown.
            let margin = match options.compact || cell.markup {
                true => 0.,
                false => 16.,
            };
            let output = cell.has_output().then(|| {
                if cell.look.output {
                    return parts::collapsed_output(handle, keys, cx).into_any_element();
                }
                let face = outputs::Face {
                    options,
                    printed: &printed,
                    markup: &markup,
                    find,
                    all: (self.all_outputs == Some(handle)).then(|| rgb(colors.selection).into()),
                    // Without the space around the list and the frames.
                    width: width - 56. - margin,
                    keys,
                };
                let area = outputs::area(cell, &face, cx);
                let area = area.border_1().border_color(gpui::transparent_black());
                let keyboard = self.outputs.as_ref().filter(|_| focused);
                area.when_some(keyboard, |area, keyboard| {
                    area.track_focus(keyboard)
                        .focus(|s| s.border_color(rgb(colors.accent)))
                        .on_key_down(cx.listener(Workbench::scroll_outputs))
                })
                .into_any_element()
            });
            let frame = div()
                .ml(px(margin))
                .map(|frame| match options.framed {
                    // Both are equally wide.
                    true => frame
                        .border_1()
                        .rounded(px(4.))
                        .px(px(6.))
                        .pb(px(6.))
                        .when(included, |frame| frame.border_color(rgb(color)))
                        .when(!included, |frame| {
                            frame.border_color(gpui::transparent_black())
                        }),
                    false => frame.border_l_2().border_color(rgb(color)).pl(px(12.)),
                })
                .when(
                    find.is_some_and(|find| find.has_in_scope(handle)),
                    |frame| frame.bg(gpui::rgba(searched)),
                )
                .when(self.outline.pointed == Some(handle), |frame| {
                    frame.bg(gpui::rgba(pointed))
                })
                .child(tools)
                .child(text_box)
                .when_some(
                    cell.status
                        .as_deref()
                        .filter(|bar| shows_text && bar.visible(visibility, ix, cell)),
                    |row, bar| row.child(bar.render(app, width, keys, cx)),
                )
                .children(output)
                .children(app.cell_comments(&cell.doc, cx));
            let cell = div()
                .id(("cell", handle))
                .w_full()
                .group(group)
                .relative()
                .child(frame)
                .when_some(count, |cell, count| {
                    cell.child(parts::folded(handle, count, keys, cx))
                })
                // Tab goes to the buttons of the cell first.
                .when(ix == 0, |cell| {
                    let top = parts::gap(None, options, keys, cx);
                    cell.child(top.absolute().top(px(-13.)))
                })
                .child(parts::gap(Some(handle), options, keys, cx))
                .children(self.drop_areas(ix, options, cx));
            drawn.push(cell.into_any_element());
        }
        drawn
    }

    /// The editor of a cell with everything that is drawn below and above it.
    pub(super) fn text_box(
        &self,
        app: &Workbench,
        cell: &Cell,
        options: &options::Options,
        border: u32,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = crate::theme::palette(cx);
        let find = self.find.as_deref();
        let follows = self.follows_cursors(cell.handle);
        let path = cell.doc.place();
        let metrics = app.metrics(path, &cell.language);
        let least = if self.is_interactive() { 1 } else { 2 };
        let lines = cell.editor.read(cx).text().lines_len() + app.spacer_rows(&cell.editor);
        let numbers = cell.line_numbers(options);
        let look = app.settings.lines(path, &cell.language, false);
        let look = look.in_cell(numbers, self.can_fold(cell));
        let lane = app.has_lane(&cell.doc);
        let has_column = numbers != document::LineNumbers::Off || look.folding || lane;
        let cursor = app.cursor_shape(path, &cell.language, Some(cell.doc.cursor_style));
        let cursor = cursor.at_rest(cell.editor.read(cx));
        let letters = app.letters(path, &cell.language, cx);
        let space = app.settings.space(path, &cell.language);
        let space = space.wrapping(cell.doc.wraps).in_cell();
        let known = (&space, metrics.height, lines);
        (cell.extent).measure(&cell.editor, known, &app.motion, cx);
        let rows = cell.extent.rows(lines, least);
        let letter = letters.column(cx);
        let wrap_column = space
            .column
            .map(|column| word_wrap::column::width(cell.editor.read(cx), column, letter));
        let tab_size = cell.doc.indent.tab_size;
        let mouse = app.settings.mouse(path, &cell.language, tab_size);
        let text = pointer::Text {
            owner: cx.weak_entity(),
            brackets: app.brackets.of(cell.editor.entity_id()).cloned(),
            has_link: {
                let (owner, target) = (cx.weak_entity(), cell.editor.entity_id());
                std::rc::Rc::new(move |at, cx| {
                    owner
                        .upgrade()
                        .is_some_and(|app| app.read(cx).has_link(target, at))
                })
            },
        };
        let drawn = app.decorations.drawn(cell.editor.entity_id(), cx);
        let has_icons = drawn.as_ref().is_some_and(decorations::Drawn::has_icons);
        let icons = match has_icons {
            true if lane => {
                let text = cell.editor.read(cx).text();
                app.lane_beside(drawn.as_ref(), &[], text, cell.doc.source())
            }
            true => decorations::Icons::Beside,
            false => decorations::Icons::Hidden,
        };
        let points = lane.then(|| app.point_marks_layer(&cell.editor, &letters, look, icons, cx));
        let keys = pointer::keys(&app.pointer, &cell.editor, div());
        let keys = app.keys_of(&cell.editor, cx).all(keys);
        let pressed = cell.editor.clone();
        let (owner, target) = (cx.weak_entity(), cell.editor.entity_id());
        let inside = clipboard::actions(
            keys,
            cx.weak_entity(),
            &cell.editor,
            &app.pointer,
            app.clipboard(path, &cell.language, tab_size),
        )
        .capture_any_mouse_down(cx.listener(move |app, event, w, cx| {
            app.cell_mouse_down(&pressed, event, w, cx);
        }))
        .map(|area| file_drop::on_text(area, &cell.editor, cx))
        .relative()
        .size_full()
        .children(wrap_column.map(|_| word_wrap::column::beside(&cell.editor, space.bar_width())))
        .when(icons == decorations::Icons::Beside, |area| {
            area.pl(px(metrics.height * decoration_layer::COLUMN))
        })
        .child(lines::under(&cell.editor, look, !cursor.is_native()))
        .child(selection_layer::layer(
            &cell.editor,
            letters.clone(),
            app.settings.selection_style(path, &cell.language),
            &app.echoes,
            selection_layer::Marked {
                hovered: app.hovers.marked(&cell.editor),
                names: app.linked_names(&cell.editor).to_vec(),
                acted: app.action_marks(&cell.editor, cx),
                found: find.and_then(|find| find.in_text(cell.handle)),
                follows,
            },
        ))
        .children(
            (drawn.clone())
                .map(|drawn| decoration_layer::under(&cell.editor, letters.clone(), drawn)),
        )
        .child(hover_card::listen(&cell.editor, cx.weak_entity()))
        .children(
            (app.control_letters.is_shown(cell.editor.entity_id()))
                .then(|| control_layer::under(&cell.editor, letters.clone())),
        )
        .child(pointer::before(&app.pointer, &cell.editor, mouse))
        .child(crate::workbench::folding::keep(
            &cell.editor,
            app.fold_source(&cell.editor, cx),
            cx,
        ))
        .child(scrolling::prepare(
            &cell.editor,
            space,
            metrics.height,
            wrap_column,
            &app.motion,
        ))
        .child(
            Editor::new(&cell.editor)
                .aria_label(self.name_of(cell))
                .readonly(self.is_past(cell))
                .context_menu(move |menu, w, cx| match owner.upgrade() {
                    Some(app) => app.read(cx).text_menu(target, w, cx).in_text(w, cx),
                    None => menu,
                })
                .appearance(false)
                .bordered(false)
                // The box around it has the space.
                .xsmall()
                .size_full()
                .when_some(wrap_column, |editor, width| editor.w(width).max_w_full())
                .font(letters.font.clone())
                .text_size(letters.size)
                .line_height(px(metrics.height))
                .when(has_column, |editor| {
                    let count = cell.editor.read(cx).text().lines_len();
                    editor.gutter_style(lines::gutter(&look, count, letters.size))
                })
                .text_color(rgb(colors.text)),
        )
        .when(has_column, |area| {
            area.child(lines::over(&cell.editor, look, letters.clone()))
        })
        .children(drawn.map(|drawn| {
            decoration_layer::over(&cell.editor, letters.clone(), look, icons, vec![], drawn)
        }))
        .child(decorations::hints::clicks(target, cx.weak_entity()))
        .child(typing::layer(&cell.editor, cx.weak_entity()))
        .child(pointer::after(&app.pointer, &cell.editor, mouse, text))
        .children(points.flatten())
        .children(fold_tips::layer(&cell.editor, look))
        .children(app.lightbulb_layer(&cell.editor, cx))
        .children(app.choices_layer(&cell.editor, cx))
        .children(app.peek_layer(&cell.editor, cx))
        .children(app.swatch_layer(&cell.editor, letters.clone(), cx))
        .children(app.point_layer(&cell.editor, cx))
        .children(
            (app.control_letters.is_shown(cell.editor.entity_id()))
                .then(|| control_layer::over(&cell.editor, letters.clone())),
        )
        .child(guide_layer::layer(
            &cell.editor,
            letters.clone(),
            app.settings
                .guides(path, &cell.language, Some(cell.doc.indent)),
            app.brackets.of(cell.editor.entity_id()).cloned(),
            None,
        ))
        .children({
            // A twin has the lenses of the text that it shows.
            let own = app.text_behind(cell.editor.entity_id());
            app.lens_layer(&cell.editor, own.unwrap_or(&cell.doc), cx)
        })
        .children(follows.then(|| cursor_layer::elsewhere(&cell.editor, cursor, &letters)))
        .children(cursor_layer::layer(
            &cell.editor,
            cursor,
            &letters,
            &app.cursor_blink,
            &app.cursor_trips,
        ));
        let inside = app.with_exception(&cell.editor, inside, cx);
        let inside = app.with_point_widget(&cell.editor, inside, cx);
        let known = (space, metrics.height, lines);
        div()
            .h(px((metrics.height * rows as f32).ceil() + 14.))
            .border_1()
            .rounded(px(4.))
            .border_color(rgb(border))
            .bg(rgb(colors.panel))
            .overflow_hidden()
            .p(px(6.))
            .child(extent::Area::new(cell, known, &app.motion, inside))
    }
}
