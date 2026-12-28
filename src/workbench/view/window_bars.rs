//! The title bar and the status bar of another window. The title bar has what
//! belongs to the window, the status bar what belongs to its active editor.
use super::*;
use crate::workbench::{frame::bar::Bar, parts};

impl Workbench {
    /// Whether this window has the title bar that the app draws.
    pub(super) fn window_title_shown(&self, w: &Window) -> bool {
        Bar {
            visibility: self.frame.visibility,
            native: self.frame.native,
            full_screen: frame::screen::full(w),
            filled: self.frame.command_center || self.frame.layout,
            menus: false,
            called: false,
        }
        .is_shown()
    }

    pub(super) fn window_title_bar(&self, id: u64, w: &Window, cx: &mut Context<Self>) -> Div {
        let text = title_color("Foreground", w, cx);
        let compact = self.groups.is_compact(id);
        let native = self.frame.native;
        let center = |cx: &mut Context<Self>| match self.frame.command_center && !compact {
            true => row().flex_1().min_w_0().justify_center().children(
                self.command_center(id, w, cx)
                    .map(|center| self.with_path_menu(center, cx)),
            ),
            // The bar of the system has the title already.
            false => row()
                .flex_1()
                .min_w_0()
                .justify_center()
                .when(!native, |s| {
                    let title = self.window_title(self.active, w, cx);
                    let title = div().truncate().px(px(10.)).child(title);
                    s.child(self.with_path_menu(title, cx))
                }),
        };
        let in_title = self.editor_actions() == tab_style::Actions::Title;
        let content = |cx: &mut Context<Self>| {
            row()
                .h_full()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(rgb(text))
                .when(!native, |s| s.window_control_area(WindowControlArea::Drag))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|app, _, w, cx| app.title_bar_menu(w, cx)),
                )
                .child(center(cx))
                .when(in_title && self.active < self.tabs.len(), |s| {
                    let focus = self.binding_focus(w, cx);
                    let name = format!("window-editor-{id}");
                    s.child(self.tool_row(name, "Editor", cx, |cx| {
                        let tools = row().gap(px(3.)).mr(px(6.));
                        self.editor_tools(tools, 400., focus, cx)
                    }))
                })
                .child(self.tool_row(format!("window-{id}"), "Window", cx, |cx| {
                    row()
                        .flex_shrink_0()
                        .gap(px(3.))
                        .mr(px(6.))
                        .children(self.frame_buttons(id, cx))
                }))
        };
        row()
            .h(px(frame::bar::height(w)))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme::line(cx, "titleBar.border"))
            .bg(rgb(title_color("Background", w, cx)))
            // The editor keeps the keyboard.
            .on_any_mouse_down(|_, w, _| w.prevent_default())
            .children(self.lights_room(w))
            .children(self.app_icon(w, cx))
            .child(self.parts.links.titled(w, || content(cx)))
            .children(self.window_buttons(w, cx))
    }

    pub(super) fn window_status_bar(
        &self,
        bar: &parts::Bar,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (mut status, items) = self.status_frame(bar, w, cx);
        status = self.current_problem(status, &items, cx);
        let mut right = self.editor_items(&items, w, cx);
        self.language_status_items(&mut right, &items, cx);
        right.sort_by(|a, b| b.0.total_cmp(&a.0));
        status
            .child(spacer())
            .children(right.into_iter().map(|(_, item)| item))
            .when(self.is_metered(), |s| {
                s.child(self.metered_item(&items, cx))
            })
            .children(items.finish())
    }

    /// The middle of a title bar: the way back and forward, and the field that
    /// opens Quick Open. Together they are one stop for Tab.
    pub(super) fn command_center(
        &self,
        window: u64,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (center, navigation) = (self.frame.command_center, self.frame.navigation);
        let name = format!("command-center-{window}");
        (center || navigation).then(|| {
            let own = |id: &str| format!("{name}-{id}");
            let bar = self.tool_row(name.clone(), "Command Center", cx, |cx| {
                row()
                    .min_w_0()
                    .when(navigation, |s| {
                        let [back, forward] = self.navigation_buttons(cx);
                        s.child(self.in_header_as(own("back"), back.mr(px(1.)), cx))
                            .child(self.in_header_as(own("forward"), forward, cx))
                    })
                    .when(center, |s| {
                        let field = self.command_field(w, cx);
                        let share = self.share_button(cx);
                        s.child(self.in_header_as(own("search"), field, cx))
                            .children(share.map(|s| self.in_header_as(own("share"), s, cx)))
                    })
            });
            bar.min_w_0()
        })
    }

    /// The button beside the command center that shares something of the
    /// window.
    fn share_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let color = theme::palette(cx).text;
        self.shows_share().then(|| {
            let usual = icons::drawn('\u{eb14}');
            let glyph = self.product_icons.get("link-external", usual);
            tool_button("share-button", "Share...", cx)
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(|app, _, _, _| {
                    app.send(json!({"type":"command","id":"workbench.action.share"}));
                }))
        })
    }

    fn navigation_buttons(&self, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        let back = self.product_icons.get("arrow-left", icons::ARROW_LEFT);
        let forward = self.product_icons.get("arrow-right", icons::ARROW_RIGHT);
        [
            ("back", back, "Go Back"),
            ("forward", forward, "Go Forward"),
        ]
        .map(|(id, glyph, title)| {
            tool(id, glyph, title, cx).when(!self.can_navigate(id), |s| s.opacity(0.35))
        })
    }

    fn command_field(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let name = |on: &str, off: &str| {
            let part = if w.is_window_active() { on } else { off };
            format!("commandCenter.{part}")
        };
        let color = |name: &str, usual| theme::color(cx, name, colors.title, usual);
        let usual = title_color("Foreground", w, cx);
        let text = color(&name("foreground", "inactiveForeground"), usual);
        let lit = color("commandCenter.activeForeground", colors.bright);
        let lit_back = color("commandCenter.activeBackground", colors.command);
        let lit_line = theme::line(cx, "commandCenter.activeBorder");
        let label = self.center_label(w, cx);
        let tip = {
            let keys = self.palette_shortcut("workbench.action.quickOpen", "secondary-p", cx);
            let mut tip = format!("Search {}", self.workspace.project.name());
            if !keys.is_empty() {
                tip.push_str(&format!(" ({keys})"));
            }
            SharedString::from(tip + " — " + &self.window_title(self.active, w, cx))
        };
        row()
            .id("center-command")
            .named(
                Role::Button,
                match &*label {
                    "Search" => label.clone(),
                    label => roles::words(["Search", label]),
                },
            )
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            // A third of the window, as long as there is room.
            .w(px((f32::from(w.viewport_size().width) * 0.33).min(610.)))
            .min_w_0()
            .mx(px(10.))
            .gap(px(7.))
            .h(px(23.))
            .justify_center()
            .bg(rgb(colors.command))
            .border_1()
            .border_color(theme::line(cx, &name("border", "inactiveBorder")))
            .rounded(px(6.))
            .text_size(px(12.))
            .text_color(rgb(text))
            .cursor_pointer()
            .hover(|s| {
                s.bg(rgb(lit_back))
                    .text_color(rgb(lit))
                    .border_color(lit_line)
            })
            .child(icon(
                self.product_icons.get("search", icons::SEARCH),
                14.,
                text,
            ))
            .child(div().truncate().child(label))
            .on_click(cx.listener(|this, _, w, cx| {
                this.command(&Cmd("workbench.action.quickOpenWithModes"), w, cx)
            }))
    }

    /// Close the window of a button.
    pub(super) fn close_here(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.number_of(w) {
            Some(id) => self.leave_window(id, false, w, cx),
            None => self.request_close(w, cx),
        }
    }
}
