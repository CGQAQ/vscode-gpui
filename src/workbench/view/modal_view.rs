//! The box above the editors, with its header and its edges.
use super::*;
use crate::workbench::modal::{self, Edge, Mode, Room};
use gpui_kit::base::FocusTrapElement;

const HEADER: f32 = 32.;
/// Where the mouse finds an edge, on both sides of it.
const EDGE: f32 = 4.;

/// Web pages behind the box give way to it. The one inside stays.
fn cutout(cx: &Context<Workbench>) -> Option<gpui::AnyElement> {
    #[cfg(windows)]
    {
        let workbench = cx.weak_entity();
        Some(
            gpui::canvas(
                move |bounds, w, cx| {
                    let Some(workbench) = workbench.upgrade() else {
                        return;
                    };
                    let app = workbench.read(cx);
                    app.cover_insets(bounds, w);
                    let shown = app.modal_tab();
                    for (ix, tab) in app.tabs_near(w) {
                        if Some(ix) == shown {
                            continue;
                        }
                        if let Some(book) = tab.book() {
                            book.exclude_overlay(bounds);
                        } else if let Tab::Browser(page) = tab {
                            page.browser.exclude_overlay(bounds);
                        } else if let Tab::Images(pair) = tab {
                            pair.sides.read(cx).exclude_overlay(bounds, cx);
                        } else if let Some(player) = tab.player(cx) {
                            player.read(cx).exclude_overlay(bounds);
                        } else if let Some(pane) = tab.pane() {
                            pane.panel.exclude_overlay(bounds);
                        }
                    }
                    for pane in &app.views {
                        pane.panel.exclude_overlay(bounds);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
            .into_any_element(),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = cx;
        None
    }
}

impl Workbench {
    pub(super) fn modal_view(
        &self,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let ix = self.modal_tab()?;
        let video = self.modal_video().is_some();
        let colors = theme::palette(cx);
        let size = window.viewport_size();
        let room = Room {
            size: [size.width.into(), size.height.into()],
            top,
        };
        let frame = self.modal_frame(room);
        let width = frame.size[0] - 2.;
        let focus = self.binding_focus(window, cx);
        let group = self.groups.above().unwrap_or_default();
        let several = !video && self.groups.indices(group).len() > 1;
        let all = self.modal_mode() == Mode::All;
        let header = self.modal_header(ix, several && !all, room, focus, cx);
        let tabs = (several && all).then(|| self.tabs_view(group, width, focus, false, cx));
        let content = match &self.tabs[ix] {
            Tab::Image(page) if video => col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .child(page.element()),
            tab => self.group_content(group, tab, width, cx),
        };
        let shell = col()
            .on_children_prepainted(cx.processor(
                |app, _: Vec<gpui::Bounds<gpui::Pixels>>, window, cx| {
                    app.observe_sticky(window, cx);
                    app.sync_editor_viewports(window, cx);
                },
            ))
            .id("modal-editor")
            .role(gpui::Role::Dialog)
            .aria_label(SharedString::from(self.tab_name(ix)))
            .size_full()
            // The lower corners are round, and what is inside is not.
            .pb(px(5.))
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.editor))
            .shadow_lg()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(header)
            .children(tabs)
            .child(content)
            .focus_trap("modal-trap", &self.modal.focus);
        let edges = (!self.modal_maximized())
            .then(|| Edge::ALL.map(|edge| self.modal_edge(edge, room, cx)));
        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .left_0()
                .right_0()
                .top(px(room.top))
                .bottom_0()
                .occlude()
                .bg(gpui::black().opacity(0.5))
                .on_any_mouse_down(cx.listener(|app, _, w, cx| {
                    cx.stop_propagation();
                    app.modal_command(modal::CLOSE, w, cx);
                }))
                .children(cutout(cx))
                .child(self.modal_drags(room, cx))
                .child(
                    div()
                        .absolute()
                        .left(px(frame.at[0]))
                        .top(px(frame.at[1] - room.top))
                        .w(px(frame.size[0]))
                        .h(px(frame.size[1]))
                        .child(shell)
                        .children(edges.into_iter().flatten()),
                )
                .into_any_element(),
        )
    }

    fn modal_header(
        &self,
        ix: usize,
        tabs: bool,
        room: Room,
        focus: u16,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        let title = if tabs {
            self.modal_tabs(cx)
        } else {
            let tab = &self.tabs[ix];
            let folder = tab.named_file().and_then(Path::parent);
            let folder = folder.map(|dir| self.workspace.project.label(dir));
            row()
                .gap(px(6.))
                .child(self.tab_icon(tab, cx))
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.tab_name(ix)),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(rgb(colors.dim))
                        .children(folder),
                )
        };
        let steps = self.modal_trail().map(|(at, count)| {
            let step = |id, name, glyph, title: &'static str, on: bool, cx: &mut Context<Self>| {
                let glyph = self.product_icons.get(name, icons::drawn(glyph));
                tool(id, glyph, title, cx).when(!on, |s| s.opacity(0.4))
            };
            row()
                .flex_shrink_0()
                .gap(px(3.))
                .text_color(rgb(colors.dim))
                .child(step(
                    modal::PREVIOUS,
                    "chevron-left",
                    '\u{eab5}',
                    with_keys("Previous (⌥↑)", "Previous (Alt+Up)"),
                    at > 1,
                    cx,
                ))
                .child(format!("{at} of {count}"))
                .child(step(
                    modal::NEXT,
                    "chevron-right",
                    '\u{eab6}',
                    with_keys("Next (⌥↓)", "Next (Alt+Down)"),
                    at < count,
                    cx,
                ))
        });
        let mut tools = row().flex_shrink_0().gap(px(3.));
        if let Some((id, title)) = self.modal_switch() {
            let glyph = self
                .product_icons
                .get("go-to-file", icons::drawn('\u{ea94}'));
            tools = tools.child(tool(id, glyph, title, cx));
        }
        let actions = self.editor_title_actions(700., focus, cx);
        for (index, action) in actions.into_iter().enumerate() {
            tools = tools.child(
                tool_button(("modal-title", index), action.tooltip, cx)
                    .child(toolbar_icon(action.art, cx))
                    .when(!action.enabled, |s| s.opacity(0.5).cursor_default())
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        if let Some(command) = action.command.pick(event.modifiers()) {
                            app.run_editor_title(command, w, cx);
                        }
                    })),
            );
        }
        let large = self.modal_maximized();
        let size = match large {
            true => ("screen-normal", '\u{eb4d}', "Restore Modal Editor"),
            false => ("screen-full", '\u{eb4c}', "Maximize Modal Editor"),
        };
        for (id, (name, glyph, title)) in [
            (
                modal::TO_MAIN,
                (
                    "open-in-product",
                    '\u{ec65}',
                    "Open Modal Editor in Main Window",
                ),
            ),
            (modal::MAXIMIZE, size),
            (
                modal::CLOSE,
                ("close", '\u{ea76}', "Close Modal Editor (Escape)"),
            ),
        ] {
            if self.offers_modal(id) {
                let glyph = self.product_icons.get(name, icons::drawn(glyph));
                tools = tools.child(tool(id, glyph, title, cx));
            }
        }
        // A press on a button must not move the box.
        let still =
            |part: Div| part.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        row()
            .id("modal-header")
            .flex_shrink_0()
            .h(px(HEADER + 1.))
            .pl(px(10.))
            .pr(px(8.))
            .gap(px(8.))
            .rounded_t(px(5.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.title))
            .text_size(px(12.))
            .text_color(rgb(colors.title_text))
            .child(title.flex_1().min_w_0().overflow_hidden())
            .children(steps.map(still))
            .child(still(tools))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        app.restore_modal_size(true, cx);
                    } else {
                        app.hold_modal(Edge::HEADER, event.position, room);
                    }
                    app.focus_editor(w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    let focus = app.binding_focus(w, cx);
                    app.modal_menu(focus, cx).show(w.mouse_position(), w, cx);
                }),
            )
            .into_any_element()
    }

    /// Small tabs in the place of the title.
    fn modal_tabs(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let group = self.groups.above().unwrap_or_default();
        let shown = self.groups.selected(group);
        let mut tabs = row().gap(px(4.));
        for &ix in self.groups.indices(group) {
            let active = shown == Some(ix);
            let dirty = self.has_changes(ix);
            let (name, glyph) = match dirty {
                true => ("circle-filled", '\u{ea71}'),
                false => ("close", '\u{ea76}'),
            };
            let glyph = self.product_icons.get(name, icons::drawn(glyph));
            tabs = tabs.child(
                row()
                    .id(("modal-tab", ix))
                    .tab(self.editor_words(group, ix), active)
                    .group("modal-tab")
                    .h(px(24.))
                    .pl(px(8.))
                    .pr(px(3.))
                    .gap(px(5.))
                    .flex_shrink(1.)
                    .min_w(px(60.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.hovered(colors))
                    .when(active, |s| {
                        s.bg(rgb(colors.tab)).text_color(rgb(colors.tab_text))
                    })
                    .child(self.tab_icon(&self.tabs[ix], cx))
                    .child(div().truncate().child(self.tab_name(ix)))
                    .child(
                        tool_button(("modal-tab-close", ix), "Close", cx)
                            .size(px(18.))
                            .child(icon(glyph, 14., colors.text))
                            .when(!active && !dirty, |s| {
                                s.invisible().group_hover("modal-tab", |s| s.visible())
                            })
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.close(ix, w, cx);
                            })),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |app, _, w, cx| app.activate(ix, w, cx))),
            );
        }
        tabs
    }

    fn modal_edge(&self, edge: Edge, room: Room, cx: &mut Context<Self>) -> Stateful<Div> {
        let [x, y] = edge.0;
        let out = px(-EDGE);
        // Corners come later in the list and lie above the edges.
        let corner = if x != 0 && y != 0 { 3. } else { 2. };
        let size = px(EDGE * corner);
        let place = div().absolute().occlude();
        let place = match x {
            -1 => place.left(out).w(size),
            1 => place.right(out).w(size),
            _ => place.left_0().right_0(),
        };
        let place = match y {
            -1 => place.top(out).h(size),
            1 => place.bottom(out).h(size),
            _ => place.top_0().bottom_0(),
        };
        let place = match (x, y) {
            (_, 0) => place.cursor_ew_resize(),
            (0, _) => place.cursor_ns_resize(),
            _ if x == y => place.cursor_nwse_resize(),
            _ => place.cursor_nesw_resize(),
        };
        let id = ((y + 1) * 3 + x + 1) as usize;
        place.id(("modal-edge", id)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if event.click_count == 2 {
                    app.restore_modal_size(false, cx);
                } else {
                    app.hold_modal(edge, event.position, room);
                }
            }),
        )
    }

    /// The window behind gets no mouse events, so its drags end here too. The
    /// pointer may leave the box, and what it started must follow.
    fn modal_drags(&self, room: Room, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let workbench = cx.weak_entity();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let app = workbench.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble && event.dragging() {
                        let _ = app.update(cx, |app, cx| {
                            if app.drag_modal(event.position, room) {
                                return cx.notify();
                            }
                            match app.resizing {
                                Some(Resize::Minimap(drag)) => {
                                    minimap::drag(app, drag, event.position.y, cx);
                                }
                                Some(Resize::Peek(drag)) => app.drag_peek(drag, event.position),
                                Some(Resize::Halves(tab)) => app.drag_halves(tab, event.position),
                                Some(Resize::Sides(drag)) => {
                                    app.drag_comparison(drag, event.position.x);
                                }
                                Some(Resize::Merge(drag)) => app.drag_merge(drag, event.position),
                                Some(Resize::Contents(drag)) => {
                                    app.drag_contents(drag, event.position.x, cx);
                                }
                                _ => return,
                            }
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
                        let _ = workbench.update(cx, |app, cx| {
                            app.drop_modal(room, cx);
                            match app.resizing.take() {
                                Some(Resize::Peek(_)) => app.keep_peek_layout(cx),
                                Some(Resize::Contents(_)) => app.keep_contents_width(false, cx),
                                Some(Resize::Merge(_)) => app.keep_merge_sizes(cx),
                                Some(_) => cx.notify(),
                                None => {}
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}
