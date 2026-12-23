//! The views of a container, one above the other. Each has a header that
//! closes it, unless it is alone. The open ones share the room.
use super::*;
use crate::workbench::explorer::sections::HEADER;
use gpui_kit::component::native_menu::NativeMenu;
use view_locations::{Builtin, Loaded, PaneAction, Side, Stack};

const MISSING: &str = "There is no data provider registered that can provide view data.";

impl Workbench {
    pub(super) fn stack_body(&self, stack: &Stack, cx: &mut Context<Self>) -> Div {
        let layout = &self.view_locations;
        let shown = layout.shown(stack);
        if let [view] = shown.as_slice() {
            return self.pane_body(view, cx);
        }
        let open = layout.open(stack);
        let line = rgb(theme::palette(cx).border);
        let menu = stack.clone();
        let mut above: Option<&String> = None;
        let mut panes = Vec::new();
        for (ix, view) in shown.iter().enumerate() {
            let is_open = open.contains(view);
            let pane = self.pane(view, is_open, above.filter(|_| is_open), cx);
            panes.push(pane.when(ix > 0, |s| s.border_t_1().border_color(line)));
            if is_open {
                above = Some(view);
            }
        }
        col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .children(panes)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.stack_menu(&menu, None).show(event.position, w, cx);
                }),
            )
    }

    /// Which views of the container are shown, and what can be done with one.
    pub(in crate::workbench) fn stack_menu(&self, stack: &Stack, view: Option<&str>) -> NativeMenu {
        let act = |view: &str, make: fn(String) -> PaneAction| Box::new(make(view.to_owned()));
        let mut menu = NativeMenu::new();
        // The content of a built-in container always stays.
        let view = view.filter(|view| stack.views.iter().any(|other| other == view));
        let kind = Builtin::named(&stack.id);
        if let Some(view) = view {
            let title = format!("Hide '{}'", self.view_title(view));
            menu = menu
                .menu_with_disabled(title, !self.can_hide(view), act(view, PaneAction::Toggle))
                .separator();
        }
        if kind == Some(Builtin::Explorer) {
            menu = self.section_choices(menu);
        }
        if stack.views.len() > 1 || kind.is_some() {
            for other in &stack.views {
                let shown = !self.view_locations.hidden(other);
                menu = menu.menu_with_check(
                    self.view_title(other),
                    shown,
                    act(other, PaneAction::Toggle),
                );
            }
            menu = menu.separator();
        }
        if let Some(view) = view
            && let Some(choice) = self.view_move_choice(view)
        {
            let to = format!("Move to {}", choice.destination());
            menu = menu.menu(to, act(view, PaneAction::Move));
        }
        menu
    }

    pub(super) fn pane(
        &self,
        view: &str,
        open: bool,
        above: Option<&String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.pane_box(view, open, above, cx)
            .child(self.pane_header(view, open, cx))
            .when(open, |s| s.child(self.pane_body(view, cx)))
    }

    /// The outside of a view. Its upper edge sizes it and the one above.
    pub(super) fn pane_box(
        &self,
        view: &str,
        open: bool,
        above: Option<&String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = view.to_owned();
        let layout = &self.view_locations;
        let share = layout.share(view);
        let all = layout.panes.bounds.clone();
        let measure = gpui::canvas(
            {
                let id = id.clone();
                move |bounds, _, _| {
                    all.borrow_mut().insert(id.clone(), bounds);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let edge = above.map(|above| gpui::deferred(self.pane_edge(above, view, cx)));
        col()
            .id(SharedString::from(format!("pane-{view}")))
            .relative()
            .min_h(px(HEADER))
            .overflow_hidden()
            .map(|mut s| {
                if open {
                    // Every open view gets its share, whatever it contains.
                    let style = s.style();
                    style.flex_grow = Some(share);
                    style.flex_shrink = Some(1.);
                    style.flex_basis = Some(px(0.).into());
                } else {
                    s = s.flex_shrink_0();
                }
                s
            })
            .on_hover(cx.listener(move |app, hovered: &bool, _, cx| {
                app.view_locations.panes.point(&id, *hovered);
                cx.notify();
            }))
            .child(measure)
            .children(edge)
    }

    pub(super) fn pane_header(&self, view: &str, open: bool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let icons = &self.product_icons;
        let arrow = match open {
            true => icons.get("chevron-down", icons::CHEVRON_DOWN),
            false => icons.get("chevron-right", icons::CHEVRON_RIGHT),
        };
        let title = self.view_title(view);
        let badge = self.view_badge(view);
        let tip = badge.map_or(title.clone(), |badge| match badge.tooltip.as_str() {
            "" => title.clone(),
            text => format!("{title} - {text}"),
        });
        let focus = self.view_locations.panes.focus(view);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let focused = self.view_locations.panes.head.as_deref() == Some(view);
        let [click, keys, menu] = [0; 3].map(|_| view.to_owned());
        row()
            .relative()
            .h(px(HEADER))
            .flex_shrink_0()
            .pr(px(6.))
            .gap(px(3.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(focused, |s| s.border_color(rgb(ring)))
            .child(
                row()
                    .id(SharedString::from(format!("pane-head-{view}")))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(2.))
                    .gap(px(3.))
                    .cursor_pointer()
                    .when_some(focus, |s, focus| s.track_focus(&focus.head))
                    .on_key_down(cx.listener(move |app, event, w, cx| {
                        app.pane_key(&keys, event, w, cx);
                    }))
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(title.to_uppercase()).min_w_0().truncate())
                    .when_some(badge.map(|badge| badge.value), |s, count| {
                        s.child(count_badge(count, colors).ml(px(4.)))
                    })
                    .when_some(self.view_description(view).cloned(), |s, text| {
                        s.child(
                            div()
                                .ml(px(5.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(colors.dim))
                                .child(text),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .on_click(cx.listener(move |app, _, w, cx| app.toggle_pane(&click, w, cx))),
            )
            .when(open && self.pane_tools(view), |s| {
                s.child(self.view_actions(view, cx))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let stack = app.stack_of(&menu);
                    app.stack_menu(&stack, Some(&menu))
                        .show(event.position, w, cx);
                }),
            )
    }

    fn pane_edge(&self, above: &str, below: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let views = [above, below].map(str::to_owned);
        div()
            .id(SharedString::from(format!("pane-edge-{below}")))
            .absolute()
            .top(px(-2.))
            .left_0()
            .right_0()
            .h(px(5.))
            .cursor_row_resize()
            .hover(|s| s.bg(rgb(colors.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let [above, below] = &views;
                    app.start_pane_drag(above, below, f32::from(event.position.y));
                }),
            )
    }

    /// The arrow keys go from header to header, and open or close a view.
    fn pane_key(
        &mut self,
        view: &str,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let stack = self.stack_of(view);
        let open = !self.view_locations.collapsed(view);
        match event.keystroke.key.as_str() {
            "enter" | "space" => self.toggle_pane(view, w, cx),
            "left" if open => self.toggle_pane(view, w, cx),
            "right" if !open => self.toggle_pane(view, w, cx),
            key @ ("up" | "down") => {
                let mut shown = self.view_locations.shown(&stack);
                if let Some(kind) = Builtin::named(&stack.id).filter(|k| k.heading().is_some()) {
                    shown.insert(0, kind.content().to_owned());
                }
                let at = shown.iter().position(|other| other == view);
                let next = at.and_then(|at| match key {
                    "up" => at.checked_sub(1),
                    _ => Some(at + 1),
                });
                let next = next.and_then(|next| shown.get(next));
                if let Some(focus) = next.and_then(|view| self.view_locations.panes.focus(view)) {
                    w.focus(&focus.head, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn pane_body(&self, view: &str, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let body = col().flex_1().min_h_0().min_w_0().overflow_hidden();
        let focus = self
            .view_locations
            .panes
            .focus(view)
            .map(|focus| &focus.body);
        match self.loaded_view(view) {
            Some(Loaded::Page(ix)) => body.child(self.views[ix].panel.element()),
            Some(Loaded::Tree(ix)) => {
                let tree = self.extension_tree(ix, cx);
                body.when_some(focus.cloned(), |s, focus| {
                    s.track_focus(&focus)
                        .capture_any_mouse_down(move |_, w, cx| w.focus(&focus, cx))
                })
                .child(tree)
            }
            None => {
                let failed = self.view_locations.failed.contains(view);
                let id = view.to_owned();
                // Extensions can wait with the content until someone signs in.
                let tree = (self.view_locations.contribution(view)).is_some_and(|view| view.tree);
                if failed
                    && tree
                    && let Some(text) = self.empty_view(view, &[], cx)
                {
                    return body
                        .when_some(focus, |s, focus| s.track_focus(focus))
                        .child(text);
                }
                body.when_some(focus, |s, focus| s.track_focus(focus))
                    .child(
                        col()
                            .px(px(16.))
                            .py(px(8.))
                            .gap(px(8.))
                            .items_start()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(if failed {
                                MISSING
                            } else {
                                "Opening the view…"
                            })
                            .when(failed, |s| {
                                s.child(
                                    div()
                                        .id(SharedString::from(format!("retry-{view}")))
                                        .text_color(rgb(colors.link))
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        .child("Retry")
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.retry_view(&id, cx)
                                        })),
                                )
                                .child(button(
                                    "output",
                                    "Show Output",
                                    cx,
                                ))
                            }),
                    )
            }
        }
    }

    /// The buttons next to the title of the bar.
    pub(super) fn stack_actions(&self, stack: &Stack, side: Side, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let shown = self.view_locations.shown(stack);
        let mut actions = row().gap(px(2.)).flex_shrink_0();
        if let [view] = shown.as_slice() {
            if let Some(choice) = self.view_move_choice(view) {
                actions = actions.child(self.move_view_button(choice, side == Side::Secondary, cx));
            }
            actions = actions.child(self.view_actions(view, cx));
        }
        if stack.views.len() > 1 {
            let stack = stack.clone();
            actions = actions.child(
                tool_button(
                    SharedString::from(format!("views-{}", stack.id)),
                    "Views and More Actions…",
                    cx,
                )
                .child(icon(
                    self.product_icons.get("ellipsis", icons::ELLIPSIS),
                    16.,
                    colors.text,
                ))
                .on_click(cx.listener(
                    move |app, event: &gpui::ClickEvent, w, cx| {
                        app.stack_menu(&stack, None).show(event.position(), w, cx);
                    },
                )),
            );
        }
        actions
    }
}
