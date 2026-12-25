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
        let center = match self.frame.command_center && !compact {
            true => row()
                .flex_1()
                .min_w_0()
                .justify_center()
                .when(self.frame.navigation, |s| {
                    s.child(self.navigation_buttons(cx))
                })
                .child(self.command_center(w, cx)),
            // The bar of the system has the title already.
            false => row()
                .flex_1()
                .min_w_0()
                .justify_center()
                .when(!native, |s| {
                    let title = self.window_title(self.active, w, cx);
                    s.child(div().truncate().px(px(10.)).child(title))
                }),
        };
        let in_title = self.editor_actions() == tab_style::Actions::Title;
        let content = row()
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
            .child(center)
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
            }));
        row()
            .h(px(frame::bar::HEIGHT))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme::line(cx, "titleBar.border"))
            .bg(rgb(title_color("Background", w, cx)))
            // The editor keeps the keyboard.
            .on_any_mouse_down(|_, w, _| w.prevent_default())
            .children(self.app_icon(w, cx))
            .child(content)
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

    pub(super) fn navigation_buttons(&self, cx: &mut Context<Self>) -> Div {
        let back = self.product_icons.get("arrow-left", icons::ARROW_LEFT);
        let forward = self.product_icons.get("arrow-right", icons::ARROW_RIGHT);
        let dim = |id| !self.can_navigate(id);
        row()
            .gap(px(1.))
            .child(tool("back", back, "Go Back", cx).when(dim("back"), |s| s.opacity(0.35)))
            .child(
                tool("forward", forward, "Go Forward", cx)
                    .when(dim("forward"), |s| s.opacity(0.35)),
            )
    }

    /// The field in the middle of a title bar that opens Quick Open.
    pub(super) fn command_center(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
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
        let project = self.workspace.project.name();
        row()
            .id("center-command")
            .named(Role::Button, roles::words(["Search", &project]))
            .w(relative(0.39))
            .max_w(px(610.))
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
            .child(div().truncate().child(match project.is_empty() {
                true => "Search".to_owned(),
                false => project,
            }))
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
