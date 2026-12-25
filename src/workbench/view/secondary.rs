use super::*;
use arrangement::ActivityBar;
use parts::run;
use view_locations::{Builtin, Inner, Loaded, Side, Stack};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct ViewAction(pub String);

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black"><rect x="1.5" y="1.5" width="13" height="13" rx="2"/><path d="M9 2v12h4l1-1V3l-1-1Z" fill="black"/></svg>"#;

impl Workbench {
    pub(super) fn secondary_sidebar(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let bar = &self.secondary;
        let shown = self.shown_stack(Side::Secondary);
        let native = self.secondary_builtin();
        let at_left = self.side_right();
        let place = self.activity_bar();
        let count = self.bar(Side::Secondary).len();
        // The icons or the auto hide setting take the place of the names.
        let names = place == ActivityBar::Side && !self.hides_bar(count);
        let glyphs = names && !self.secondary_labels();
        let icons = self.secondary_row(w, cx);
        let (above, below) = match place {
            ActivityBar::Bottom => (None, icons),
            _ => (icons, None),
        };
        let mut tabs = row()
            .id("secondary-views")
            .named(Role::TabList, "Secondary Side Bar Views")
            .track_scroll(&bar.tabs)
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(14.));
        let open = self.shown_place(Side::Secondary);
        let about = open.as_ref().map(|id| self.place_name(id));
        let about = about.unwrap_or_else(|| "Secondary Side Bar".to_owned());
        if names && !glyphs {
            let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
            let items = self.parts.others.draw(ring, 0., w);
            for id in self.bar(Side::Secondary) {
                let selected = open.as_ref() == Some(&id);
                let show = id.clone();
                let item = self.secondary_name(&id, selected, true, cx);
                let show = run(move |app, w, cx| app.show_stack(&show, w, cx));
                let item = items.known(id.clone(), item, show);
                tabs = tabs.child(self.bar_item(item, id, Side::Secondary, cx));
            }
            tabs = self.bar_keys(tabs, Side::Secondary, cx);
            tabs = tabs.relative().children(items.finish());
        } else if let Some(id) = open.filter(|_| !glyphs) {
            let title = self.secondary_name(&id, true, false, cx);
            tabs = tabs.child(self.bar_item(title, id, Side::Secondary, cx));
        }
        tabs = tabs.children(self.bar_rest(Side::Secondary, cx));
        let full = self.secondary_maximized();
        let header = row()
            .id("secondary-view-header")
            .h(px(35.))
            .flex_shrink_0()
            .pl(px(14.))
            .pr(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(theme::line(cx, "sideBarTitle.border"))
            .bg(theme::line(cx, "sideBarTitle.background"))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.bar_menu(Side::Secondary, None, w, cx)),
            )
            .child(if glyphs {
                self.secondary_icons(w, cx)
            } else {
                tabs
            })
            .child(self.tool_row("secondary", &about, cx, |cx| {
                let actions = match (native, &shown) {
                    (Some(side), _) => self.sidebar_actions(side, Side::Secondary, cx),
                    (None, Some(stack)) => self.stack_actions(stack, Side::Secondary, cx),
                    (None, None) => row(),
                };
                let (role, glyph, title) = match full {
                    true => ("screen-normal", '', "Restore Secondary Side Bar"),
                    false => ("screen-full", '', "Maximize Secondary Side Bar"),
                };
                let glyph = self.product_icons.get(role, icons::drawn(glyph));
                let maximize = self.fixed_tool(maximized::TOGGLE, glyph, title, cx);
                let close = tool_button("close-secondary", "Hide Secondary Side Bar", cx)
                    .child(icon(
                        self.product_icons.get("close", icons::CLOSE),
                        16.,
                        colors.text,
                    ))
                    .on_click(cx.listener(|app, _, w, cx| app.set_secondary(false, w, cx)));
                (actions.child(maximize)).child(self.in_header(close, cx))
            }));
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
                .flex()
                .flex_col()
                .child(self.empty_part(Side::Secondary, cx));
        }
        let content = col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(above)
            .child(header)
            .child(body)
            .children(below);
        row()
            .id("secondary-side-bar")
            .named(Role::Region, "Secondary Side Bar")
            .items_stretch()
            .track_focus(&self.parts.secondary)
            .capture_any_mouse_down(cx.listener(|app, _, _, _| {
                app.note_view_focus(Side::Secondary);
            }))
            .map(|s| match (full, at_left) {
                (true, _) => s.flex_1().min_w_0(),
                (false, true) => s.w(px(bar.width)).flex_shrink_0().border_r_1(),
                (false, false) => s.w(px(bar.width)).flex_shrink_0().border_l_1(),
            })
            .border_color(rgb(colors.border))
            .relative()
            .min_h_0()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .child(content)
            .when(!full && !self.is_modern(), |s| {
                let side = self.inner_side(Side::Secondary);
                s.child(card_view::at_side(self.secondary_edge(cx), side, 0.))
            })
    }

    pub(super) fn secondary_edge(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.sash("secondary-edge", true, cx)
            .children(webview_cutout(cx))
            .children(self.grip("secondary-edge", true, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event, w, cx| {
                    app.press_side_edge(Side::Secondary, event, w, cx);
                }),
            )
    }

    fn secondary_name(
        &self,
        id: &str,
        selected: bool,
        names: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let kind = Builtin::named(id);
        let stack = self.stack_named(id).unwrap_or_else(|| Stack::alone(id));
        let label = match kind {
            Some(kind) => kind.title().to_owned(),
            None => self.stack_heading(&stack),
        };
        let owner = (stack.views.first())
            .filter(|view| kind.is_none() && Bottom::of_view(view).is_none())
            .and_then(|view| self.view_locations.contribution(view))
            .map(|view| format!(" · {}", view.extension_id));
        let mut tooltip = label.clone() + &owner.unwrap_or_default();
        for badge in (stack.views.iter()).filter_map(|view| self.view_badge(view)) {
            if !badge.tooltip.is_empty() {
                tooltip = format!("{tooltip} - {}", badge.tooltip);
            }
        }
        let badge = match kind {
            Some(kind) => self.side_badge(kind.sidebar()),
            None => Some(self.stack_badge(&stack))
                .filter(|count| *count > 0 && self.view_locations.counts(id)),
        };
        let description = match self.view_locations.shown(&stack).as_slice() {
            [view] if kind.is_none() => self.view_description(view),
            _ => None,
        };
        let count = badge.map(|count| count.to_string());
        let spoken = roles::words([&*label, count.as_deref().unwrap_or_default()]);
        let open = id.to_owned();
        let title = theme::color(cx, "sideBarTitle.foreground", colors.sidebar, colors.text);
        let dim = theme::color(
            cx,
            "panelTitle.inactiveForeground",
            colors.sidebar,
            colors.dim,
        );
        let line = theme::line(cx, "panelTitle.activeBorder");
        row()
            .id(SharedString::from(format!("secondary-{id}")))
            .tab(spoken, selected)
            .h_full()
            .max_w(relative(1.))
            .gap(px(6.))
            .flex_shrink_0()
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(rgb(if selected { title } else { dim }))
            .when(selected && names, |s| s.border_b_1().border_color(line))
            .hover(|s| s.text_color(rgb(title)))
            .child(
                div()
                    .min_w_0()
                    .max_w(px(240.))
                    .truncate()
                    .child(cards::heading(&label)),
            )
            .when_some(badge, |s, count| s.child(bar_badge(count, colors)))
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
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, _, w, cx| app.show_stack(&open, w, cx)))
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
        Some(self.in_header(button, cx))
    }

    /// The buttons that a view and its extension have.
    pub(super) fn view_actions(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let drawn = &self.secondary.icons;
        let bar = self.toolbar(toolbars::VIEW, cx);
        // Whether a menu of the view has what is hidden.
        let mut has_menu = false;
        let mut actions = row().gap(px(2.)).flex_shrink_0();
        if let Some(inner) = Inner::of_view(id) {
            return actions.children(self.inner_tools(inner, cx));
        }
        if let Some(Loaded::Tree(ix)) = self.loaded_view(id) {
            let tree = &self.trees[ix].0;
            has_menu = (tree.actions.first()).is_some_and(|menu| !menu.context.is_empty());
            let own = self.tree_buttons(tree, None, Some(&bar), cx);
            let mut button = |action, label: &'static str, glyph: &'static [u8], role| {
                let tree_id = tree.id.clone();
                let id = SharedString::from(format!("{action}-{tree_id}"));
                let button = tool_button(id, label, cx)
                    .child(icon(self.product_icons.get(role, glyph), 16., colors.text))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(json!({"type":"treeAction","action":action,"id":tree_id}));
                    }));
                let name = format!("workbench.actions.treeView.{}.{action}", tree.id);
                let run = toolbars::ButtonAction::Tree {
                    action,
                    id: tree.id.clone(),
                };
                self.on_bar_as(&bar, &name, label, Some(Box::new(run)), button, cx)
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
            actions = (actions.children(own))
                .children(refresh.flatten())
                .children(collapse.flatten());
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
                    .and_then(|ch| drawn.get(&ch))
                else {
                    overflow.push((action.title.clone(), action.id.clone()));
                    continue;
                };
                visible += usize::from(!bar.hides(&action.id));
                let id = action.id.clone();
                let name = SharedString::from(format!("view-action-{}-{id}", view.view_id));
                let button = tool_button(name, action.title.clone(), cx)
                    .child(icon(
                        self.product_icons
                            .get(action.icon_id.as_deref().unwrap_or_default(), svg),
                        16.,
                        colors.text,
                    ))
                    .on_click(cx.listener(move |app, _, _, _| app.execute(&id)));
                let run = Box::new(ViewAction(action.id.clone()));
                let title = action.title.clone();
                let button = self.on_bar_as(&bar, &action.id, title, Some(run), button, cx);
                actions = actions.children(button);
            }
            if !overflow.is_empty() {
                has_menu = true;
                let bar = bar.clone();
                let name = SharedString::from(format!("more-actions-{}", view.view_id));
                let button = tool_button(name, "More Actions", cx)
                    .child(icon(
                        self.product_icons.get("ellipsis", icons::ELLIPSIS),
                        16.,
                        colors.text,
                    ))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        let mut menu = bar.above();
                        for (title, id) in &overflow {
                            menu = menu.menu(title.clone(), Box::new(ViewAction(id.clone())));
                        }
                        app.open_menu("view", menu, w, cx);
                    }));
                actions = actions.child(self.in_header(button, cx));
            }
        }
        if has_menu {
            return actions;
        }
        let button = self.hidden_button(&bar, "view-hidden", cx);
        actions.children(button)
    }
}
