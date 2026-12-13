use super::*;
use gpui_kit::component::native_menu::NativeMenu;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct ViewAction(pub String);

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black"><rect x="1.5" y="1.5" width="13" height="13" rx="2"/><path d="M9 2v12h4l1-1V3l-1-1Z" fill="black"/></svg>"#;

impl Workbench {
    pub(super) fn secondary_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let bar = &self.secondary;
        let pane = self.secondary_pane();
        let native = self.secondary_builtin();
        let mut tabs = row()
            .id("secondary-views")
            .track_scroll(&bar.tabs)
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(14.));
        for view in self.view_locations.secondary_builtins() {
            let side = view.sidebar();
            let selected = native == Some(side);
            let title = view.title();
            tabs = tabs.child(
                row()
                    .id(("secondary-native", view as usize))
                    .h_full()
                    .max_w(relative(1.))
                    .gap(px(6.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(if selected {
                        colors.sidebar_text
                    } else {
                        colors.dim
                    }))
                    .when(selected, |s| {
                        s.border_b_1().border_color(rgb(colors.accent))
                    })
                    .hover(|s| s.text_color(rgb(colors.bright)))
                    .child(div().min_w_0().truncate().child(title.to_uppercase()))
                    .when(side == Sidebar::Git && self.scm_count() > 0, |s| {
                        s.child(count_badge(self.scm_count(), colors))
                    })
                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    .on_click(cx.listener(move |app, _, w, cx| app.show_side(side, w, cx))),
            );
        }
        for view in &bar.views {
            let id = view.view_id.clone();
            let selected = Some(&id) == bar.selected.as_ref();
            let loaded = self.secondary_view(&id);
            let label = loaded
                .map(|v| v.title.as_str())
                .or_else(|| {
                    self.trees
                        .iter()
                        .find(|(t, _)| t.id == id)
                        .map(|(t, _)| t.title.as_str())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or(&view.title);
            let mut tooltip = format!("{label} · {}", view.extension_id);
            if let Some(view) = loaded {
                tooltip = view_tooltip(tooltip, view);
            }
            tabs = tabs.child(
                row()
                    .id(SharedString::from(format!("secondary-{id}")))
                    .h_full()
                    .max_w(relative(1.))
                    .gap(px(6.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(if selected {
                        colors.sidebar_text
                    } else {
                        colors.dim
                    }))
                    .when(selected, |s| {
                        s.border_b_1().border_color(rgb(colors.accent))
                    })
                    .hover(|s| s.text_color(rgb(colors.bright)))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(240.))
                            .truncate()
                            .child(label.to_uppercase()),
                    )
                    .when_some(loaded.and_then(|v| v.badge.as_ref()), |s, badge| {
                        s.child(count_badge(badge.value, colors))
                    })
                    .when_some(loaded.and_then(|v| v.description.as_ref()), |s, text| {
                        s.child(
                            div()
                                .max_w(px(110.))
                                .truncate()
                                .text_color(rgb(colors.dim))
                                .child(text.clone()),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                    .on_click(cx.listener(move |app, _, w, cx| app.open_secondary(&id, w, cx))),
            );
        }
        let actions = if let Some(side) = native {
            self.sidebar_actions(side, true, cx)
        } else {
            bar.selected
                .as_deref()
                .map(|id| self.view_header_actions(id, true, cx))
                .unwrap_or_else(row)
        };
        let header = row()
            .id("secondary-view-header")
            .h(px(35.))
            .flex_shrink_0()
            .pl(px(14.))
            .pr(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(tabs)
            .child(
                actions.child(
                    tool_button("close-secondary", "Hide Secondary Side Bar", cx)
                        .child(icon(
                            self.product_icons.get("close", icons::CLOSE),
                            16.,
                            colors.text,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| app.set_secondary(false, w, cx))),
                ),
            );
        let mut body = div().flex_1().min_h_0().min_w_0().overflow_hidden();
        if let Some(side) = native {
            body = body.flex().flex_col().child(self.side_body(side, cx).1);
        } else if let Some(pane) = pane {
            body = body.child(pane.panel.element());
        } else if let Some(ix) = self.secondary_tree() {
            body = body.flex().flex_col().child(self.extension_tree(ix, cx));
        } else if let Some(id) = &bar.selected {
            let id = id.clone();
            body = body.child(
                col()
                    .p(px(16.))
                    .gap(px(10.))
                    .items_start()
                    .child("Opening extension view…")
                    .child(
                        div()
                            .id("retry-secondary")
                            .text_color(rgb(colors.link))
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child("Retry")
                            .on_click(
                                cx.listener(move |app, _, w, cx| app.open_secondary(&id, w, cx)),
                            ),
                    )
                    .child(button("output", "Show Output", cx)),
            );
        } else {
            body = body
                .p(px(14.))
                .text_color(rgb(colors.dim))
                .text_size(px(12.))
                .child("No views");
        }
        row()
            .items_stretch()
            .track_focus(&self.parts.secondary)
            .capture_any_mouse_down(cx.listener(|app, _, w, cx| {
                app.note_view_focus(true);
                if app.secondary_tree().is_some() {
                    w.focus(&app.parts.secondary, cx);
                }
            }))
            .w(px(bar.width))
            .flex_shrink_0()
            .min_h_0()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .child(
                div()
                    .id("secondary-edge")
                    .w(px(4.))
                    .flex_shrink_0()
                    .border_l_1()
                    .border_color(rgb(colors.border))
                    .cursor_col_resize()
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, _, _| app.resizing = Some(Resize::Secondary)),
                    ),
            )
            .child(col().flex_1().min_w_0().min_h_0().child(header).child(body))
    }

    pub(super) fn move_view_button(
        &self,
        choice: view_locations::Choice,
        secondary: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (label, role, glyph) = if secondary {
            (
                "Move View to Primary Side Bar",
                "arrow-left",
                icons::ARROW_LEFT,
            )
        } else {
            (
                "Move View to Secondary Side Bar",
                "arrow-right",
                icons::ARROW_RIGHT,
            )
        };
        tool_button(("move-view", usize::from(secondary)), label, cx)
            .child(icon(self.product_icons.get(role, glyph), 16., colors.text))
            .on_click(cx.listener(move |app, _, w, cx| choice.relocate(app, w, cx)))
    }

    pub(super) fn view_header_actions(
        &self,
        id: &str,
        secondary: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let bar = &self.secondary;
        let mut actions = row().gap(px(2.)).flex_shrink_0();
        if let Some(choice) = self.view_move_choice(id) {
            actions = actions.child(self.move_view_button(choice, secondary, cx));
        }
        if secondary && let Some(ix) = self.secondary_tree() {
            let tree = &self.trees[ix].0;
            let tree_id = tree.id.clone();
            actions = actions.children(self.tree_buttons(tree, None, cx)).child(
                tool_button("secondary-refresh", "Refresh", cx)
                    .child(icon(
                        self.product_icons.get("refresh", icons::REFRESH),
                        16.,
                        colors.text,
                    ))
                    .on_click(cx.listener(move |app, _, _, _| {
                        if app.secondary.selected.as_ref() == Some(&tree_id) {
                            app.send(json!({"type":"treeAction","action":"refresh","id":tree_id}));
                        }
                    })),
            );
        }
        if let Some(view) = self.view_locations.contribution(id) {
            let mut overflow = Vec::new();
            let mut visible = 0;
            for action in &view.actions {
                // Keep the tab readable in narrow sidebars. Newer Codicons
                // and extension-specific artwork may have no bundled glyph.
                let Some(svg) = action
                    .icon
                    .filter(|_| visible < 3)
                    .and_then(|ch| bar.icons.get(&ch))
                else {
                    overflow.push((action.title.clone(), action.id.clone()));
                    continue;
                };
                visible += 1;
                let id = action.id.clone();
                actions = actions.child(
                    tool_button(
                        SharedString::from(format!("view-action-{}-{id}", view.view_id)),
                        action.title.clone(),
                        cx,
                    )
                    .child(icon(
                        self.product_icons
                            .get(action.icon_id.as_deref().unwrap_or_default(), svg),
                        16.,
                        colors.text,
                    ))
                    .on_click(cx.listener(move |app, _, _, _| app.execute(&id))),
                );
            }
            if !overflow.is_empty() {
                actions = actions.child(
                    tool_button(
                        SharedString::from(format!("more-actions-{}", view.view_id)),
                        "More Actions",
                        cx,
                    )
                    .child(icon(
                        self.product_icons.get("ellipsis", icons::ELLIPSIS),
                        16.,
                        colors.text,
                    ))
                    .on_click(move |_, w, cx| {
                        let mut menu = NativeMenu::new();
                        for (title, id) in &overflow {
                            menu = menu.menu(title.clone(), Box::new(ViewAction(id.clone())));
                        }
                        menu.show(w.mouse_position(), w, cx);
                    }),
                );
            }
        }
        actions
    }
}
