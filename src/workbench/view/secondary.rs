use super::*;
use arrangement::ActivityBar;
use gpui_kit::component::native_menu::NativeMenu;
use view_locations::{Loaded, Side};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct ViewAction(pub String);

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black"><rect x="1.5" y="1.5" width="13" height="13" rx="2"/><path d="M9 2v12h4l1-1V3l-1-1Z" fill="black"/></svg>"#;

impl Workbench {
    pub(super) fn secondary_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let bar = &self.secondary;
        let shown = self.shown_stack(Side::Secondary);
        let native = self.secondary_builtin();
        let at_left = self.side_right();
        let place = self.activity_bar();
        let count = self.places(Side::Secondary).len();
        // The icons or the auto hide setting take the place of the names.
        let names = place == ActivityBar::Side && !self.hides_bar(count);
        let glyphs = names && !self.secondary_labels();
        let icons = self.secondary_row(cx);
        let (above, below) = match place {
            ActivityBar::Bottom => (None, icons),
            _ => (icons, None),
        };
        let mut tabs = row()
            .id("secondary-views")
            .track_scroll(&bar.tabs)
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(14.));
        for view in self.view_locations.builtins_at(Side::Secondary) {
            let side = view.sidebar();
            let selected = native == Some(side);
            if !names && !selected {
                continue;
            }
            let title = view.title();
            let item = row()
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
                .when(selected && names, |s| {
                    s.border_b_1().border_color(rgb(colors.accent))
                })
                .hover(|s| s.text_color(rgb(colors.bright)))
                .child(div().min_w_0().truncate().child(title.to_uppercase()))
                .when_some(self.side_badge(side), |s, count| {
                    s.child(count_badge(count, colors))
                })
                .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                .on_click(cx.listener(move |app, _, w, cx| app.show_side(side, w, cx)));
            let id = view.container().to_owned();
            tabs = tabs.child(self.bar_item(item, id, Side::Secondary, cx));
        }
        for stack in self.stacks(Side::Secondary) {
            let selected = shown.as_ref().is_some_and(|shown| shown.id == stack.id);
            if !names && !(selected && native.is_none()) {
                continue;
            }
            let label = self.stack_heading(&stack);
            let owner = (stack.views.first())
                .filter(|view| Bottom::of_view(view).is_none())
                .and_then(|view| self.view_locations.contribution(view))
                .map(|view| format!(" · {}", view.extension_id));
            let mut tooltip = label.clone() + &owner.unwrap_or_default();
            for badge in (stack.views.iter()).filter_map(|view| self.view_badge(view)) {
                if !badge.tooltip.is_empty() {
                    tooltip = format!("{tooltip} - {}", badge.tooltip);
                }
            }
            let badge = Some(self.stack_badge(&stack)).filter(|count| *count > 0);
            let description = match self.view_locations.shown(&stack).as_slice() {
                [view] => self.view_description(view).cloned(),
                _ => None,
            };
            let id = stack.id;
            let place = id.clone();
            let item = row()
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
                .when(selected && names, |s| {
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
                .when_some(badge, |s, count| s.child(count_badge(count, colors)))
                .when_some(description, |s, text| {
                    s.child(
                        div()
                            .max_w(px(110.))
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child(text),
                    )
                })
                .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                .on_click(cx.listener(move |app, _, w, cx| app.show_stack(&id, w, cx)));
            tabs = tabs.child(self.bar_item(item, place, Side::Secondary, cx));
        }
        let actions = match (native, &shown) {
            (Some(side), _) => self.sidebar_actions(side, Side::Secondary, cx),
            (None, Some(stack)) => self.stack_actions(stack, Side::Secondary, cx),
            (None, None) => row(),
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.bar_menu(Side::Secondary, None, w, cx)),
            )
            .child(if glyphs {
                self.secondary_icons(cx)
            } else {
                tabs
            })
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
        } else if let Some(stack) = &shown {
            body = body
                .flex()
                .flex_col()
                .child(self.stack_body(stack, Side::Secondary, cx));
        } else {
            body = body
                .p(px(14.))
                .text_color(rgb(colors.dim))
                .text_size(px(12.))
                .child("No views");
        }
        let content = col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(above)
            .child(header)
            .child(body)
            .children(below);
        let edge = div()
            .id("secondary-edge")
            .w(px(4.))
            .flex_shrink_0()
            .map(|s| {
                if at_left {
                    s.border_r_1()
                } else {
                    s.border_l_1()
                }
            })
            .border_color(rgb(colors.border))
            .cursor_col_resize()
            .hover(|s| s.bg(rgb(colors.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.resizing = Some(Resize::Secondary)),
            );
        row()
            .items_stretch()
            .track_focus(&self.parts.secondary)
            .capture_any_mouse_down(cx.listener(|app, _, _, _| {
                app.note_view_focus(Side::Secondary);
            }))
            .w(px(bar.width))
            .flex_shrink_0()
            .min_h_0()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .map(|s| match at_left {
                true => s.child(content).child(edge),
                false => s.child(edge).child(content),
            })
    }

    /// Takes a container from one side bar to the other.
    pub(super) fn move_view_button(
        &self,
        container: &str,
        from: Side,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let (to, label, role, glyph) = match from {
            Side::Secondary => (
                Side::Primary,
                "Move View to Primary Side Bar",
                "arrow-left",
                icons::ARROW_LEFT,
            ),
            Side::Primary => (
                Side::Secondary,
                "Move View to Secondary Side Bar",
                "arrow-right",
                icons::ARROW_RIGHT,
            ),
            Side::Panel => return None,
        };
        let id = container.to_owned();
        let button = tool_button(("move-view", from as usize), label, cx)
            .child(icon(self.product_icons.get(role, glyph), 16., colors.text))
            .on_click(cx.listener(move |app, _, w, cx| app.move_container(&id, to, w, cx)));
        Some(button)
    }

    /// The buttons that a view and its extension have.
    pub(super) fn view_actions(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let bar = &self.secondary;
        let mut actions = row().gap(px(2.)).flex_shrink_0();
        if let Some(Loaded::Tree(ix)) = self.loaded_view(id) {
            let tree = &self.trees[ix].0;
            let button = |action: &'static str, label: &'static str, glyph: &'static [u8], role| {
                let tree_id = tree.id.clone();
                tool_button(SharedString::from(format!("{action}-{tree_id}")), label, cx)
                    .child(icon(self.product_icons.get(role, glyph), 16., colors.text))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(json!({"type":"treeAction","action":action,"id":tree_id}));
                    }))
            };
            let refresh = (!tree_row::has_button(tree, "refresh"))
                .then(|| button("refresh", "Refresh", icons::REFRESH, "refresh"));
            let collapse = tree.collapse_all.then(|| {
                button(
                    "collapseAll",
                    "Collapse All",
                    icons::COLLAPSE,
                    "collapse-all",
                )
            });
            actions = (actions.children(self.tree_buttons(tree, None, cx)))
                .children(refresh)
                .children(collapse);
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
