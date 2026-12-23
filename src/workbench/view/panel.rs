//! Keep command buttons and view switching reachable when docked vertically.
use super::*;
use activity_bar::labels_title;
use arrangement::Alignment;
use gpui_kit::component::native_menu::NativeMenu;
use panel_position::{Layout, Position};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct Activate(pub Bottom);

const TABS: [(Bottom, &str); 7] = [
    (Bottom::Problems, "Problems"),
    (Bottom::Output, "Output"),
    (Bottom::Debug, "Debug Console"),
    (Bottom::Terminal, "Terminal"),
    (Bottom::Comments, "Comments"),
    (Bottom::Tasks, "Tasks"),
    (Bottom::TestResults, "Test Results"),
];

fn glyph(icons: &file_icons::ProductIcons, tab: Bottom) -> &[u8] {
    let (view, name, glyph) = match tab {
        Bottom::Problems => ("markers-view-icon", "warning", '\u{ea6c}'),
        Bottom::Output => ("output-view-icon", "output", '\u{eb9d}'),
        Bottom::Debug => ("debug-console-view-icon", "debug-console", '\u{eb9b}'),
        Bottom::Terminal => ("terminal-view-icon", "terminal", '\u{ea85}'),
        Bottom::Comments => ("comments-view-icon", "comment-discussion", '\u{eac7}'),
        Bottom::Tasks => ("tasks-view-icon", "checklist", '\u{eab3}'),
        Bottom::TestResults => ("test-results-icon", "checklist", '\u{eab3}'),
    };
    icons.get(view, icons.get(name, icons::drawn(glyph)))
}

impl Workbench {
    pub(super) fn panel_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        let mut menu = NativeMenu::new();
        let active = self.panel_position();
        for (label, id, side) in Position::MENU {
            menu = menu.menu_with_check(label, side == active, Box::new(Cmd(id)));
        }
        menu.menu(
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
        .menu("Hide Panel", Box::new(Cmd("panel")))
        .show(w.mouse_position(), w, cx);
    }

    pub(in crate::workbench) fn panel_views(&self) -> Vec<Bottom> {
        let views = TABS.into_iter().map(|(view, _)| view);
        views
            .filter(|view| self.panel_tab_available(*view))
            .collect()
    }

    fn panel_tab_available(&self, tab: Bottom) -> bool {
        match tab {
            _ if self.bottom == tab => true,
            Bottom::Comments => !self.comments.data.controllers.is_empty(),
            Bottom::TestResults => !self.results.runs.is_empty(),
            _ => true,
        }
    }

    fn panel_tabs(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let tabs = row().flex_1().min_w_0().overflow_hidden();
        let names = self.panel_labels();
        let icon_of = |tab, tint| icon(glyph(&self.product_icons, tab), 16., tint);
        if compact {
            let name = TABS.iter().find(|(tab, _)| *tab == self.bottom).unwrap().1;
            let mut title = if names {
                name.to_uppercase()
            } else {
                String::new()
            };
            if self.bottom == Bottom::Problems && !self.problems.is_empty() {
                title.push_str(&format!("  {}", self.problem_view.rows.total()));
            }
            return tabs.child(
                row()
                    .id("select-panel-view")
                    .h(px(24.))
                    .gap(px(6.))
                    .min_w_0()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .border_b_1()
                    .border_color(rgb(colors.accent))
                    .when(!names, |s| s.child(icon_of(self.bottom, colors.bright)))
                    .child(div().min_w_0().truncate().child(title.trim().to_owned()))
                    .child(icon(
                        self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                        14.,
                        colors.text,
                    ))
                    .tooltip(|w, cx| Tooltip::new("Switch Panel View").build(w, cx))
                    .on_click(cx.listener(|app, _, w, cx| {
                        let mut menu = NativeMenu::new();
                        for (tab, label) in TABS {
                            if app.panel_tab_available(tab) {
                                menu = menu.menu_with_check(
                                    label,
                                    app.bottom == tab,
                                    Box::new(Activate(tab)),
                                );
                            }
                        }
                        menu.show(w.mouse_position(), w, cx);
                    })),
            );
        }
        let mut labels = row()
            .id("panel-tabs")
            .min_w_0()
            .gap(px(if names { 22. } else { 10. }))
            .overflow_x_scroll();
        for (i, (tab, title)) in TABS
            .into_iter()
            .enumerate()
            .filter(|(_, (tab, _))| self.panel_tab_available(*tab))
        {
            let selected = self.bottom == tab;
            labels = labels.child(
                row()
                    .id(("bottom", i))
                    .h(px(24.))
                    .flex_shrink_0()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .cursor_pointer()
                    .text_color(rgb(if selected { colors.bright } else { colors.dim }))
                    .border_b_1()
                    .border_color(rgb(if selected {
                        colors.accent
                    } else {
                        colors.chrome
                    }))
                    .map(|s| {
                        let busy = tab == Bottom::Tasks && self.tasks.busy();
                        if names {
                            let mark = if busy { " ●" } else { "" };
                            return s.child(title.to_uppercase() + mark);
                        }
                        let tint = if selected { colors.bright } else { colors.dim };
                        s.px(px(4.))
                            .child(icon_of(tab, tint))
                            .when(busy, |s| s.child("●"))
                            .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    })
                    .when(tab == Bottom::Problems && !self.problems.is_empty(), |s| {
                        s.child(
                            div()
                                .bg(rgb(colors.accent))
                                .rounded_full()
                                .px(px(4.))
                                .child(self.problem_view.rows.total().to_string()),
                        )
                    })
                    .on_click(cx.listener(move |this, _, w, cx| this.show_bottom(tab, w, cx))),
            );
        }
        tabs.child(labels)
    }

    pub(super) fn panel_header(&self, width: f32, actions: Div, cx: &mut Context<Self>) -> Div {
        // Icons take less room than names.
        let compact = width < if self.panel_labels() { 740. } else { 560. };
        let controls = match self.bottom {
            Bottom::Output | Bottom::Debug => true,
            Bottom::Terminal => self.active_terminal().is_some(),
            Bottom::Tasks => self.tasks.label().is_some(),
            Bottom::TestResults => !self.results.runs.is_empty(),
            Bottom::Problems | Bottom::Comments => false,
        };
        let mut bar = row()
            .h(px(35.))
            .pl(px(if compact { 12. } else { 18. }))
            .pr(px(8.))
            .gap(px(4.))
            .flex_shrink_0()
            .child(self.panel_tabs(compact, cx));
        let mut second = None;
        if compact {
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.panel_menu(w, cx)),
            )
            .child(
                bar.child(
                    tool_button("panel-position", "Panel Position", cx)
                        .child(icon(
                            self.product_icons.get("ellipsis", icons::ELLIPSIS),
                            16.,
                            colors.text,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| app.panel_menu(w, cx))),
                )
                .when(self.can_maximize(), |s| {
                    let full = self.panel_maximized();
                    let (name, glyph, title) = match full {
                        true => ("screen-normal", '\u{eb4d}', "Restore Panel"),
                        false => ("screen-full", '\u{eb4c}', "Maximize Panel"),
                    };
                    let glyph = self.product_icons.get(name, icons::drawn(glyph));
                    s.child(tool(arrangement::MAXIMIZE, glyph, title, cx))
                })
                .child(tool(
                    "panel",
                    self.product_icons.get("close", icons::CLOSE),
                    "Close Panel",
                    cx,
                )),
            )
            .children(second)
    }

    pub(super) fn panel_frame(
        &self,
        layout: Layout,
        header: Div,
        body: gpui::AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let vertical = layout.position.vertical();
        let edge = div()
            .id("panel-edge")
            .absolute()
            .map(|s| {
                if vertical {
                    s.top_0().bottom_0().w(px(4.)).cursor_col_resize()
                } else {
                    s.left_0().right_0().h(px(4.)).cursor_row_resize()
                }
            })
            .map(|s| match layout.position {
                Position::Left => s.right_0(),
                Position::Right => s.left_0(),
                Position::Top => s.bottom_0(),
                Position::Bottom => s.top_0(),
            })
            .occlude()
            .hover(|s| s.bg(rgb(colors.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let pointer = [f32::from(e.position.x), f32::from(e.position.y)];
                    app.resizing = Some(Resize::Panel(layout.drag(pointer)));
                }),
            );
        col()
            .track_focus(&self.parts.panel)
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
            .border_color(rgb(colors.border))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(body),
            )
            .when(!layout.maximized, |s| s.child(edge))
    }
}
