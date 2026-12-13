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
        let mut tabs = row()
            .id("secondary-views")
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(14.));
        for view in &bar.views {
            let id = view.view_id.clone();
            let selected = Some(&id) == bar.selected.as_ref();
            let loaded = self.secondary_view(&id);
            let label = loaded
                .map(|v| v.title.as_str())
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
        if bar.chat || self.chat.opened {
            tabs = tabs.child(
                row()
                    .id("secondary-chat")
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(if bar.chat {
                        colors.sidebar_text
                    } else {
                        colors.dim
                    }))
                    .when(bar.chat, |s| {
                        s.border_b_1().border_color(rgb(colors.accent))
                    })
                    .hover(|s| s.text_color(rgb(colors.bright)))
                    .child("CHAT")
                    .on_click(cx.listener(|app, _, w, cx| app.open_chat(w, cx))),
            );
        }
        let mut actions = if bar.chat {
            self.chat_header(cx)
        } else {
            row().gap(px(2.)).flex_shrink_0()
        };
        if let Some(view) = bar
            .views
            .iter()
            .find(|v| Some(&v.view_id) == bar.selected.as_ref())
        {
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
                        SharedString::from(format!("view-action-{id}")),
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
                    tool_button("secondary-more", "More Actions", cx)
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
        let header = row()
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
        if bar.chat {
            body = body.child(self.chat_view(cx));
        } else if let Some(pane) = pane {
            body = body.child(pane.panel.element());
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
            body = body.child(
                col()
                    .p(px(18.))
                    .gap(px(12.))
                    .items_start()
                    .child("No extensions have contributed a view to the secondary side bar.")
                    .child(button("extensions", "Show Extensions", cx)),
            );
        }
        row()
            .items_stretch()
            .track_focus(&self.parts.secondary)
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
}
