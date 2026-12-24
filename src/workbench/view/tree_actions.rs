use super::*;
use menus::{Choice, TreeCommand, TreeTarget};

impl Workbench {
    pub(super) fn tree_row_actions(
        &self,
        mut row: Stateful<Div>,
        tree: &host::Tree,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(actions) = tree.actions.get(tree.rows[index].menu) else {
            return row;
        };
        if !actions.context.is_empty() {
            let target = TreeTarget::new(tree, Some(index));
            row = row.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    #[cfg(feature = "smoke")]
                    if smoke::keeps_menu("tree", event.position) {
                        return;
                    }
                    app.tree_menu(&target).show(event.position, w, cx);
                }),
            );
        }
        if actions.primary.is_empty() {
            return row;
        }
        // The arrow keys only move the cursor. Other rows can be selected.
        let at = tree.at() == Some(index);
        let focus = self.view_locations.panes.focus(&tree.id).filter(|_| at);
        let (name, key) = (format!("tree-{}", tree.id), &tree.rows[index].handle);
        let bar = self.row_buttons(name, focus.map(|focus| &focus.body), key);
        let buttons = self.tree_buttons(tree, Some(index), None, cx);
        let row = row.group("tree-actions").child(spacer()).children(buttons);
        bar.close(row, cx)
    }

    pub(super) fn tree_buttons(
        &self,
        tree: &host::Tree,
        row: Option<usize>,
        bar: Option<&Bar>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let title = row.is_none();
        let actions = tree.actions.get(row.map_or(0, |i| tree.rows[i].menu))?;
        if actions.primary.is_empty() && (!title || actions.context.is_empty()) {
            return None;
        }
        let target = TreeTarget::new(tree, row);
        let colors = theme::palette(cx);
        let selected = row
            .is_some_and(|i| tree.at() == Some(i) || tree.selection.contains(&tree.rows[i].handle));
        let mut buttons = div()
            .flex()
            .flex_shrink_0()
            .gap(px(2.))
            .when(!title && !selected, |s| {
                s.invisible().group_hover("tree-actions", |s| s.visible())
            });
        for (index, action) in actions.primary.iter().enumerate() {
            let commands = Choice::new(action, 1, |id| TreeCommand {
                target: target.clone(),
                id: id.into(),
            });
            let enabled = commands.enabled(self.alt_held());
            let shown = action.shown(self.alt_held(), 1);
            let svg = shown.icon.and_then(icons::codicon);
            // Several trees can be in one side bar.
            let name = match title {
                true => SharedString::from(format!("tree-{index}-{}", tree.id)).into(),
                false => gpui::ElementId::from(("tree-action", index)),
            };
            let button = tool_button(name, action.hint(1, None), cx)
                .when(!title, |s| s.size(px(18.)))
                .child(icon(
                    self.product_icons.get(
                        shown.icon_id.as_deref().unwrap_or_default(),
                        svg.as_deref().unwrap_or(icons::GEAR),
                    ),
                    15.,
                    colors.sidebar_text,
                ))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener({
                    let commands = commands.clone();
                    move |app, event: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        if let Some(command) = commands.pick(event.modifiers()) {
                            app.run_tree_menu(command, w, cx);
                        }
                    }
                }));
            buttons = buttons.children(match bar {
                Some(bar) => {
                    let id = menus::entry_name(action);
                    let own = commands.pick(Default::default()).cloned();
                    let run = own.map(|command| Box::new(command) as Box<dyn gpui::Action>);
                    self.on_bar_as(bar, id, action.title.clone(), run, button, cx)
                }
                None if enabled => Some(self.in_row(index, button, cx)),
                None => Some(button),
            });
        }
        if let Some(bar) = bar.filter(|_| !actions.context.is_empty()).cloned() {
            let more = tool_button("tree-more", "More Actions", cx)
                .child(icon(
                    self.product_icons.get("ellipsis", icons::ELLIPSIS),
                    16.,
                    colors.sidebar_text,
                ))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    let menu = app.tree_menu_after(bar.above(), &target);
                    app.open_menu("tree", menu, w, cx);
                }));
            let id = format!("tree-more-{}", tree.id);
            buttons = buttons.child(self.in_header_as(id, more, cx));
        }
        Some(buttons)
    }
}
