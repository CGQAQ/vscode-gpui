use super::*;
use menus::{items::flag, rows::RowMenu};
use timeline::{Row, actions::Actions, git::GitRow};

const OPEN_COMMIT: &str = "Open Commit";

impl Workbench {
    pub(super) fn timeline_row_actions(
        &self,
        mut row: Stateful<Div>,
        index: usize,
        key: u64,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row = self.timeline_row_menu(row, index, cx);
        let Some(actions) = self.timeline.actions(Some(key), self.timeline_width()) else {
            return row;
        };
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

    pub(super) fn timeline_row_menu(
        &self,
        row: Stateful<Div>,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let version = self.timeline.version;
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                if app.timeline.version != version {
                    return;
                }
                if let Some(menu) = app.timeline_item_menu(index, w, cx) {
                    menu_key::show("timeline", menu, event.position, w, cx);
                }
            }),
        )
    }

    /// The menu of a row. What extensions add only stands in the menus of
    /// their own rows: nothing about a repository or a file goes to them.
    pub(in crate::workbench) fn timeline_item_menu(
        &self,
        index: usize,
        w: &Window,
        cx: &gpui::App,
    ) -> Option<NativeMenu> {
        let state = &self.timeline;
        let row = state.rows.get(index)?;
        let chosen = state.selection.contains(index);
        let several = chosen && state.selection.many();
        let entries = match row {
            Row::Local(_) if chosen => state.selected_entries(),
            Row::Local(entry) => vec![entry.clone()],
            _ => vec![],
        };
        let version = state.version;
        // All files of a commit can only show if its repository is open.
        let opens = self.timeline_commit(index).is_some();
        let compared = self.local_history.compared.is_some();
        let menu = RowMenu::new("TimelineItemContext")
            .with([
                ("timelineItem", state.kind(row).into()),
                ("git.missing", flag(false)),
                (
                    "git.timeline.selectedForCompare",
                    flag(state.compares_with_chosen()),
                ),
                ("resourceScheme", "file".into()),
                ("listMultiSelection", flag(several)),
                ("localHistoryItemSelectedForCompare", flag(compared)),
                (
                    "timelineCanCompareSelection",
                    flag(state.comparable_at(index)),
                ),
            ])
            .act(move |id| {
                if id == timeline::git::VIEW && !opens {
                    return None;
                }
                if id.starts_with("git.timeline.") {
                    return Some(Box::new(GitRow::new(id, version, index)));
                }
                let own = local_history::HistoryCommand::of(id, &entries);
                Some(match own {
                    Some(command) => Box::new(command),
                    None => Box::new(Cmd(id)),
                })
            });
        let mut items = self.row_items(menu, w, cx);
        if let Row::Provider(item) = row
            && let Some(actions) = state.actions(Some(item.key), self.timeline_width())
        {
            actions.add_to(&mut items);
        }
        let menu = items.build();
        (!menu.is_empty()).then_some(menu)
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
    pub(in crate::workbench) fn timeline_menu(
        &self,
        above: NativeMenu,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
        let menu = RowMenu::new("TimelineTitle").with([
            (
                "timelineHasWorkspaceProvider",
                flag(self.timeline.has_workspace),
            ),
            ("timelineForWorkspace", flag(self.timeline.of_workspace())),
        ]);
        let mut items = self.row_items(menu, w, cx);
        items.leave_out("navigation");
        if let Some(actions) = self.timeline.actions(None, self.timeline_width()) {
            actions.add_to(&mut items);
        }
        items.after(above)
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
        let state = &self.timeline;
        let actions = state.actions(None, self.timeline_width());
        let more = actions.is_some_and(|actions| !actions.context.is_empty())
            || self.hidden_rest(bar).is_some()
            || self.history_available(local_history::FIND)
            || (state.has_workspace && !state.of_workspace());
        if !more {
            return None;
        }
        let bar = bar.clone();
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let more = tool_button("timeline-overflow", "More Timeline Actions", cx)
            .child(icon(glyph, 16., theme::palette(cx).sidebar_text))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                let menu = app.timeline_menu(bar.above(), w, cx);
                app.open_menu("timeline", menu, w, cx);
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
