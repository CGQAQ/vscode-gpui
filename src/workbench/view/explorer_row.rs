//! One line of the Explorer tree. A row can join a chain of folders, and a
//! file can hold other files.
use super::{find_row::marked, *};
use crate::workbench::list_commands::List;

impl Workbench {
    /// How a click changes what is selected.
    fn picks(&self, event: &gpui::ClickEvent, cx: &gpui::App) -> (bool, bool) {
        let mods = event.modifiers();
        (self.click_adds(mods, cx), mods.shift)
    }

    /// What a row says, with the folders that it joins.
    pub(super) fn explorer_name(&self, entry: &workspace::tree::Entry) -> String {
        let project = &self.workspace.project;
        if entry.depth == 0 && project.multi() {
            return (project.relative(&entry.path).to_string_lossy()).into_owned();
        }
        let line = match self.authority() {
            Some(_) => "/",
            None => std::path::MAIN_SEPARATOR_STR,
        };
        let parts: Vec<_> = entry.parts().map(|part| name(part)).collect();
        parts.join(line)
    }

    /// Where the name of a row starts, behind its arrow and icon.
    pub(super) fn name_start(&self, entry: &workspace::tree::Entry) -> f32 {
        let icons = if entry.is_dir { 42. } else { 33. };
        10. + self.indent_of(entry.depth) + icons
    }

    pub(super) fn explorer_edit_row(
        &self,
        depth: usize,
        folder: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let value = self.explorer.input.read(cx).value();
        let note =
            (self.explorer.edit.as_ref()).and_then(|edit| explorer::naming::note(edit, &value));
        let note_colors = |error: bool| {
            let kind = if error { "error" } else { "warning" };
            theme::validation(cx, kind, colors.sidebar)
        };
        // The icon follows the name while it is typed.
        let glyph = if folder {
            self.file_icons
                .folder(Path::new(value.as_ref()), false, false, cx)
                .map(IntoElement::into_any_element)
        } else {
            let path = Path::new(value.as_ref());
            let icon = self.file_icons.file(path, document::language(path), cx);
            Some(icon.into_any_element())
        };
        let glyph = glyph.unwrap_or_else(|| {
            let open = self
                .product_icons
                .get("folder-opened", icons::FOLDER_OPENED);
            icon(open, 16., colors.dim).into_any_element()
        });
        row()
            .id("explorer-edit")
            .h(px(22.))
            .w_full()
            .gap(px(5.))
            .pr(px(list_bars::ROOM))
            .pl(px(10. + self.indent_of(depth)))
            .child(div().ml(px(12.)).child(glyph))
            .child(
                // The typed name stays where the name of the row was.
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .ml(px(-4.))
                    .px(px(3.))
                    .overflow_hidden()
                    .bg(rgb(colors.editor))
                    .border_1()
                    .border_color(rgb(match note {
                        Some((error, _)) => note_colors(error)[2],
                        None => colors.accent,
                    }))
                    .key_context("ExplorerName")
                    .child(
                        Input::new(&self.explorer.input)
                            .aria_label("Name of the File or Folder")
                            .appearance(false)
                            .bordered(false)
                            .size_full()
                            .px_0(),
                    ),
            )
            .children(note.map(|(error, text)| {
                let [back, front, edge] = note_colors(error);
                div()
                    .absolute()
                    .top(px(22.))
                    .left(px(10. + self.indent_of(depth)))
                    .child(
                        gpui::deferred(
                            gpui::anchored().child(
                                div()
                                    .ml(px(29.))
                                    .max_w(px(300.))
                                    .px(px(6.))
                                    .py(px(3.))
                                    .bg(rgb(back))
                                    .border_1()
                                    .border_color(rgb(edge))
                                    .text_color(rgb(front))
                                    .text_size(px(12.))
                                    .child(text),
                            ),
                        )
                        .with_priority(1),
                    )
            }))
    }

    pub(super) fn explorer_row(
        &self,
        ix: usize,
        entry: &workspace::tree::Entry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = self.list_colors(&self.explorer.focus, cx);
        let explorer = &self.explorer;
        let project = &self.workspace.project;
        let path = entry.path.clone();
        let root = project.is_root(&path);
        let selected = entry.parts().any(|part| explorer.selection.contains(part));
        let cursor = explorer
            .selection
            .cursor
            .as_ref()
            .is_some_and(|path| entry.holds(path));
        let cut = explorer
            .clipboard
            .as_ref()
            .is_some_and(|clip| entry.parts().any(|part| clip.cut(part)));
        let found = theme::color(cx, "list.highlightForeground", colors.sidebar, colors.link);
        // The selection of the list with the keyboard has its own color.
        let held = selected && self.has_keyboard(&self.explorer.focus);
        let folder = if entry.is_dir {
            path.clone()
        } else {
            path.parent().unwrap_or(&self.workspace.root).to_owned()
        };
        let menu = (path.clone(), entry.is_dir);
        let clicked = path.clone();
        let chevron = entry.branch().then(|| {
            let toggled = path.clone();
            div()
                .id("chevron")
                .when(!entry.is_dir, |s| s.ml(px(-4.)))
                .child(icon(
                    if entry.expanded {
                        self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
                    } else {
                        self.product_icons
                            .get("chevron-right", icons::CHEVRON_RIGHT)
                    },
                    16.,
                    colors.sidebar_text,
                ))
                .on_click(cx.listener(move |app, event, w, cx| {
                    let (toggle, range) = app.picks(event, cx);
                    if !toggle && !range {
                        cx.stop_propagation();
                        if app.is_pinned(List::Files, ix) {
                            return app.fold_pinned(List::Files, ix, w, cx);
                        }
                        w.focus(&app.explorer.focus, cx);
                        app.turn_folder(&toggled, event, cx);
                        cx.notify();
                    }
                }))
        });
        list_row(ix, selected, colors)
            .says(self.explorer_words(entry))
            .branch(entry.depth, entry.branch().then_some(entry.expanded))
            .when(cut, |s| s.opacity(0.55))
            .when(
                cursor && (!selected || explorer.selection.multiple()),
                |s| s.border_1().border_color(gpui::rgba(colors.row_line)),
            )
            .map(|s| file_drop::folder_target(s, folder, cx))
            .when(self.drags_files(), |s| {
                file_drop::source(s, path.clone(), root, cx)
            })
            .when(entry.is_dir && !entry.expanded, |s| {
                self.folder_rests(s, &path, cx)
            })
            .when(root, |s| self.root_row(s, &path, cx))
            .pl(px(10. + self.indent_of(entry.depth)))
            .text_color(rgb(colors.row_text(selected, colors.sidebar_text)))
            .children(chevron)
            .map(|s| {
                if entry.is_dir {
                    s.children(self.file_icons.folder(&path, root, entry.expanded, cx))
                } else {
                    // A chevron takes the space in front of a plain file.
                    let left = if entry.branch() { -5. } else { 12. };
                    s.child(div().ml(px(left)).child(self.file_icons.file(
                        &path,
                        document::language(&path),
                        cx,
                    )))
                }
            })
            .child(if entry.above.is_empty() {
                let text = self.explorer_name(entry);
                let hits = self.found_letters(&path);
                div().truncate().flex_1().map(|s| {
                    if hits.is_empty() {
                        s.child(text)
                    } else {
                        s.child(marked(&text, &hits, found))
                    }
                })
            } else {
                self.joined_folders(entry, cx)
            })
            .when(entry.is_dir, |s| s.children(self.found_badge(&path, cx)))
            .map(|s| self.mark_file(s, &path, (In::Explorer, held), cx))
            .map(|s| self.tip(s, (List::Files, ix), self.path_tip(&path), cx))
            .children(self.coverage_badge(&path, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let (path, folder) = menu.clone();
                    app.explorer_menu(path, folder, event.position, w, cx)
                }),
            )
            .map(|s| {
                clicks::both(s, cx, move |app, event, w, cx| {
                    cx.stop_propagation();
                    app.click_entry(&clicked, event, w, cx)
                })
            })
    }

    /// Every folder in a joined row can be selected, dragged and dropped on.
    fn joined_folders(&self, entry: &workspace::tree::Entry, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let cursor = self.explorer.selection.cursor.as_ref();
        let found = theme::color(cx, "list.highlightForeground", colors.sidebar, colors.link);
        let parts = entry.parts().enumerate().flat_map(|(index, part)| {
            let path = part.clone();
            let menu = part.clone();
            let far = crate::remote::is(part);
            let segment = div()
                .id(("joined-folder", index))
                .named(Role::Button, name(part))
                .flex_shrink_0()
                .hover(|s| s.underline())
                .when(cursor == Some(part), |s| s.underline())
                .child(marked(&name(part), &self.found_letters(part), found))
                .map(|s| file_drop::folder_target(s, path.clone(), cx))
                .when(self.drags_files(), |s| {
                    file_drop::source(s, path.clone(), false, cx)
                })
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        app.explorer_menu(menu.clone(), true, event.position, w, cx)
                    }),
                )
                .map(|s| {
                    clicks::both(s, cx, move |app, event, w, cx| {
                        cx.stop_propagation();
                        app.click_entry(&path, event, w, cx)
                    })
                })
                .into_any_element();
            let separator = (index > 0).then(|| {
                div()
                    .flex_shrink_0()
                    .text_color(rgb(colors.dim))
                    .child(match far {
                        true => "/",
                        false => std::path::MAIN_SEPARATOR_STR,
                    })
                    .into_any_element()
            });
            separator.into_iter().chain([segment])
        });
        row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .children(parts.collect::<Vec<_>>())
    }

    fn click_entry(
        &mut self,
        path: &Path,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.workspace.position(path) else {
            return;
        };
        if self.takes_pinned(List::Files, row, event, w, cx) {
            return;
        }
        let folder = self.workspace.rows()[row].is_dir;
        let (toggle, range) = self.picks(event, cx);
        self.explorer
            .selection
            .pick(&self.workspace, path, toggle, range);
        w.focus(&self.explorer.focus, cx);
        if toggle || range {
            cx.notify();
        } else if folder {
            if self.click_expands(event) {
                self.turn_folder(path, event, cx);
            }
            cx.notify()
        } else if !self.click_opens(event) {
            cx.notify()
        } else if self.click_goes_beside(event.modifiers(), cx) {
            // The second click would open one more group.
            if event.click_count() == 1 || self.waits_to_open() {
                self.open_to_side(path, w, cx);
            }
        } else if event.is_middle_click() {
            let place = host::Placement {
                preview: Some(false),
                preserve_focus: true,
                ..Default::default()
            };
            self.open_file_as(path, None, true, place, w, cx);
        } else if event.click_count() == 1 {
            self.preview_file(path, None, w, cx);
        } else {
            self.open_file(path, None, w, cx);
        }
    }

    fn turn_folder(&mut self, path: &Path, event: &gpui::ClickEvent, cx: &gpui::App) {
        match self.click_takes_all(event, cx) {
            true => self.workspace.toggle_all(path),
            false => self.workspace.toggle(path),
        }
    }

    fn drags_files(&self) -> bool {
        self.settings.get("explorer.enableDragAndDrop", "") != false
    }

    /// The space below the last row stands for the only folder.
    pub(super) fn explorer_space(&self, list: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        let space = list
            .id("explorer-space")
            .rows("Files", self.workspace.rows().len())
            .on_drag_move::<gpui::ExternalPaths>(|event, w, cx| {
                file_drop::external_move(event, w, cx)
            });
        if self.workspace.project.multi() {
            let space = self.takes_roots(space, cx);
            return space.on_click(cx.listener(|app, _, w, cx| {
                app.explorer.selection.single(None);
                w.focus(&app.explorer.focus, cx);
                cx.notify();
            }));
        }
        file_drop::folder_target(space, self.workspace.root.clone(), cx)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, event: &gpui::MouseDownEvent, w, cx| {
                    let root = app.workspace.root.clone();
                    app.explorer_menu(root, true, event.position, w, cx)
                }),
            )
            .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                app.explorer.selection.single(None);
                w.focus(&app.explorer.focus, cx);
                if event.click_count() == 2 {
                    app.explorer_command("explorer.file", w, cx);
                }
                cx.notify();
            }))
    }
}
