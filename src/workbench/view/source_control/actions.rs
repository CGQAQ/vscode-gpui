use super::*;
use menus::{Choice, ScmCommand, ScmTarget};
use toolbars::rows;

impl Workbench {
    pub(super) fn scm_row_actions(
        &self,
        row: Stateful<Div>,
        target: ScmTarget,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.scm_actions_in(row, target, None, shown, cx)
    }

    pub(super) fn scm_actions_in(
        &self,
        mut row: Stateful<Div>,
        target: ScmTarget,
        folder: Option<&Path>,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let actions = self.scm_actions(target);
        let comparison = self.scm_comparisons(target).next();
        if actions.is_empty() && comparison.is_none() {
            return row;
        }
        // The row with the keyboard shows all of them.
        let shown = shown || self.parts.links.bars.row().is_some();
        let title = target.group.is_none() && target.menu == ScmTarget::TITLE;
        let primary = if title { "navigation" } else { "inline" };
        // Every place has buttons of its own.
        let name = match target.menu {
            ScmTarget::INLINE if target.group.is_none() => "scm-repository",
            _ => "scm-action",
        };
        let bar = match (target.group, target.resource, folder) {
            (None, ..) if title => toolbars::CHANGES,
            (None, ..) => rows::REPOSITORY,
            (_, _, Some(_)) => rows::FOLDER,
            (_, Some(_), _) => rows::RESOURCE,
            _ => rows::GROUP,
        };
        let bar = self.row_bar(bar, cx);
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
            if title && visible == 2 || item.group != primary {
                continue;
            }
            let shown_as = item.shown(self.alt_held(), 1);
            let svg = shown_as.icon.and_then(icons::codicon);
            let (Some(svg), Some(own)) = (svg, &item.id) else {
                continue;
            };
            let commands = Choice::new(item, 1, |id| ScmCommand {
                target,
                folder: folder.map(Path::to_owned),
                id: id.into(),
            });
            let enabled = commands.enabled(self.alt_held());
            let button = tool_button((name, index), item.hint(1, None), cx)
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
            let command = ScmCommand {
                target,
                folder: folder.map(Path::to_owned),
                id: own.clone(),
            };
            let run = enabled.then(|| Box::new(command) as Box<dyn gpui::Action>);
            let called = (own.as_str(), item.title.clone());
            let button = self.on_row(&bar, format!("{name}-{index}"), called, run, button, cx);
            visible += usize::from(button.is_some());
            row = row.children(button);
        }
        if !title {
            let place = ("scm-actions", shown);
            return row.children(self.hidden_in_row(&bar, place, |_, _, _| {}, cx));
        }
        if visible < actions.len() {
            let button = tool_button("scm-more", "More Actions", cx)
                .size(px(18.))
                .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    let menu = bar.above().then(app.scm_menu(target));
                    app.open_menu("scm", menu, w, cx);
                }));
            row = row.child(self.in_row("more", button, cx));
        }
        row
    }
}
