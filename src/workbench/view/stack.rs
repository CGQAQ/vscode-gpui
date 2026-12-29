//! The views of a container, one above the other or, in a wide panel, side by
//! side. Each has a header that closes it, unless it is alone. The open ones
//! share the room.
use super::*;
use crate::workbench::explorer::sections::HEADER;
use crate::workbench::locale::NativeMenu;
use view_locations::{Builtin, Inner, LEAST_WIDTH, Loaded, PaneAction, Side, Stack};

const MISSING: &str = "There is no data provider registered that can provide view data.";

impl Workbench {
    pub(super) fn stack_body(&self, stack: &Stack, side: Side, cx: &mut Context<Self>) -> Div {
        let body = self.stack_content(stack, side, cx);
        self.with_progress(body, &stack.id, cx)
    }

    fn stack_content(&self, stack: &Stack, side: Side, cx: &mut Context<Self>) -> Div {
        let layout = &self.view_locations;
        let shown = layout.shown(stack);
        let across = self.side_across(side);
        if let Some(view) = &layout.lone(stack) {
            let targets = self.pane_targets(&stack.id, Some(view), across, cx);
            let body = self.pane_body(view, cx).relative().children(targets);
            return body.children(self.noted(format!("alone-{view}")));
        }
        let open = layout.open(stack);
        let line = header_line(side, across, cx);
        let menu = stack.clone();
        let mut above: Option<&String> = None;
        let mut panes = Vec::new();
        for (ix, view) in shown.iter().enumerate() {
            let is_open = open.contains(view);
            let pane = self.pane(view, is_open, above.filter(|_| is_open), across, cx);
            panes.push(pane.when(ix > 0, |s| match across {
                true => s.border_l_1().border_color(line),
                false => s.border_t_1().border_color(line),
            }));
            if is_open {
                above = Some(view);
            }
        }
        let body = col().flex_1().min_h_0().overflow_hidden();
        let body = match across {
            // Many open views need more room than a narrow window has.
            true => body.child(
                div()
                    .id(SharedString::from(format!("panes-{}", stack.id)))
                    .flex()
                    .size_full()
                    .overflow_x_scroll()
                    .children(panes),
            ),
            false => body.children(panes),
        };
        body.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                app.stack_menu(&menu, None).show(event.position, w, cx);
            }),
        )
    }

    /// Which views of the container are shown, and what can be done with one.
    pub(in crate::workbench) fn stack_menu(&self, stack: &Stack, view: Option<&str>) -> NativeMenu {
        self.stack_menu_after(NativeMenu::new(), stack, view)
    }

    /// The same below what the menu has already.
    pub(in crate::workbench) fn stack_menu_after(
        &self,
        mut menu: NativeMenu,
        stack: &Stack,
        view: Option<&str>,
    ) -> NativeMenu {
        let act = |view: &str, make: fn(String) -> PaneAction| Box::new(make(view.to_owned()));
        // The content of a built-in container always stays.
        let own = |view: &str| self.view_locations.at_home(view).is_some();
        let view = view.filter(|view| stack.views.iter().any(|other| other == view) || own(view));
        let kind = Builtin::named(&stack.id);
        if let Some(view) = view {
            let title = format!("Hide '{}'", self.view_title(view));
            menu = menu
                .menu_with_disabled(title, !self.can_hide(view), act(view, PaneAction::Toggle))
                .separator();
        }
        for inner in kind.into_iter().flat_map(|kind| self.inner_choices(kind)) {
            let shown = !self.view_hidden(inner.view());
            menu =
                menu.menu_with_check(inner.title(), shown, act(inner.view(), PaneAction::Toggle));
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
            && self.view_locations.contribution(view).is_some()
            && !self.view_locations.fixed(view)
        {
            menu = menu.menu("Move View…", act(view, PaneAction::Move));
            if self.view_locations.moved_away(view) {
                menu = menu.menu("Reset Location", act(view, PaneAction::Reset));
            }
        }
        menu
    }

    pub(super) fn pane(
        &self,
        view: &str,
        open: bool,
        above: Option<&String>,
        across: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.pane_box(view, open, above, across, cx)
            .child(if across && !open {
                self.pane_strip(view, cx).into_any_element()
            } else {
                self.pane_header(view, open, cx).into_any_element()
            })
            .when(open, |s| s.child(self.pane_body(view, cx)))
            .children(self.pane_targets(&self.view_locations.place(view), Some(view), across, cx))
    }

    /// The outside of a view. Its first edge sizes it and the one before.
    pub(super) fn pane_box(
        &self,
        view: &str,
        open: bool,
        above: Option<&String>,
        across: bool,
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
        let edge = above.map(|above| gpui::deferred(self.pane_edge(above, view, across, cx)));
        col()
            .id(SharedString::from(format!("pane-{view}")))
            .key_context("FocusedView")
            .relative()
            .overflow_hidden()
            .map(|s| match (across, open) {
                (true, true) => s.min_w(px(LEAST_WIDTH)),
                (true, false) => s.w(px(HEADER)),
                (false, _) => s.min_h(px(HEADER)),
            })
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
        let count = Some(self.view_count(view)).filter(|count| *count > 0);
        let badge = self.view_badge(view);
        let tip = badge.map_or(title.clone(), |badge| match badge.tooltip.as_str() {
            "" => title.clone(),
            text => format!("{title} - {text}"),
        });
        let focus = self.view_locations.panes.focus(view);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let focused = self.view_locations.panes.head.as_deref() == Some(view);
        let [click, keys, menu] = [0; 3].map(|_| view.to_owned());
        header_colors(row(), self.view_locations.side(view), cx)
            .relative()
            .h(px(HEADER))
            .flex_shrink_0()
            .pr(px(6.))
            .gap(px(3.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(focused, |s| {
                s.border_color(rgb(ring)).child(self.parts.links.mark())
            })
            .child(
                row()
                    .id(SharedString::from(format!("pane-head-{view}")))
                    .named(Role::Button, title.clone())
                    .aria_expanded(open)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(2.))
                    .gap(px(3.))
                    .cursor_pointer()
                    .when_some(focus, |s, focus| {
                        let side = self.view_locations.side(view);
                        let place = self.parts.headings.add(side, &focus.head);
                        s.track_focus(&focus.head).relative().child(place)
                    })
                    .on_key_down(cx.listener(move |app, event, w, cx| {
                        app.pane_key(&keys, event, w, cx);
                    }))
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(cards::heading(&title)).min_w_0().truncate())
                    .when_some(count, |s, count| {
                        s.child(count_badge(count, colors).ml(px(4.)))
                    })
                    .when_some(self.view_description(view), |s, text| {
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
                    .tooltip_show_delay(tip_delay::delay())
                    .on_click(cx.listener(move |app, event, w, cx| {
                        app.pane_click(&click, event, w, cx);
                    }))
                    .map(|s| self.carried_view(s, view, cx)),
            )
            .when(open && self.pane_tools(view), |s| {
                let title = self.view_title(view);
                let tools = self.tool_row(format!("pane-{view}"), &title, cx, |cx| {
                    div().flex_shrink_0().child(self.view_actions(view, cx))
                });
                s.child(tools.when_some(focus, |s, focus| s.track_focus(&focus.tools)))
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

    /// A closed view beside others is a narrow column with its picture.
    fn pane_strip(&self, view: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let arrow = self
            .product_icons
            .get("chevron-right", icons::CHEVRON_RIGHT);
        let title = self.view_title(view);
        let focus = self.view_locations.panes.focus(view);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let focused = self.view_locations.panes.head.as_deref() == Some(view);
        let [click, keys, menu] = [0; 3].map(|_| view.to_owned());
        header_colors(col(), self.view_locations.side(view), cx)
            .id(SharedString::from(format!("pane-head-{view}")))
            .named(Role::Button, title.clone())
            .aria_expanded(false)
            .size_full()
            .items_center()
            .pt(px(2.))
            .gap(px(6.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(focused, |s| {
                (s.relative().border_color(rgb(ring))).child(self.parts.links.mark())
            })
            .cursor_pointer()
            .when_some(focus, |s, focus| {
                let side = self.view_locations.side(view);
                let place = self.parts.headings.add(side, &focus.head);
                s.track_focus(&focus.head).relative().child(place)
            })
            .on_key_down(cx.listener(move |app, event, w, cx| {
                app.pane_key(&keys, event, w, cx);
            }))
            .child(icon(arrow, 16., colors.icon))
            .child(self.view_art(view, cx).draw(16., colors.text, true))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, event, w, cx| {
                app.pane_click(&click, event, w, cx);
            }))
            .map(|s| self.carried_view(s, view, cx))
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

    fn pane_edge(
        &self,
        above: &str,
        below: &str,
        across: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let views = [above, below].map(str::to_owned);
        let middle = px(-self.sash_size() / 2.);
        let press = move |app: &mut Self,
                          event: &gpui::MouseDownEvent,
                          _: &mut Window,
                          cx: &mut Context<Self>| {
            cx.stop_propagation();
            match event.click_count {
                2 => app.even_panes(views.clone(), across),
                _ => app.start_pane_drag(views.clone(), across, event.position),
            }
            cx.notify();
        };
        let id = SharedString::from(format!("pane-edge-{below}"));
        self.edge(id, across, press, cx)
            .absolute()
            .map(|s| match across {
                // Pages cover what they are next to.
                true => (s.top_0().bottom_0().left(middle)).children(webview_cutout(cx)),
                false => s.left_0().right_0().top(middle),
            })
    }

    /// Enter and Space also count as a click when they are released, but
    /// `pane_key` has done its work by then.
    fn pane_click(
        &mut self,
        view: &str,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, gpui::ClickEvent::Keyboard(_)) {
            self.toggle_pane(view, w, cx);
        }
    }

    /// The arrow keys go from header to header, and open or close a view.
    fn pane_key(
        &mut self,
        view: &str,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stack = self.stack_of(view);
        if menu_key::opens(&event.keystroke) {
            cx.stop_propagation();
            let menu = self.stack_menu(&stack, Some(view));
            return self.open_menu(view, menu, w, cx);
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let open = !self.view_locations.collapsed(view);
        match event.keystroke.key.as_str() {
            "enter" | "space" => self.toggle_pane(view, w, cx),
            "left" if open => self.toggle_pane(view, w, cx),
            "right" if !open => self.toggle_pane(view, w, cx),
            key @ ("up" | "down") => {
                if let Some(next) = self.parts.headings.beside(key == "down", w) {
                    w.focus(&next, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn pane_body(&self, view: &str, cx: &mut Context<Self>) -> Div {
        let body = self.pane_content(view, cx);
        self.with_progress(body, view, cx)
    }

    fn pane_content(&self, view: &str, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let body = col().flex_1().min_h_0().min_w_0().overflow_hidden();
        let focus = self
            .view_locations
            .panes
            .focus(view)
            .map(|focus| &focus.body);
        let named = |body: Div| {
            let body = (body.id(SharedString::from(format!("pane-{view}"))))
                .named(Role::Group, self.view_title(view))
                .when_some(focus, |s, focus| s.track_focus(focus));
            col().flex_1().min_h_0().min_w_0().child(body)
        };
        if let Some(tab) = Bottom::of_view(view) {
            return named(self.tab_pane(tab, cx));
        }
        if let Some(inner) = Inner::of_view(view) {
            return body
                .when_some(focus, |s, focus| s.track_focus(focus))
                .child(self.inner_body(inner, cx));
        }
        match self.loaded_view(view) {
            Some(Loaded::Page(ix)) => body.child(self.views[ix].panel.element()),
            Some(Loaded::Tree(ix)) => {
                let tree = self.extension_tree(ix, cx);
                let rows = &self.trees[ix].0.rows;
                let pane = body
                    .id(SharedString::from(format!("pane-{view}")))
                    .rows(self.view_title(view), rows.len())
                    .when_some(focus.cloned(), |s, focus| {
                        s.track_focus(&focus)
                            .capture_any_mouse_down(move |_, w, cx| w.focus(&focus, cx))
                    })
                    .child(tree);
                col().flex_1().min_h_0().min_w_0().child(pane)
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
                    return named(body.child(text));
                }
                named(
                    body.child(
                        col()
                            .px(px(16.))
                            .py(px(8.))
                            .gap(px(8.))
                            .items_start()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(if failed {
                                say(MISSING)
                            } else {
                                "Opening the view…"
                            })
                            .when(failed, |s| {
                                let retry = div()
                                    .id(SharedString::from(format!("retry-{view}")))
                                    .text_color(rgb(colors.link))
                                    .cursor_pointer()
                                    .link("Retry", cx)
                                    .child(say("Retry"))
                                    .on_click(
                                        cx.listener(move |app, _, _, cx| app.retry_view(&id, cx)),
                                    );
                                let output = button("output", "Show Output", cx);
                                s.child(self.reachable(format!("retry-{view}"), retry, cx))
                                    .child(self.reachable(format!("output-{view}"), output, cx))
                            }),
                    ),
                )
            }
        }
    }

    /// A tab of the panel that shares a place or is in a side bar. Its buttons
    /// have a row of their own, unless they are beside the tabs.
    fn tab_pane(&self, tab: Bottom, cx: &mut Context<Self>) -> Div {
        let bounds = self.view_locations.panes.bounds.borrow();
        let height = (bounds.get(tab.view())).map_or(240., |bounds| bounds.size.height.into());
        drop(bounds);
        let buttons = self.tab_acts(tab) && self.header_tab() != Some(tab);
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .when(buttons, |s| {
                s.child(
                    row()
                        .h(px(28.))
                        .px(px(10.))
                        .flex_shrink_0()
                        .overflow_hidden()
                        .child(self.tool_row("panel-tab", tab.title(), cx, |cx| {
                            self.tab_actions(tab, cx).flex_1()
                        })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.tab_body(tab, height, cx)),
            )
    }

    /// Whether there are buttons for a container.
    pub(super) fn stack_acts(&self, stack: &Stack) -> bool {
        let layout = &self.view_locations;
        stack.views.len() > 1
            || layout.shown(stack).iter().any(|view| {
                Inner::of_view(view).is_some_and(|inner| inner != Inner::Repositories)
                    || matches!(self.loaded_view(view), Some(Loaded::Tree(_)))
                    || (layout.contribution(view)).is_some_and(|view| !view.actions.is_empty())
            })
    }

    /// The list of what a container can show, with the present choice.
    fn container_choice(&self, id: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        const TITLE: &str = "Switch Remote";
        let choices = &self.view_locations.container(id)?.choices;
        if choices.is_empty() {
            return None;
        }
        let colors = theme::palette(cx);
        let now = choices.iter().find(|choice| choice.chosen);
        let now = now.map_or("", |choice| &*choice.title);
        let name = roles::words([TITLE, now]);
        let now = if now.is_empty() { TITLE } else { now }.to_owned();
        let container = id.to_owned();
        let choice = row()
            .id("container-choice")
            .named(Role::ComboBox, name)
            .min_w_0()
            .max_w(px(150.))
            .h(px(22.))
            .pl(px(6.))
            .pr(px(3.))
            .gap(px(3.))
            .rounded(px(3.))
            .field(colors)
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .child(div().min_w_0().truncate().text_size(px(12.)).child(now))
            .child(icon(icons::CHEVRON_DOWN, 12., colors.sidebar_text))
            .tooltip(move |w, cx| Tooltip::new(TITLE).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_menu(TITLE, app.container_choices(&container), w, cx);
            }));
        Some(self.in_header(choice, cx))
    }

    pub(in crate::workbench) fn container_choices(&self, id: &str) -> NativeMenu {
        let choices = self.view_locations.container(id).map(|own| &own.choices);
        let choices = choices.into_iter().flatten();
        choices.fold(NativeMenu::new(), |menu, choice| {
            let act = PaneAction::Choose(choice.id.clone());
            menu.menu_with_check(choice.title.clone(), choice.chosen, Box::new(act))
        })
    }

    /// The buttons next to the title of the bar.
    pub(super) fn stack_actions(&self, stack: &Stack, side: Side, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut actions = row().gap(px(2.)).flex_shrink_0();
        actions = actions.children(self.container_choice(&stack.id, cx));
        if let Some(view) = &self.view_locations.lone(stack) {
            actions = actions.children(self.move_view_button(&stack.id, side, cx));
            actions = actions.child(self.view_actions(view, cx));
        }
        if stack.views.len() > 1 {
            let stack = stack.clone();
            let id = SharedString::from(format!("views-{}", stack.id));
            let more = tool_button(id, "Views and More Actions…", cx)
                .child(icon(
                    self.product_icons.get("ellipsis", icons::ELLIPSIS),
                    16.,
                    colors.icon,
                ))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    app.stack_menu(&stack, None).show(event.position(), w, cx);
                }));
            actions = actions.child(self.in_header(more, cx));
        }
        actions
    }
}
