use super::*;
use timeline::actions::Actions;

impl Workbench {
    pub(super) fn timeline_row_actions(
        &self,
        mut row: Stateful<Div>,
        key: u64,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(actions) = self
            .timeline
            .actions(Some(key), self.side_width(Sidebar::Explorer))
        else {
            return row;
        };
        if !actions.context.is_empty() {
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
                        actions.menu().show(event.position, w, cx);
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
            buttons = buttons.child(
                tool_button(("timeline-action", index), item.title.clone(), cx)
                    .size(px(if key.is_some() { 19. } else { 22. }))
                    .child(icon(art, 15., colors.sidebar_text))
                    .when(!enabled, |s| s.opacity(0.5))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if enabled {
                            app.run_timeline_menu(&command, w, cx);
                        }
                    })),
            );
        }
        if key.is_none() && !actions.context.is_empty() {
            buttons = buttons.child(
                tool_button("timeline-overflow", "More Timeline Actions", cx)
                    .child(icon(
                        self.product_icons.get("ellipsis", icons::ELLIPSIS),
                        16.,
                        colors.sidebar_text,
                    ))
                    .on_click(cx.listener(|app, _, w, cx| {
                        cx.stop_propagation();
                        if let Some(actions) = app
                            .timeline
                            .actions(None, app.side_width(Sidebar::Explorer))
                        {
                            actions.menu().show(w.mouse_position(), w, cx);
                        }
                    })),
            );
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
