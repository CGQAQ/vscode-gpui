use super::*;
use menus::{Choice, ScmCommand, ScmTarget};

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
        row = row.group("scm-actions");
        if let Some((label, action)) = comparison {
            let button = tool_button("scm-compare", label, cx)
                .size(px(18.))
                .child(icon(icons::DIFF, 15., colors.sidebar_text))
                .when(!shown, |s| {
                    s.invisible().group_hover("scm-actions", |s| s.visible())
                })
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.run_scm_compare(&action, w, cx);
                }));
            row = row.child(self.in_row("compare", button, cx));
        }
        let mut visible = 0;
        for (index, item) in actions.iter().enumerate() {
            if visible == 2 || item.group != primary {
                continue;
            }
            let shown_as = item.shown(self.alt_held(), 1);
            let Some(svg) = shown_as
                .icon
                .and_then(icons::codicon)
                .filter(|_| item.id.is_some())
            else {
                continue;
            };
            let commands = Choice::new(item, 1, |id| ScmCommand {
                target,
                id: id.into(),
            });
            let enabled = commands.enabled(self.alt_held());
            visible += 1;
            let button = tool_button(("scm-action", index), item.hint(1, None), cx)
                .size(px(18.))
                .child(icon(
                    self.product_icons
                        .get(shown_as.icon_id.as_deref().unwrap_or_default(), &svg),
                    15.,
                    colors.sidebar_text,
                ))
                .when(!shown, |s| {
                    s.invisible().group_hover("scm-actions", |s| s.visible())
                })
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    if let Some(command) = commands.pick(event.modifiers()) {
                        app.run_scm_menu(command, w, cx);
                    }
                }));
            row = row.child(match enabled {
                true => self.in_row(index, button, cx),
                false => button,
            });
        }
        if title && visible < actions.len() {
            let button = tool_button("scm-more", "More Actions", cx)
                .size(px(18.))
                .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.open_menu("scm", app.scm_menu(target), w, cx);
                }));
            row = row.child(self.in_row("more", button, cx));
        }
        row
    }
}
