use super::*;
use menus::{TreeCommand, TreeTarget};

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
        row.group("tree-actions")
            .child(spacer())
            .children(self.tree_buttons(tree, Some(index), cx))
    }

    pub(super) fn tree_buttons(
        &self,
        tree: &host::Tree,
        row: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let title = row.is_none();
        let actions = tree.actions.get(row.map_or(0, |i| tree.rows[i].menu))?;
        if actions.primary.is_empty() && (!title || actions.context.is_empty()) {
            return None;
        }
        let target = TreeTarget::new(tree, row);
        let colors = theme::palette(cx);
        let selected = row.is_some_and(|i| tree.selection.contains(&tree.rows[i].handle));
        let mut buttons = div()
            .flex()
            .flex_shrink_0()
            .gap(px(2.))
            .when(!title && !selected, |s| {
                s.invisible().group_hover("tree-actions", |s| s.visible())
            });
        for (index, action) in actions.primary.iter().enumerate() {
            let Some(id) = &action.id else { continue };
            let command = TreeCommand {
                target: target.clone(),
                id: id.clone(),
            };
            let enabled = action.enabled != 0;
            let svg = action.icon.and_then(icons::codicon);
            let button = tool_button(("tree-action", index), action.title.clone(), cx)
                .when(!title, |s| s.size(px(18.)))
                .child(icon(
                    self.product_icons.get(
                        action.icon_id.as_deref().unwrap_or_default(),
                        svg.as_deref().unwrap_or(icons::GEAR),
                    ),
                    15.,
                    colors.sidebar_text,
                ))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if enabled {
                        app.run_tree_menu(&command, w, cx);
                    }
                }));
            buttons = buttons.child(match title && enabled {
                true => self.in_header_as(format!("tree-{index}-{}", tree.id), button, cx),
                false => button,
            });
        }
        if title && !actions.context.is_empty() {
            let more = tool_button("tree-more", "More Actions", cx)
                .child(icon(
                    self.product_icons.get("ellipsis", icons::ELLIPSIS),
                    16.,
                    colors.sidebar_text,
                ))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.open_menu("tree", app.tree_menu(&target), w, cx);
                }));
            let id = format!("tree-more-{}", tree.id);
            buttons = buttons.child(self.in_header_as(id, more, cx));
        }
        Some(buttons)
    }
}
