use super::*;
use gpui_kit::component::native_menu::NativeMenu;
use timeline::{Row, actions::Actions};

const OPEN_COMMIT: &str = "Open Commit";

fn compare(menu: NativeMenu) -> NativeMenu {
    menu.menu("Compare Selected", Box::new(Cmd(timeline::COMPARE)))
}

impl Workbench {
    pub(super) fn timeline_row_actions(
        &self,
        mut row: Stateful<Div>,
        index: usize,
        key: u64,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(actions) = self
            .timeline
            .actions(Some(key), self.side_width(Sidebar::Explorer))
        else {
            return self.timeline_row_menu(row, index, cx);
        };
        if actions.context.is_empty() {
            row = self.timeline_row_menu(row, index, cx);
        } else {
            let token = actions.token.to_owned();
            row = row.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if let Some(actions) = app
                        .timeline
                        .actions(Some(key), app.side_width(Sidebar::Explorer))
                        && actions.token == token
                    {
                        let mut menu = actions.menu();
                        if app.timeline.comparable_at(index) {
                            menu = compare(menu.separator());
                        }
                        menu.show(event.position, w, cx);
                    }
                }),
            );
        }
        if actions.primary.is_empty() {
            return row;
        }
        row.group("timeline-row").child(
            self.timeline_buttons(&actions, Some(key), cx)
                .when(!selected, |s| {
                    s.invisible().group_hover("timeline-row", |s| s.visible())
                }),
        )
    }

    /// The menu of rows that do not come from extensions.
    pub(super) fn timeline_row_menu(
        &self,
        row: Stateful<Div>,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                let state = &app.timeline;
                let comparable = state.comparable_at(index);
                let mut menu = NativeMenu::new();
                if let Some(Row::Local(entry)) = state.rows.get(index) {
                    let mut entries = state.selected_entries();
                    if !state.selection.contains(index) {
                        entries = vec![entry.clone()];
                    }
                    let compared = app.local_history.compared.is_some();
                    menu = local_history::context_menu(entries, compared);
                    if comparable {
                        menu = menu.separator();
                    }
                } else if let Some(commit) = app.timeline_commit(index) {
                    menu = menu.menu(OPEN_COMMIT, Box::new(commit));
                    if comparable {
                        menu = menu.separator();
                    }
                } else if !comparable {
                    return;
                }
                if comparable {
                    menu = compare(menu);
                }
                menu.show(event.position, w, cx);
            }),
        )
    }

    /// The button that comes with the mouse, above the end of the row.
    pub(super) fn timeline_commit_button(
        &self,
        row: Stateful<Div>,
        index: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let button = self
            .files_button(("timeline-commit", index), OPEN_COMMIT, cx)
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                if let Some(commit) = app.timeline_commit(index) {
                    app.open_commit(&commit, w, cx);
                }
            }));
        row.group("timeline-row")
            .relative()
            .child(row_files::above_end("timeline-row", selected, colors).child(button))
    }

    /// The actions of the title that have no button.
    fn timeline_menu(&self) -> Option<NativeMenu> {
        let mut menu = None;
        if let Some(actions) = self
            .timeline
            .actions(None, self.side_width(Sidebar::Explorer))
            && !actions.context.is_empty()
        {
            menu = Some(actions.menu());
        }
        if self.history_available(local_history::FIND) {
            menu = Some(
                menu.map_or_else(NativeMenu::new, NativeMenu::separator)
                    .menu(
                        "Local History: Find Entry to Restore...",
                        Box::new(Cmd(local_history::FIND)),
                    ),
            );
        }
        menu
    }

    pub(super) fn timeline_overflow(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.timeline_menu()?;
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let more = tool_button("timeline-overflow", "More Timeline Actions", cx)
            .child(icon(glyph, 16., theme::palette(cx).sidebar_text))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                if let Some(menu) = app.timeline_menu() {
                    app.open_menu("timeline", menu, w, cx);
                }
            }));
        Some(self.in_header(more, cx))
    }

    pub(super) fn timeline_buttons(
        &self,
        actions: &Actions<'_>,
        key: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let mut buttons = row().flex_shrink_0().gap(px(1.));
        for (index, item) in actions.primary.iter().enumerate() {
            let Some(id) = &item.id else {
                continue;
            };
            let command = actions.command(id);
            let enabled = item.enabled & 1 != 0;
            let svg = item.icon.and_then(icons::codicon);
            let art = self.product_icons.get(
                item.icon_id.as_deref().unwrap_or_default(),
                svg.as_deref().unwrap_or(icons::GEAR),
            );
            let button = tool_button(("timeline-action", index), item.title.clone(), cx)
                .size(px(if key.is_some() { 19. } else { 22. }))
                .child(icon(art, 15., colors.sidebar_text))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if enabled {
                        app.run_timeline_menu(&command, w, cx);
                    }
                }));
            buttons = buttons.child(match key.is_none() && enabled {
                true => self.in_header(button, cx),
                false => button,
            });
        }
        #[cfg(feature = "smoke")]
        let buttons = {
            let ids = actions
                .primary
                .iter()
                .filter_map(|item| item.id.clone())
                .collect::<Vec<_>>();
            buttons.on_children_prepainted(cx.processor(
                move |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    for (id, rect) in ids.iter().zip(bounds) {
                        app.timeline
                            .action_points
                            .insert(format!("{}:{id}", key.unwrap_or_default()), rect.center());
                    }
                },
            ))
        };
        buttons
    }
}
