use super::*;
use crate::workbench::{
    closing,
    explorer::sections::{ROW, Section},
    list_commands::List,
    open_editors::{GroupAction, Key, Row},
    saving,
};

impl Workbench {
    pub(super) fn open_editors_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let section = Section::OpenEditors;
        if !self.inner_shown(section.into()) {
            return None;
        }
        let colors = theme::palette(cx);
        let state = &self.open_editors;
        let open = self.sections.open(section);
        let unsaved = self.unsaved_editors();
        let header = self
            .section_header(section, None, &state.focus, None, cx)
            .when(unsaved > 0, |s| {
                s.child(
                    label(format!("{unsaved} unsaved"))
                        .id("unsaved-editors")
                        .named(
                            Role::Button,
                            format!("{unsaved} unsaved, Open Unsaved Editor"),
                        )
                        .flex_shrink_0()
                        .px(px(6.))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .counted(colors)
                        .tooltip(|w, cx| Tooltip::new("Open Unsaved Editor").build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .on_click(cx.listener(|app, _, w, cx| app.show_unsaved_editor(w, cx)))
                        .by_key(self, cx),
                )
            })
            .when(self.section_tools(section), |s| {
                let bar = self.section_toolbar(Inner::OpenEditors, cx);
                s.child(bar)
            });
        let rows = self.open_editor_rows();
        let rows_count = rows.len();
        let height = self.open_editors_height(rows_count);
        // Also there while it is closed, so that it keeps the keyboard.
        let list = col()
            .id("open-editors")
            .min_h_0()
            .rows("Open Editors", rows_count)
            .track_focus(&state.focus)
            .when(open, |s| {
                s.child(self.open_editors_list(rows, cx).h(px(height)).min_h_0())
            });
        let section = col()
            .flex_shrink_0()
            .max_h(relative(0.6))
            .child(header)
            .child(list);
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.open_editors.bounds = bounds;
        }));
        Some(
            section
                .id("open-editors-section")
                .on_hover(cx.listener(|app, hovered, _, cx| {
                    app.sections.point(Section::OpenEditors, *hovered);
                    cx.notify();
                })),
        )
    }

    pub(super) fn open_editors_tools(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let icons = &self.product_icons;
        let layout = icons.get("editor-layout", icons::editor_layout());
        let save = icons.get("save-all", icons::save_all());
        let close = icons.get("close-all", icons::close_all());
        let bar = self.toolbar(toolbars::VIEW, cx);
        let mut tools = vec![];
        tools.extend(self.head_tool(
            &bar,
            "new",
            icons.get("new-file", icons::NEW_FILE),
            "New Untitled Text File",
            cx,
        ));
        if self.groups.len() > 1 {
            let tip = "Toggle Vertical/Horizontal Editor Layout";
            tools.extend(self.head_tool(&bar, "group.toggleLayout", layout, tip, cx));
        }
        tools.extend(self.head_tool(&bar, "saveAll", save, "Save All", cx));
        tools.extend(self.head_tool(&bar, closing::ALL, close, "Close All Editors", cx));
        tools.extend(self.hidden_button(&bar, "open-editors-hidden", cx));
        tools
    }

    pub(super) fn open_editors_list(
        &self,
        rows: Vec<Row>,
        cx: &mut Context<Self>,
    ) -> gpui::UniformList {
        uniform_list(
            "open-editors-rows",
            rows.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        let row = *rows.get(index)?;
                        app.open_editor_row(index, row, cx)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.open_editors.scroll)
        .with_decoration(self.bars(&self.open_editors.scroll))
    }

    fn open_editor_row(
        &self,
        index: usize,
        row: Row,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = self.list_colors(&self.open_editors.focus, cx);
        // A closed editor can still be in the rows of the last frame.
        if matches!(row, Row::Editor { ix, .. } if ix >= self.tabs.len())
            || matches!(row, Row::Group(group) if group >= self.groups.len())
        {
            return None;
        }
        let key = self.row_key(row);
        let selected = self.open_editors.selected.as_ref() == Some(&key)
            || self.open_editors.chosen.keys.contains(&key);
        let menu = key.clone();
        let clicked = key.clone();
        let spoken = match row {
            Row::Group(group) => roles::group_words(group),
            Row::Editor { group, ix } => self.editor_words(group, ix),
        };
        let at = self.open_editors.selected.as_ref() == Some(&key);
        let bar = self.row_buttons("open-editor", at.then_some(&self.open_editors.focus), &key);
        let base = list_row(index, selected, colors)
            .says(spoken)
            .follows(at, self)
            .group("open-editor")
            .relative()
            .h(px(ROW))
            .pl(px(8.))
            .text_color(rgb(colors.row_text(selected, colors.sidebar_text)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.open_editors_menu(&menu, event.position, w, cx);
                }),
            )
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                let mods = event.modifiers();
                if mods.secondary(cx) || mods.shift {
                    return app.choose_editor_row(&clicked, mods.shift, w, cx);
                }
                let side = mods.alt;
                let twice = event.click_count() == 2;
                if !app.click_opens(event) {
                    app.open_editors.selected = Some(clicked.clone());
                    w.focus(&app.open_editors.focus, cx);
                    return cx.notify();
                }
                if twice
                    && let Key::Editor(id) = &clicked
                    && let Some(ix) = app.tabs.iter().position(|tab| tab.tab_id() == *id)
                {
                    app.keep_preview(ix, cx);
                }
                app.open_from_list(&clicked, !twice, side, w, cx);
            }));
        let line = match row {
            Row::Group(group) => {
                let id = self.groups.id(group);
                let action = |name: &'static str, glyph, tip, command, cx: &mut Context<Self>| {
                    let button = tool_button(name, tip, cx)
                        .size(px(20.))
                        .when(!at, |s| {
                            s.invisible().group_hover("open-editor", |s| s.visible())
                        })
                        .child(icon(glyph, 15., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.group_action(&GroupAction(id, command), w, cx);
                        }));
                    self.in_row(name, button, cx)
                };
                let save = self.product_icons.get("save-all", icons::save_all());
                let close = self.product_icons.get("close-all", icons::close_all());
                base.child(
                    label(format!("GROUP {}", group + 1))
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(colors.dim)),
                )
                .child(action(
                    "save-group",
                    save,
                    "Save All in Group",
                    saving::commands::GROUP,
                    cx,
                ))
                .child(action(
                    "close-group",
                    close,
                    "Close Group",
                    closing::WHOLE_GROUP,
                    cx,
                ))
                .map(|s| self.tab_row_target(s, group, None, cx))
            }
            Row::Editor { group, ix } => {
                let tab = &self.tabs[ix];
                let folder = tab
                    .path()
                    .and_then(Path::parent)
                    .map(|folder| self.workspace.project.label(folder))
                    .filter(|folder| !folder.is_empty());
                let tip = tab.marked().map(|path| self.path_tip(&path));
                let held = selected && self.has_keyboard(&self.open_editors.focus);
                let slot = self
                    .groups
                    .indices(group)
                    .iter()
                    .position(|other| *other == ix)?;
                base.child(self.open_editor_button(ix, selected, cx))
                    .child(self.tab_icon(tab, cx))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(self.groups.preview(group) == Some(ix), |s| s.italic())
                            .child(self.tab_name(ix)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .children(folder),
                    )
                    .when_some(tab.marked(), |s, path| {
                        self.mark_file(s, &path, (In::Explorer, held), cx)
                    })
                    .when_some(tip, |s, tip| self.tip(s, (List::Editors, index), tip, cx))
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if !app.keeps_pinned(ix, closing::By::Mouse) {
                                app.close(ix, w, cx);
                            }
                        }),
                    )
                    .map(|s| self.drag_tab_row(s, ix, Self::rows_with, cx))
                    .map(|s| self.tab_row_target(s, group, Some(slot), cx))
            }
        };
        Some(bar.close(line, cx))
    }

    /// Close or unpin an editor. Unsaved ones show their mark until the
    /// pointer comes.
    fn open_editor_button(
        &self,
        ix: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let pinned = self.groups.is_pinned(ix);
        let dirty = self.has_changes(ix);
        let close = self.product_icons.get("close", icons::CLOSE);
        let circle = self
            .product_icons
            .get("circle-filled", icons::CIRCLE_FILLED);
        let center = || row().absolute().inset_0().items_center().justify_center();
        let button = div()
            .id("close-open-editor")
            .named(Role::Button, if pinned { "Unpin" } else { "Close" })
            .relative()
            .size(px(20.))
            .flex_shrink_0()
            .rounded(px(4.))
            .hover(|s| s.hovered(colors))
            .map(|s| {
                if pinned {
                    return s.child(center().child(icon(
                        icons::pinned(dirty),
                        14.,
                        colors.sidebar_text,
                    )));
                }
                let cross = center().child(icon(close, 14., colors.sidebar_text));
                if dirty {
                    s.child(
                        center()
                            .group_hover("open-editor", |s| s.invisible())
                            .child(icon(circle, 10., colors.sidebar_text)),
                    )
                    .child(
                        cross
                            .invisible()
                            .group_hover("open-editor", |s| s.visible()),
                    )
                } else if selected {
                    s.child(cross)
                } else {
                    s.child(
                        cross
                            .invisible()
                            .group_hover("open-editor", |s| s.visible()),
                    )
                }
            })
            .tooltip(move |w, cx| {
                let text = if pinned {
                    "Unpin Editor"
                } else {
                    "Close Editor"
                };
                Tooltip::new(text).build(w, cx)
            })
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                if pinned {
                    app.pin_tab(ix, false, cx);
                } else {
                    app.close(ix, w, cx);
                }
            }));
        self.in_row("close", button, cx)
    }
}
