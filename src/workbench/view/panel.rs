//! Keep command buttons and view switching reachable when docked vertically.
use super::*;
use activity_bar::{Art, Badge, Look, labels_title};
use arrangement::Alignment;
use gpui::App;
use panel_position::{Layout, Position};
use parts::{Container, PanelTab, run};
use view_locations::{Builtin, Side};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct Activate(pub PanelTab);

pub(super) fn glyph(icons: &file_icons::ProductIcons, tab: Bottom) -> &[u8] {
    let (view, name, glyph) = match tab {
        Bottom::Problems => ("markers-view-icon", "warning", '\u{ea6c}'),
        Bottom::Output => ("output-view-icon", "output", '\u{eb9d}'),
        Bottom::Debug => ("debug-console-view-icon", "debug-console", '\u{eb9b}'),
        Bottom::Terminal => ("terminal-view-icon", "terminal", '\u{ea85}'),
        Bottom::Comments => ("comments-view-icon", "comment-discussion", '\u{eac7}'),
        Bottom::Ports => ("ports-view-icon", "plug", '\u{eb2d}'),
        Bottom::Tasks => ("tasks-view-icon", "checklist", '\u{eab3}'),
        Bottom::TestResults => ("test-results-icon", "checklist", '\u{eab3}'),
        Bottom::Views => ("", "window", '\u{eb7f}'),
        Bottom::RefactorPreview => ("refactor-preview-view-icon", "lightbulb", '\u{ea61}'),
    };
    icons.get(view, icons.get(name, icons::drawn(glyph)))
}

impl Workbench {
    /// `place` is the container whose tab was clicked.
    pub(super) fn panel_menu(&self, place: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        let mut menu = match place {
            Some(id) => self.place_menu(id),
            None => NativeMenu::new(),
        };
        menu = self.bar_list(Side::Panel, menu);
        let active = self.panel_position();
        for (label, id, side) in Position::MENU {
            menu = menu.menu_with_check(label, side == active, Box::new(Cmd(id)));
        }
        menu = menu
            .menu(
                "Reset Panel Position and Size",
                Box::new(Cmd(panel_position::RESET)),
            )
            .separator()
            .submenu(
                "Align Panel",
                self.checked_menu(Alignment::MENU.map(|(label, id, _)| (label, id))),
            )
            .separator()
            .menu(
                labels_title(self.panel_labels()),
                Box::new(Cmd(arrangement::TOGGLE_PANEL_LABELS)),
            )
            .menu("Hide Panel", Box::new(Cmd("panel")));
        self.open_menu(place.unwrap_or("bar"), menu, w, cx);
    }

    /// The menu of a panel without room for names.
    fn choose_panel_tab(&self, w: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_panel_tab();
        let menu = (self.panel_containers().into_iter()).fold(NativeMenu::new(), |menu, tab| {
            let name = self.panel_tab_name(&tab);
            menu.menu_with_check(name, tab == shown, Box::new(Activate(tab)))
        });
        self.open_menu("tabs", menu, w, cx);
    }

    pub(in crate::workbench) fn panel_containers(&self) -> Vec<PanelTab> {
        let tab = |id: String| match Bottom::named(&id) {
            Some(tab) if self.view_locations.plain(tab) => PanelTab::Own(tab),
            _ => PanelTab::Views(id),
        };
        self.bar(Side::Panel).into_iter().map(tab).collect()
    }

    pub(in crate::workbench) fn shown_panel_tab(&self) -> PanelTab {
        match self.shown_place(Side::Panel) {
            Some(id) if self.bottom == Bottom::Views => PanelTab::Views(id),
            _ => PanelTab::Own(self.bottom),
        }
    }

    /// The views of the panel, or the first of its containers.
    pub(in crate::workbench) fn show_panel_views(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.view_locations.panel.clone() {
            return self.show_view(&view, false, w, cx);
        }
        let shown = self.shown_place(Side::Panel);
        match shown.or_else(|| self.first_place(Side::Panel)) {
            Some(id) => self.show_stack(&id, w, cx),
            None => {
                self.bottom_visible = true;
                w.focus(&self.parts.panel, cx);
                cx.notify();
            }
        }
    }

    pub(in crate::workbench) fn show_panel_tab(
        &mut self,
        tab: &PanelTab,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match tab {
            PanelTab::Own(tab) => self.show_bottom(*tab, w, cx),
            PanelTab::Views(id) => self.show_stack(id, w, cx),
        }
    }

    pub(in crate::workbench) fn panel_tab_name(&self, tab: &PanelTab) -> String {
        match tab {
            PanelTab::Own(tab) => tab.title().to_owned(),
            PanelTab::Views(id) => self.place_name(id),
        }
    }

    pub(in crate::workbench) fn panel_tab_badge(&self, tab: &PanelTab) -> Option<u64> {
        let id = match tab {
            PanelTab::Own(tab) => tab.container(),
            PanelTab::Views(id) => id,
        };
        if !self.view_locations.counts(id) {
            return None;
        }
        let count = match tab {
            PanelTab::Own(tab) => self.tab_badge(*tab),
            PanelTab::Views(id) => match Builtin::named(id) {
                Some(kind) => return self.side_badge(kind.sidebar()),
                None => self
                    .stack_named(id)
                    .map_or(0, |stack| self.stack_badge(&stack)),
            },
        };
        (count > 0).then_some(count)
    }

    /// The name of a tab with what is drawn beside it.
    fn panel_words(&self, tab: &PanelTab) -> String {
        let count = self.panel_tab_badge(tab).unwrap_or_default() as usize;
        let count = match tab {
            PanelTab::Own(Bottom::Problems) => roles::counted(count, "problem"),
            PanelTab::Own(Bottom::Tasks) if self.tasks.busy() => "busy".to_owned(),
            _ if count > 0 => count.to_string(),
            _ => String::new(),
        };
        roles::words([self.panel_tab_name(tab), count])
    }

    fn panel_tab_look(&self, tab: &PanelTab, cx: &App) -> Look<'_> {
        let id = match tab {
            PanelTab::Views(id) => {
                return match Builtin::named(id) {
                    Some(kind) => self.container_look(&Container::Side(kind.sidebar()), cx),
                    None => self.stack_look(id, cx),
                };
            }
            PanelTab::Own(id) => *id,
        };
        Look {
            title: self.panel_tab_name(tab),
            art: Art::Glyph(glyph(&self.product_icons, id).into()),
            badge: self.panel_tab_badge(tab).map(Badge::Count),
        }
    }

    /// The container that the panel shows if it is no tab of its own.
    pub(super) fn panel_stack(&self, cx: &mut Context<Self>) -> Div {
        let body = col().size_full();
        if let Some(kind) = self.shown_builtin(Side::Panel) {
            return body.child(self.side_body(kind.sidebar(), cx).1);
        }
        match self.shown_stack(Side::Panel) {
            Some(stack) => body.child(self.stack_body(&stack, Side::Panel, cx)),
            None => body.child(self.empty_part(Side::Panel, cx)),
        }
    }

    /// Where a tab of the panel takes other views.
    fn tab_targets(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let tab = self.bottom;
        if tab == Bottom::Views {
            return vec![];
        }
        let across = self.side_across(Side::Panel);
        self.pane_targets(tab.container(), Some(tab.view()), across, cx)
    }

    /// The tab whose buttons are beside the names of the panel.
    pub(super) fn header_tab(&self) -> Option<Bottom> {
        if self.bottom != Bottom::Views {
            return Some(self.bottom);
        }
        let stack = self.shown_stack(Side::Panel)?;
        match self.view_locations.shown(&stack).as_slice() {
            [view] => Bottom::of_view(view),
            _ => None,
        }
    }

    pub(super) fn tab_acts(&self, tab: Bottom) -> bool {
        match tab {
            Bottom::Output | Bottom::Debug => true,
            Bottom::Terminal => self.active_terminal().is_some(),
            Bottom::Tasks => self.tasks.label().is_some(),
            Bottom::TestResults => !self.results.runs.is_empty(),
            Bottom::RefactorPreview => self.refactoring(),
            Bottom::Problems | Bottom::Comments | Bottom::Ports | Bottom::Views => false,
        }
    }

    fn panel_tabs(&self, compact: bool, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let tabs = (row().relative().flex_1().min_w_0().overflow_hidden())
            .id("panel-bar")
            .named(Role::TabList, "Panel Views")
            .child(self.strip_room());
        let bright = theme::color(
            cx,
            "panelTitle.activeForeground",
            colors.panel,
            colors.bright,
        );
        let dim = theme::color(
            cx,
            "panelTitle.inactiveForeground",
            colors.panel,
            colors.dim,
        );
        let line = theme::line(cx, "panelTitle.activeBorder");
        let tabs = self.bar_keys(tabs, Side::Panel, cx);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let items = self.parts.tabs.draw(ring, 0., w);
        let names = self.panel_labels();
        let shown = self.shown_panel_tab();
        if compact && !self.panel_containers().is_empty() {
            let look = self.panel_tab_look(&shown, cx);
            let mut title = if names {
                self.panel_tab_name(&shown).to_uppercase()
            } else {
                String::new()
            };
            if let Some(count) = look.badge.and_then(Badge::count) {
                title.push_str(&format!("  {count}"));
            }
            let place = self.shown_place(Side::Panel).unwrap_or_default();
            let marked = self.parts.links.bar == Some(Side::Panel);
            let choose = run(|app, w, cx| app.choose_panel_tab(w, cx));
            return tabs.child(
                items.known(
                    place,
                    row()
                        .id("select-panel-view")
                        .named(
                            Role::Button,
                            format!("{}, Switch Panel View", self.panel_words(&shown)),
                        )
                        .when(marked, |s| s.relative().child(self.parts.links.mark()))
                        .h(px(24.))
                        .gap(px(6.))
                        .min_w_0()
                        .cursor_pointer()
                        .text_size(px(11.))
                        .border_b_1()
                        .border_color(line)
                        .text_color(rgb(bright))
                        .when(!names, |s| s.child(look.art.draw(16., bright, true)))
                        .child(div().min_w_0().truncate().child(title.trim().to_owned()))
                        .child(icon(
                            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                            14.,
                            colors.icon,
                        ))
                        .tooltip(|w, cx| Tooltip::new("Switch Panel View").build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|app, _, w, cx| {
                                cx.stop_propagation();
                                let place = app.shown_place(Side::Panel);
                                app.panel_menu(place.as_deref(), w, cx);
                            }),
                        )
                        .on_click(cx.listener(|app, _, w, cx| app.choose_panel_tab(w, cx))),
                    choose,
                ),
            );
        }
        let gap = if names { 22. } else { 10. };
        let mut labels = row().id("panel-tabs").min_w_0().gap(px(gap));
        let [fits, rest] = self.strip_tabs();
        for tab in fits {
            let selected = shown == tab;
            let name = self.panel_tab_name(&tab);
            let Look { title, art, badge } = self.panel_tab_look(&tab, cx);
            let views = matches!(tab, PanelTab::Views(_));
            let place = match &tab {
                PanelTab::Own(tab) => tab.container().to_owned(),
                PanelTab::Views(id) => id.clone(),
            };
            let open = tab.clone();
            let show = run(move |app, w, cx| app.show_panel_tab(&open, w, cx));
            let id = match &tab {
                PanelTab::Own(tab) => format!("panel-{tab:?}"),
                PanelTab::Views(id) => format!("panel-{id}"),
            };
            let item = row()
                .id(SharedString::from(id))
                .tab(self.panel_words(&tab), selected)
                .h(px(24.))
                .flex_shrink_0()
                .gap(px(6.))
                .text_size(px(11.))
                .cursor_pointer()
                .text_color(rgb(if selected { bright } else { dim }))
                .hover(|s| s.text_color(rgb(bright)))
                .border_b_1()
                .border_color(gpui::transparent_black())
                .when(selected, |s| s.border_color(line))
                .map(|s| {
                    let busy = tab == PanelTab::Own(Bottom::Tasks) && self.tasks.busy();
                    if names {
                        let mark = if busy { " ●" } else { "" };
                        return s.child(name.to_uppercase() + mark);
                    }
                    let tint = if selected { bright } else { dim };
                    s.px(px(4.))
                        .child(art.draw(16., tint, selected))
                        .when(busy, |s| s.child("●"))
                })
                // A name says enough, unless there is a badge to explain.
                .when(!names || views, |s| {
                    s.tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                })
                .children(badge.map(|badge| match badge {
                    Badge::Count(count) => panel_badge(count, cx),
                    Badge::Clock => self.drawn_badge(badge, colors),
                }))
                .on_click(cx.listener(move |app, _, w, cx| app.show_panel_tab(&tab, w, cx)));
            let item = items.known(place.clone(), item, show);
            labels = labels.child(self.bar_item(item, place, Side::Panel, cx));
        }
        if !rest.is_empty() {
            let more = run(|app, w, cx| app.open_menu(strip::BUTTON, app.strip_menu(), w, cx));
            labels = labels.child(items.known(strip::BUTTON, self.strip_button(cx), more));
        }
        tabs.child(labels)
            .children(self.bar_rest(Side::Panel, cx))
            .children(items.finish())
    }

    pub(super) fn panel_header(
        &self,
        width: f32,
        actions: Stateful<Div>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Icons take less room than names.
        let compact = width < if self.panel_labels() { 740. } else { 560. };
        let tab = self.header_tab();
        let controls = match tab {
            Some(tab) => self.tab_acts(tab),
            None => match self.shown_stack(Side::Panel) {
                Some(stack) => self.stack_acts(&stack),
                None => self.shown_builtin(Side::Panel).is_some(),
            },
        };
        let mut bar = row()
            .h(px(35.))
            .pl(px(if compact { 12. } else { 18. }))
            .pr(px(8.))
            .gap(px(4.))
            .flex_shrink_0()
            .child(self.panel_tabs(compact, w, cx));
        let mut second = None;
        if tab.is_none() && controls {
            // These are few enough to stay beside the name.
            bar = bar.child(actions.max_w(px(width * 0.46)));
        } else if compact {
            if controls {
                second = Some(row().h(px(28.)).px(px(10.)).child(actions.flex_1()));
            }
        } else if controls {
            bar = bar.child(actions.max_w(px(width * 0.46)));
        }
        let colors = theme::palette(cx);
        col()
            .flex_shrink_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme::line(cx, "panelTitle.border"))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.panel_menu(None, w, cx)),
            )
            .child(bar.child(self.tool_row("panel", "Panel", cx, |cx| {
                let place = tool_button("panel-position", "Panel Position", cx)
                    .child(icon(
                        self.product_icons.get("ellipsis", icons::ELLIPSIS),
                        16.,
                        colors.icon,
                    ))
                    .on_click(cx.listener(|app, _, w, cx| app.panel_menu(None, w, cx)));
                let bar = row().flex_shrink_0().gap(px(4.));
                bar.child(self.in_header(place, cx))
                    .when(self.can_maximize(), |s| {
                        let full = self.panel_maximized();
                        let (name, glyph, title) = match full {
                            true => ("screen-normal", '\u{eb4d}', "Restore Panel"),
                            false => ("screen-full", '\u{eb4c}', "Maximize Panel"),
                        };
                        let glyph = self.product_icons.get(name, icons::drawn(glyph));
                        s.child(self.fixed_tool(arrangement::MAXIMIZE, glyph, title, cx))
                    })
                    .child(self.fixed_tool(
                        "panel",
                        self.product_icons.get("close", icons::CLOSE),
                        "Close Panel",
                        cx,
                    ))
            })))
            .children(second)
    }

    pub(super) fn panel_frame(
        &self,
        layout: Layout,
        header: Div,
        body: gpui::AnyElement,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let vertical = layout.position.vertical();
        let edge = self
            .sash("panel-edge", vertical, cx)
            .absolute()
            .map(|s| match vertical {
                true => s.top_0().bottom_0(),
                false => s.left_0().right_0(),
            })
            .map(|s| match layout.position {
                Position::Left => s.right_0(),
                Position::Right => s.left_0(),
                Position::Top => s.bottom_0(),
                Position::Bottom => s.top_0(),
            })
            .occlude()
            .children(webview_cutout(cx))
            .children(self.grip("panel-edge", vertical, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let pointer = [f32::from(e.position.x), f32::from(e.position.y)];
                    app.resizing = Some(Resize::Panel(layout.drag(pointer)));
                }),
            );
        let name = self.panel_words(&self.shown_panel_tab());
        col()
            .id("panel-region")
            .named(Role::Region, format!("Panel, {name}"))
            .track_focus(&self.parts.panel)
            .capture_any_mouse_down(cx.listener(|app, _, _, _| {
                if app.bottom == Bottom::Views {
                    app.note_view_focus(Side::Panel);
                }
            }))
            .map(|s| match layout.position {
                Position::Left => s.w(px(layout.panel[0])).border_r_1(),
                Position::Right => s.w(px(layout.panel[0])).border_l_1(),
                Position::Top => s.h(px(layout.panel[1])).border_b_1(),
                Position::Bottom => s.h(px(layout.panel[1])).border_t_1(),
            })
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex_shrink_0()
            .relative()
            .bg(rgb(colors.panel))
            .border_color(theme::line(cx, "panel.border"))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .relative()
                    .child(body)
                    .children(self.tab_targets(cx)),
            )
            .when(!layout.maximized, |s| s.child(edge))
    }
}
