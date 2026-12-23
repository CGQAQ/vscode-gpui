use super::*;
use menus::{ScmCommand, ScmTarget};

impl Workbench {
    pub(super) fn scm_row_actions(
        &self,
        mut row: Stateful<Div>,
        target: ScmTarget,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let actions = self.scm_actions(target);
        let comparison = self.scm_comparisons(target).next();
        if actions.is_empty() && comparison.is_none() {
            return row;
        }
        let title = target.group.is_none();
        let primary = if title { "navigation" } else { "inline" };
        let colors = theme::palette(cx);
        row = row.group("scm-actions").when(title, |s| {
            s.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    app.scm_menu(target).show(event.position, w, cx);
                }),
            )
        });
        if let Some((label, action)) = comparison {
            row = row.child(
                tool_button("scm-compare", label, cx)
                    .size(px(18.))
                    .child(icon(icons::DIFF, 15., colors.sidebar_text))
                    .when(!shown, |s| {
                        s.invisible().group_hover("scm-actions", |s| s.visible())
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.run_scm_compare(&action, w, cx);
                    })),
            );
        }
        let mut visible = 0;
        for (index, item) in actions.iter().enumerate() {
            if visible == 2 || item.group != primary {
                continue;
            }
            let (Some(id), Some(svg)) = (&item.id, item.icon.and_then(icons::codicon)) else {
                continue;
            };
            let command = ScmCommand {
                target,
                id: id.clone(),
            };
            let enabled = item.enabled != 0;
            visible += 1;
            row = row.child(
                tool_button(("scm-action", index), item.title.clone(), cx)
                    .size(px(18.))
                    .child(icon(
                        self.product_icons
                            .get(item.icon_id.as_deref().unwrap_or_default(), &svg),
                        15.,
                        colors.sidebar_text,
                    ))
                    .when(!shown, |s| {
                        s.invisible().group_hover("scm-actions", |s| s.visible())
                    })
                    .when(!enabled, |s| s.opacity(0.5))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if enabled {
                            app.run_scm_menu(&command, w, cx);
                        }
                    })),
            );
        }
        if title && visible < actions.len() {
            row = row.child(
                tool_button("scm-more", "More Actions", cx)
                    .size(px(18.))
                    .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.scm_menu(target).show(w.mouse_position(), w, cx);
                    })),
            );
        }
        row
    }
}
