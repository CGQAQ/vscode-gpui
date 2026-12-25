use super::*;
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
        let Some(actions) = self.timeline.actions(Some(key), self.timeline_width()) else {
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
                    if let Some(actions) = app.timeline.actions(Some(key), app.timeline_width())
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
            self.timeline_buttons(&actions, Some(key), None, cx)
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
                let own = state.git_menu(index, app.timeline_commit(index).is_some());
                let is_git = own.is_some();
                let mut menu = own.unwrap_or_else(NativeMenu::new);
                if is_git && comparable {
                    menu = menu.separator();
                }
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
                } else if !comparable && !is_git {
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
                    app.open_commit(commit, w, cx);
                }
            }));
        let button = self.in_row("commit", button, cx);
        let above = row_files::above_end("timeline-row", selected, colors);
        // The keyboard has no pointer that brings it.
        let above = above.when(selected && !self.timeline.selection.many(), |s| s.visible());
        row.group("timeline-row")
            .relative()
            .child(above.child(button))
    }

    /// The actions of the title that have no button.
    fn timeline_menu(&self, bar: &Bar) -> Option<NativeMenu> {
        let mut menu = self.hidden_rest(bar);
        if let Some(actions) = self.timeline.actions(None, self.timeline_width())
            && !actions.context.is_empty()
        {
            menu = Some(actions.menu_after(bar.above()));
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

    /// Which sources have rows, with a button of its own.
    pub(super) fn timeline_filter_button(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.timeline_sources().is_empty() {
            return None;
        }
        const TITLE: &str = "Filter Timeline";
        let glyph = self.product_icons.get("filter", icons::filter());
        let button = tool_button("timeline-filter", TITLE, cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.open_menu("timeline-filter", app.timeline_filter(), w, cx);
            }));
        self.on_bar_as(bar, "timeline.filter", TITLE, None, button, cx)
    }

    pub(super) fn timeline_overflow(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.timeline_menu(bar)?;
        let bar = bar.clone();
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let more = tool_button("timeline-overflow", "More Timeline Actions", cx)
            .child(icon(glyph, 16., theme::palette(cx).sidebar_text))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                if let Some(menu) = app.timeline_menu(&bar) {
                    app.open_menu("timeline", menu, w, cx);
                }
            }));
        Some(self.in_header(more, cx))
    }

    pub(super) fn timeline_buttons(
        &self,
        actions: &Actions<'_>,
        key: Option<u64>,
        bar: Option<&Bar>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let mut buttons = row().flex_shrink_0().gap(px(1.));
        for (index, item) in actions.primary.iter().enumerate() {
            let commands = menus::Choice::new(item, 1, |id| actions.command(id));
            let enabled = commands.enabled(self.alt_held());
            let shown = item.shown(self.alt_held(), 1);
            let svg = shown.icon.and_then(icons::codicon);
            let art = self.product_icons.get(
                shown.icon_id.as_deref().unwrap_or_default(),
                svg.as_deref().unwrap_or(icons::GEAR),
            );
            let button = tool_button(("timeline-action", index), item.hint(1, None), cx)
                .size(px(if key.is_some() { 19. } else { 22. }))
                .child(icon(art, 15., colors.sidebar_text))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener({
                    let commands = commands.clone();
                    move |app, event: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        if let Some(command) = commands.pick(event.modifiers()) {
                            app.run_timeline_menu(command, w, cx);
                        }
                    }
                }));
            buttons = buttons.children(match bar {
                Some(bar) => {
                    let id = menus::entry_name(item);
                    let own = commands.pick(Default::default()).cloned();
                    let run = own.map(|command| Box::new(command) as Box<dyn gpui::Action>);
                    self.on_bar_as(bar, id, item.title.clone(), run, button, cx)
                }
                None if enabled => Some(self.in_row(index, button, cx)),
                None => Some(button),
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
