//! The tabs and buttons of a separate editor window.
use super::*;
use crate::workbench::detached::{COMPACT_OFF, COMPACT_ON, RETURN, shell::Shell};
use crate::workbench::frame::on_top;

impl Shell {
    fn tab(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let tab = &self.tabs[index];
        let (id, active) = (tab.id, Some(tab.id) == self.shown && !self.choosing);
        let tip = if tab.moved {
            "Return to Main Window"
        } else {
            "Close"
        };
        let button = tool_button(("leave", index), tip, cx)
            .size(px(20.))
            .when(!active && !tab.dirty, |s| {
                s.invisible().group_hover("window-tab", |s| s.visible())
            })
            .child(if tab.dirty {
                icon(icons::CIRCLE_FILLED, 9., colors.tab_text)
            } else {
                icon(icons::CLOSE, 14., colors.text)
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.leave(id, cx);
            }));
        row()
            .id(("window-tab", index))
            .tab(
                roles::words([&*tab.title, if tab.dirty { "modified" } else { "" }]),
                active,
            )
            .group("window-tab")
            .relative()
            .h_full()
            .flex_shrink_0()
            .max_w(px(260.))
            .pl(px(10.))
            .pr(px(5.))
            .gap(px(6.))
            .cursor_pointer()
            .border_r_1()
            .border_color(rgb(colors.border))
            .text_color(rgb(if active { colors.tab_text } else { colors.dim }))
            .bg(rgb(if active {
                colors.tab
            } else {
                colors.inactive_tab
            }))
            .when(!active, |s| s.hover(|s| s.bg(rgb(colors.hover))))
            .children(theme::frame(colors, 4., active, "window-tab"))
            .when(active, |s| {
                s.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(1.))
                        .bg(rgb(colors.accent)),
                )
            })
            .child(div().min_w_0().truncate().child(tab.title.clone()))
            .child(button)
            .on_click(cx.listener(move |view, _, w, cx| {
                if view.choosing {
                    view.choose(w, cx);
                }
                view.show(id, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |view, _, _, cx| view.leave(id, cx)),
            )
    }

    fn act(&mut self, id: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        match self.item().map(|tab| tab.view.clone()) {
            Some(view) if id == "save" => view.update(cx, |view, cx| view.command(&Cmd(id), w, cx)),
            _ => self.command(&Cmd(id), w, cx),
        }
    }

    fn pin(&self, w: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !cfg!(windows) {
            return None;
        }
        let on = on_top::now(w);
        let (id, title, glyph) = if on {
            (on_top::OFF, "Turn Off Always on Top", icons::pinned(false))
        } else {
            (on_top::ON, "Turn On Always on Top", icons::pin())
        };
        let button = tool_button(id, title, cx)
            .child(icon(glyph, 16., theme::palette(cx).text))
            .on_click(cx.listener(move |view, _, w, cx| view.act(id, w, cx)));
        Some(button)
    }

    fn bar(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let link = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            div()
                .id(id)
                .named(Role::Button, label)
                .flex_shrink_0()
                .cursor_pointer()
                .text_size(px(12.))
                .rounded(px(4.))
                .px(px(7.))
                .py(px(3.))
                .text_color(rgb(colors.link))
                .hover(|s| s.hovered(colors))
                .child(label)
                .on_click(cx.listener(move |view, _, w, cx| view.act(id, w, cx)))
        };
        let item = self.item();
        let tabs: Vec<_> = (0..self.tabs.len()).map(|ix| self.tab(ix, cx)).collect();
        row()
            .flex_shrink_0()
            .h(px(35.))
            .bg(rgb(colors.chrome))
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(13.))
            .child(
                row()
                    .id("window-tabs")
                    .named(Role::TabList, "Editors")
                    .h_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                row()
                    .flex_1()
                    .flex_shrink_0()
                    .justify_end()
                    .gap(px(4.))
                    .px(px(6.))
                    .when(item.is_some(), |s| s.child(link("save", "Save", cx)))
                    .when(item.is_some_and(|item| item.moved), |s| {
                        s.child(link(RETURN, "Return to Main Window", cx))
                    })
                    .when(item.is_some(), |s| {
                        s.child(
                            tool_button("add-editor", "Show Another Editor Here", cx)
                                .child(icon(icons::ADD, 16., colors.text))
                                .on_click(cx.listener(|view, _, w, cx| view.choose(w, cx))),
                        )
                        .child(
                            tool_button("compact", "Turn On Compact Mode", cx)
                                .child(icon(&icons::SCREEN_FULL, 16., colors.text))
                                .on_click(
                                    cx.listener(|view, _, w, cx| view.act(COMPACT_ON, w, cx)),
                                ),
                        )
                    })
                    .children(self.pin(w, cx)),
            )
    }

    /// The files that can be shown here.
    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let files = self.files.iter().enumerate().map(|(index, file)| {
            let source = file.source.clone();
            row()
                .id(("window-file", index))
                .named(Role::ListItem, roles::words([&file.name, &file.folder]))
                .aria_position_in_set(index)
                .flex_shrink_0()
                .h(px(26.))
                .w_full()
                .px(px(8.))
                .gap(px(8.))
                .rounded(px(3.))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .child(div().flex_shrink_0().child(file.name.clone()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(file.folder.clone()),
                )
                .on_click(cx.listener(move |view, _, _, cx| view.add(&source, cx)))
        });
        let files: Vec<_> = files.collect();
        let heading = if files.is_empty() {
            "The main window has no other text files."
        } else {
            "Show a file from the main window here"
        };
        let button = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            button_base(id, label, cx)
                .on_click(cx.listener(move |view, _, w, cx| view.act(id, w, cx)))
        };
        div()
            .id("window-files")
            .named(Role::Group, heading)
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                col()
                    .w(px(420.))
                    .max_w_full()
                    .mx_auto()
                    .px(px(12.))
                    .py(px(36.))
                    .gap(px(2.))
                    .text_size(px(13.))
                    .child(div().pb(px(8.)).text_color(rgb(colors.dim)).child(heading))
                    .children(files)
                    .child(
                        row()
                            .pt(px(14.))
                            .gap(px(8.))
                            .child(button("open", "Open File…", cx))
                            .child(button("new", "New File", cx)),
                    ),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.fit.sync(self.zoom, w, cx, |view| &mut view.fit);
        self.edge.sync(self.border, w, cx);
        let colors = theme::palette(cx);
        let editor = (self.item().filter(|_| !self.choosing)).map(|item| item.view.clone());
        // Keys still arrive when the keyboard has left the editor.
        let rest = (editor.is_some()).then(|| div().size_0().track_focus(&self.focus));
        let compact = self.compact && editor.is_some();
        let bar = (!compact).then(|| self.bar(w, cx));
        let body = match editor {
            Some(view) => div().flex_1().min_h_0().child(view).into_any_element(),
            None => self.list(cx).into_any_element(),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .key_context("Workbench")
            .on_action(cx.listener(Self::command))
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.text))
            .when(!self.ways.clicks_through, |s| {
                s.child(frame::screen::first_click())
            })
            .children(rest)
            .children(bar)
            .child(body)
            .when(compact, |s| {
                s.child(
                    row()
                        .absolute()
                        .top(px(4.))
                        .right(px(16.))
                        .gap(px(4.))
                        .opacity(0.4)
                        .bg(rgb(colors.editor))
                        .child(
                            tool_button("full", "Turn Off Compact Mode", cx)
                                .child(icon(&icons::SCREEN_NORMAL, 16., colors.text))
                                .on_click(
                                    cx.listener(|view, _, w, cx| view.act(COMPACT_OFF, w, cx)),
                                ),
                        )
                        .children(self.pin(w, cx)),
                )
            })
            .children(popup_menu::sync(self.menus, w, cx))
    }
}
