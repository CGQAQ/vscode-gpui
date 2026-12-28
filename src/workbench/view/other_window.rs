//! What another window shows: the groups that are in it, and its buttons.
use super::*;
use crate::workbench::{
    auxiliary::Seen,
    frame::on_top,
    groups::{self, MAIN},
    panel_position::Layout,
};
use gpui::AnyElement;

/// The group at the top right.
fn corner(layout: &groups::Layout) -> usize {
    match layout {
        groups::Layout::Leaf => 0,
        groups::Layout::Split {
            stacked, children, ..
        } => match stacked {
            true => corner(&children[0]),
            false => children[0].count() + corner(&children[1]),
        },
    }
}

impl Workbench {
    /// Draw a part of a window with what is active there.
    pub(super) fn drawn_from(&self, window: u64, child: Div, cx: &mut Context<Self>) -> Div {
        if !self.auxiliary.busy() {
            return child;
        }
        let owner = cx.weak_entity();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(Seen::new(owner, window, child))
    }

    pub(in crate::workbench) fn window_view(
        &mut self,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let size = w.viewport_size();
        let titled = self.window_title_shown(w);
        let status = self.window_status_shown(id);
        let top = if titled { frame::bar::height(w) } else { 0. };
        let below = if status { 22. } else { 0. };
        let peer = self.auxiliary.peer_mut(id)?;
        let height = f32::from(size.height) - top - below;
        (peer.top, peer.size) = (top, [size.width.into(), height.max(0.)]);
        let layout = Layout::whole(top, peer.size);
        if self.groups.groups_in(id).is_empty() {
            return None;
        }
        self.smooth_letters(w, cx);
        self.sync_editors(w, cx);
        self.sync_links(w, cx);
        // These belong to the main window otherwise.
        let focused = std::mem::replace(&mut self.focused, w.focused(cx));
        let behind = std::mem::replace(&mut self.behind, !w.is_window_active());
        if self.leads(w, cx) {
            self.sync_reading(w, cx);
        }
        let view = self.seen_from(id, |app| {
            app.name_window(id, w, cx);
            let video = app.large_video(id, cx);
            let status = status && video.is_none();
            let editors = match video.map(|ix| &app.tabs[ix]) {
                Some(Tab::Image(page)) => col()
                    .flex_1()
                    .min_w_0()
                    .bg(rgb(theme::palette(cx).editor))
                    .child(page.element()),
                _ => {
                    let editors = app.editor_view(w, layout, cx);
                    app.drawn_from(id, editors, cx)
                }
            };
            let title = titled.then(|| app.window_title_bar(id, w, cx));
            let status = (app.auxiliary.peer(id))
                .filter(|_| status)
                .map(|peer| app.window_status_bar(&peer.bar, w, cx));
            let tools = (app.groups.is_compact(id) && !titled && video.is_none()).then(|| {
                app.tool_row(format!("window-{id}"), "Window", cx, |cx| {
                    row()
                        .absolute()
                        .top(px(4.))
                        .right(px(16.))
                        .gap(px(4.))
                        .opacity(0.4)
                        .bg(rgb(theme::palette(cx).editor))
                        .children(app.frame_buttons(id, cx))
                })
            });
            let asked = app.asked_view(id, cx);
            let editors = (div().flex().flex_1().min_w_0().min_h_0())
                .child(editors)
                .on_children_prepainted(cx.processor(
                    |app, _: Vec<gpui::Bounds<gpui::Pixels>>, w, cx| {
                        app.observe_sticky(w, cx);
                        app.sync_editor_viewports(w, cx);
                        app.sync_more_editors(w, cx);
                    },
                ));
            (app.root(cx))
                .child(app.selection_input.end_gestures())
                .child(app.motion.start(app.settings.list_wheel()))
                .children(title)
                .child(editors)
                .child(app.edge_corners(cx))
                .children(status)
                .children(tools)
                .children(app.language_status_popup(id, w, cx))
                .children(app.below_questions(w, cx))
                .children(asked)
                .children(app.over_editors(w, cx))
                .children(popup_menu::sync(app.frame.menus, w, cx))
                .child(app.motion.finish())
                .into_any_element()
        });
        self.focused = focused;
        self.behind = behind;
        Some(view)
    }

    /// The list or question that was opened in a window.
    pub(super) fn asked_view(&self, window: u64, cx: &mut Context<Self>) -> Option<Div> {
        let here = self.auxiliary.asked == window;
        let picker = self.picker.as_ref().filter(|_| here)?;
        Some(self.overlay(picker, cx))
    }

    /// The buttons for the window that shows a group, in its last title.
    pub(super) fn window_tools(&self, group: usize, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let window = self.groups.window_of(group);
        let grid = self.groups.grid();
        let last = match self.groups.maximized() {
            true => self.groups.main(),
            false => grid.start + corner(&self.groups.layout),
        };
        // They are in the title bar, if the app draws one.
        let titled = |id| self.auxiliary.peer(id).is_some_and(|peer| peer.top > 0.);
        if window == MAIN || group != last || titled(window) {
            return vec![];
        }
        self.frame_buttons(window, cx)
    }

    pub(super) fn frame_buttons(&self, window: u64, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let color = theme::palette(cx).icon;
        let compact = self.groups.is_compact(window);
        let several = {
            let groups = self.groups.groups_in(window);
            groups.len() > 1 || self.groups.indices(groups.start).len() > 1
        };
        let mut buttons = vec![];
        if on_top::HERE {
            let peer = self.auxiliary.peer(window);
            buttons.push(match peer.is_some_and(|peer| peer.placement.on_top) {
                true => (on_top::OFF, "Turn Off Always on Top", icons::pinned(false)),
                false => (on_top::ON, "Turn On Always on Top", icons::pin()),
            });
        }
        if compact {
            let glyph = &*icons::SCREEN_NORMAL;
            buttons.push((auxiliary::COMPACT_OFF, "Turn Off Compact Mode", glyph));
        } else if !several {
            let glyph = &*icons::SCREEN_FULL;
            buttons.push((auxiliary::COMPACT_ON, "Turn On Compact Mode", glyph));
        }
        let buttons = buttons.into_iter().map(|(id, title, glyph)| {
            let button = tool_button(id, title, cx)
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.command(&Cmd(id), w, cx);
                }));
            self.in_header_as(format!("window-{window}-{id}"), button, cx)
        });
        buttons.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::corner;
    use crate::workbench::groups::Layout;

    #[test]
    fn the_buttons_are_at_the_top_right() {
        let mut layout = Layout::Leaf;
        assert_eq!(corner(&layout), 0);
        layout.divide(0, false);
        assert_eq!(corner(&layout), 1);
        layout.divide(1, true);
        assert_eq!(corner(&layout), 1);
        layout.divide(0, true);
        assert_eq!(corner(&layout), 2);
    }
}
