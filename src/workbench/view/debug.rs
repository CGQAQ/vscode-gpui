mod exception;
use super::*;
use crate::workbench::debug::{
    DataEdit, DataField, FunctionEdit, FunctionField, Toolbar, data_menu, function_menu,
};
use std::sync::LazyLock;
static GRIP: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb04}').unwrap());
static DATA: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eaa9}').unwrap());
static RESTART_FRAME: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb90}').unwrap());
static STEP_BACK: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb8f}').unwrap());
static REVERSE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb8e}').unwrap());
static TARGET: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebf8}').unwrap());
use host::debug::Status;

// Run and Debug activity mark drawn with the same 24-point grid as the rail.
pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"><path d="M3 3v18l7-4M3 3l14 8M13 14h7v4a3.5 3.5 0 0 1-7 0zM15 14v-1a1.5 1.5 0 1 1 3 0v1M13 16l-2-2m2 4h-2m2 2-2 2m9-6 2-2m-2 4h2m-2 2 2 2"/></svg>"#;

// Small toolbar marks use vector paths so they remain crisp at any window scale.
const RESUME: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h1.5v12H2zM6 2l9 6-9 6z"/></svg>"#;
const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="3" width="10" height="10" rx="1.5"/></svg>"#;
const PAUSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M4 2h3v12H4zM9 2h3v12H9z"/></svg>"#;
const OVER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M1.5 8a6.5 6.5 0 0 1 12.7 0M10 8h4.2V4" fill="none" stroke="black" stroke-width="1.5"/><circle cx="8" cy="12" r="2"/></svg>"#;
const INTO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 1v8M4 5l4 4 4-4" fill="none" stroke="black" stroke-width="1.5"/><circle cx="8" cy="13" r="2"/></svg>"#;
const OUT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 10V2M4 6l4-4 4 4" fill="none" stroke="black" stroke-width="1.5"/><circle cx="8" cy="13" r="2"/></svg>"#;

const EDIT:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-linejoin="round" d="M2 11L11.5 1.5 14.5 4.5 5 14H2Z M10 3L13 6"/></svg>"#;

fn section(
    index: usize,
    title: &'static str,
    collapsed: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(("debug-section", index))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.debug.collapsed[index] = !app.debug.collapsed[index];
            cx.notify();
        }))
        .flex_shrink_0()
        .h(px(27.))
        .gap(px(5.))
        .pl(px(6.))
        .mt(px(8.))
        .border_t_1()
        .border_color(rgb(colors.border))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(
            if collapsed {
                icons::CHEVRON_RIGHT
            } else {
                icons::CHEVRON_DOWN
            },
            14.,
            colors.sidebar_text,
        ))
        .child(title)
}

fn control(
    id: &'static str,
    content: impl IntoElement,
    title: &'static str,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(id)
        .h(px(25.))
        .px(px(7.))
        .justify_center()
        .rounded(px(3.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors.hover)))
        .text_color(rgb(colors.link))
        .child(content)
        .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}

impl Workbench {
    fn thread_row(
        &self,
        index: usize,
        thread: &host::debug::Thread,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let revision = self.debug.thread_revision;
        let session = self.debug.session_id.clone();
        let id = thread.id;
        let tip = format!(
            "{} (#{}): {}",
            thread.name,
            id,
            thread.reason.as_deref().unwrap_or("Running")
        );
        row()
            .id(("debug-thread", index))
            .h(px(23.))
            .px(px(8.))
            .gap(px(5.))
            .flex_shrink_0()
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .when(selected, |s| s.bg(rgb(colors.selected)))
            .when(thread.paused, |s| {
                let session = session.clone();
                s.cursor_pointer()
                    .when(!selected, |s| s.hover(|s| s.bg(rgb(colors.hover))))
                    .child(icon(
                        if selected {
                            icons::CHEVRON_DOWN
                        } else {
                            icons::CHEVRON_RIGHT
                        },
                        13.,
                        colors.sidebar_text,
                    ))
                    .on_click(cx.listener(move |app, _, _, _| {
                        if app.debug.session_id == session {
                            app.debug_thread_action("thread", id, revision);
                        }
                    }))
            })
            .when(!thread.paused, |s| s.child(div().w(px(13.))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(thread.name.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(if thread.paused { 0xcca700 } else { colors.dim }))
                    .child(thread.reason.as_deref().unwrap_or("Running").to_owned()),
            )
            .when(
                thread.paused && self.debug.single_thread && self.debug.supports_step_back,
                |s| {
                    let session = session.clone();
                    s.child(
                        tool_button("reverseContinueThread", "Reverse Continue This Thread", cx)
                            .size(px(19.))
                            .child(icon(
                                self.product_icons.get("debug-reverse-continue", &REVERSE),
                                14.,
                                colors.link,
                            ))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                if app.debug.session_id == session {
                                    app.debug_thread_action("reverseContinueThread", id, revision);
                                }
                            })),
                    )
                },
            )
            .when(!thread.paused || self.debug.single_thread, |s| {
                let (action, glyph, title) = if thread.paused {
                    ("continueThread", RESUME, "Continue This Thread")
                } else {
                    ("pauseThread", PAUSE, "Pause This Thread")
                };
                s.child(
                    tool_button(action, title, cx)
                        .size(px(19.))
                        .child(icon(glyph, 14., colors.link))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            if app.debug.session_id == session {
                                app.debug_thread_action(action, id, revision);
                            }
                        })),
                )
            })
    }

    fn frame_rows(
        &self,
        mut body: Stateful<Div>,
        indent: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        for (i, frame) in self.debug.frames.iter().enumerate() {
            let id = frame.id;
            let context = self.debug.context.clone();
            let location = frame
                .path
                .as_deref()
                .map(|p| format!("{}:{}", name(p), frame.line))
                .or_else(|| {
                    frame
                        .source_name
                        .as_ref()
                        .map(|s| format!("{s}:{}", frame.line))
                })
                .unwrap_or_default();
            body = body.child(
                list_row(i, Some(id) == self.debug.selected, colors)
                    .group("debug-frame")
                    .flex_shrink_0()
                    .pl(px(indent))
                    .child(div().truncate().child(frame.name.clone()))
                    .child(spacer())
                    .child(div().truncate().text_color(rgb(colors.dim)).child(location))
                    .when_some(self.debug.restart_target(frame), |s, target| {
                        let action = target.clone();
                        s.on_mouse_down(MouseButton::Right, move |event, w, cx| {
                            cx.stop_propagation();
                            target.menu().show(event.position, w, cx);
                        })
                        .child(
                            tool_button(("restart-frame", i), "Restart Frame", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-frame", |s| s.visible())
                                .child(icon(&RESTART_FRAME, 15., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.restart_debug_frame(&action, w, cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, _| {
                        if this.debug.context == context {
                            this.select_debug_frame(id);
                        }
                    })),
            );
        }
        body.when(self.debug.more_frames, |s| {
            let context = self.debug.context.clone();
            s.child(
                list_row(self.debug.frames.len(), false, colors)
                    .flex_shrink_0()
                    .pl(px(indent))
                    .text_color(rgb(colors.link))
                    .child("Load More Stack Frames…")
                    .on_click(cx.listener(move |app, _, w, cx| {
                        if app.debug.context == context {
                            app.debug_action("callStackMore", w, cx);
                        }
                    })),
            )
        })
    }

    pub(super) fn debug_toolbar(
        &self,
        location: Toolbar,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let selected = self.debug.active_session();
        let can_pause = !selected.is_some_and(|s| s.no_debug);
        let paused = self.debug.status == Status::Paused && can_pause;
        let stop_label = match selected {
            Some(s) if s.managed => "Stop Parent and Managed Sessions (⇧F5)",
            Some(s) if s.stop_all => "Stop Launch Group (⇧F5)",
            _ => "Stop (⇧F5)",
        };
        let reverse = self.debug.can_reverse() && can_pause;
        let toolbar = [
            (paused, "debug.start", RESUME, "Continue (F5)", 0x89d185),
            (paused, "debug.next", OVER, "Step Over (F10)", colors.link),
            (paused, "debug.stepIn", INTO, "Step Into (F11)", colors.link),
            (paused, "debug.stepOut", OUT, "Step Out (⇧F11)", colors.link),
            (
                reverse,
                "debug.stepBack",
                self.product_icons.get("debug-step-back", &STEP_BACK),
                "Step Back",
                colors.link,
            ),
            (
                reverse,
                "debug.reverseContinue",
                self.product_icons.get("debug-reverse-continue", &REVERSE),
                "Reverse Continue",
                colors.link,
            ),
            (
                paused && self.debug.supports_targets,
                "debug.stepIntoTarget",
                &TARGET,
                "Step Into Target…",
                colors.link,
            ),
            (
                self.debug.status == Status::Running && can_pause,
                "debug.pause",
                PAUSE,
                "Pause (F6)",
                colors.link,
            ),
            (true, "debug.stop", STOP, stop_label, 0xf48771),
            (
                true,
                "debug.selectAndStart",
                icons::ADD,
                "Start a New Debug Session",
                colors.sidebar_text,
            ),
        ];
        let floating = location == Toolbar::Floating;
        let switch = location != Toolbar::Docked && self.debug.sessions.len() > 1;
        let controls = toolbar
            .into_iter()
            .filter(|item| item.0)
            .map(|(_, id, glyph, title, color)| {
                control(id, icon(glyph, 16., color), title, cx)
                    .px(px(5.))
                    .flex_shrink_0()
            })
            .collect::<Vec<_>>();
        let mut bar = row()
            .flex_shrink_0()
            .when(location == Toolbar::Docked, |s| {
                s.flex_wrap().px(px(7.)).my(px(3.))
            })
            .when(location == Toolbar::CommandCenter, |s| {
                s.px(px(3.))
                    .mx(px(3.))
                    .rounded(px(4.))
                    .bg(rgb(colors.command))
            });
        if floating {
            let bar_width = 26. * controls.len() as f32 + 25. + if switch { 120. } else { 0. };
            let (x, y) = self
                .debug
                .toolbar_position
                .unwrap_or(((width - bar_width) / 2., 36.));
            let x = x.clamp(0., (width - bar_width).max(0.));
            let y = y.clamp(0., (height - self.status_height() - 33.).max(0.));
            bar = bar
                .absolute()
                .top(px(y))
                .left(px(x))
                .h(px(32.))
                .pr(px(4.))
                .rounded(px(5.))
                .bg(rgb(theme::named_color(
                    cx,
                    "debugToolBar.background",
                    colors.editor,
                )
                .unwrap_or(colors.picker)))
                .border_1()
                .border_color(rgb(theme::named_color(
                    cx,
                    "debugToolBar.border",
                    colors.editor,
                )
                .unwrap_or(colors.input_border)))
                .shadow_md()
                .occlude()
                .children(webview_cutout(cx))
                .child(
                    row()
                        .id("debug-drag")
                        .w(px(19.))
                        .h_full()
                        .justify_center()
                        .cursor_grab()
                        .text_color(rgb(colors.dim))
                        .child(icon(
                            self.product_icons.get("gripper", &GRIP),
                            16.,
                            colors.dim,
                        ))
                        .tooltip(|w, cx| {
                            Tooltip::new("Drag to move · Double-click to reset").build(w, cx)
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if e.click_count == 2 {
                                    this.debug.toolbar_position = None;
                                    this.resizing = None;
                                    cx.notify();
                                } else {
                                    this.resizing = Some(Resize::DebugToolbar {
                                        offset_x: f32::from(e.position.x) - x,
                                        offset_y: f32::from(e.position.y) - y,
                                    });
                                }
                            }),
                        ),
                );
        }
        bar.children(controls).when(switch, |s| {
            s.child(
                control(
                    "debug.selectSession",
                    row()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(12.))
                                .child(self.debug.name.clone()),
                        )
                        .child(icon(icons::CHEVRON_DOWN, 12., colors.text)),
                    "Select Debug Session",
                    cx,
                )
                .w(px(120.))
                .text_color(rgb(colors.text)),
            )
        })
    }

    pub(super) fn debug_view(&self, cx: &mut Context<Self>) -> Div {
        if !self.trust.trusted {
            return self.restricted_panel("Debugging", cx);
        }
        let colors = theme::palette(cx);
        let mut list = col().flex_1().min_h_0();
        if self.debug.status == Status::Idle {
            let button = if self.host.is_none() {
                ("Load Debugger Extension…", "load")
            } else {
                ("Run and Debug", "debug.start")
            };
            let text =
                "Choose a trusted launch configuration with F5. Toggle a breakpoint with F9.";
            // Extensions can put more buttons right after this one.
            let own = [
                Item::own("4_debug", 1., &[button]),
                Item::own("4_debug", 5., &[(text, "")]),
            ];
            let header = self.empty_view("workbench.debug.welcome", &own, cx);
            list = list.children(header.map(|s| s.flex_none()));
        } else {
            let paused = self.debug.status == Status::Paused;
            let state = if paused {
                self.debug.reason.as_deref().unwrap_or("Paused")
            } else if self.debug.status == Status::Starting {
                "Starting…"
            } else {
                "Running"
            };
            list = list
                .child(
                    control(
                        "debug.selectSession",
                        row()
                            .flex_1()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(rgb(0xcca700))
                                    .child(format!("{} · {}", self.debug.name, state)),
                            )
                            .child(icon(icons::CHEVRON_DOWN, 14., colors.sidebar_text)),
                        "Select Debug Session",
                        cx,
                    )
                    .mx(px(5.)),
                )
                .when(self.debug_toolbar_location() == Toolbar::Docked, |s| {
                    s.child(self.debug_toolbar(Toolbar::Docked, 0., 0., cx))
                });
        }
        let [
            variables_closed,
            stack_closed,
            points_closed,
            watches_closed,
            exception_closed,
        ] = self.debug.collapsed;
        let mut body = col().id("debug-summary").flex_shrink_0();
        if self.debug.sessions.len() > 1 {
            let multiple_groups = self
                .debug
                .sessions
                .windows(2)
                .any(|pair| pair[0].group != pair[1].group);
            let mut last_group = None;
            for (index, line) in self.debug.session_rows().into_iter().enumerate() {
                let first = line.members[0];
                if multiple_groups
                    && let Some(name) = &first.group_name
                    && last_group != first.group.as_ref()
                {
                    body = body.child(
                        div()
                            .px(px(12.))
                            .mt(px(4.))
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .truncate()
                            .child(name.clone()),
                    );
                }
                last_group = first.group.as_ref();
                let selected = line
                    .members
                    .iter()
                    .find(|s| self.debug.session_id.as_ref() == Some(&s.id));
                let session = selected
                    .copied()
                    .unwrap_or_else(|| line.members.last().unwrap());
                let state = match session.status {
                    Status::Starting => "Starting…",
                    Status::Running => "Running",
                    Status::Paused => session.reason.as_deref().unwrap_or("Paused"),
                    Status::Idle => "Stopped",
                };
                let color = if session.status == Status::Paused {
                    0xcca700
                } else {
                    colors.dim
                };
                let id = session.id.clone();
                let mut names = row().flex_1().min_w_0().gap(px(3.));
                for (part, member) in line.members.iter().enumerate() {
                    if part > 0 {
                        names = names.child(icon(icons::CHEVRON_RIGHT, 12., colors.dim));
                    }
                    let target = member.id.clone();
                    let title = member.name.clone();
                    names = names.child(
                        div()
                            .id(SharedString::from(format!("debug-session-{target}")))
                            .min_w_0()
                            .truncate()
                            .child(member.name.clone())
                            .when(self.debug.session_id.as_ref() == Some(&member.id), |s| {
                                s.font_weight(FontWeight::SEMIBOLD)
                            })
                            .hover(|s| s.underline())
                            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                app.focus_debug_session(&target);
                            })),
                    );
                }
                body = body.child(
                    row()
                        .id(("debug-session", index))
                        .w_full()
                        .h(px(23.))
                        .pl(px(12. + 14. * line.depth.min(5) as f32))
                        .pr(px(12.))
                        .gap(px(6.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .when(selected.is_some(), |s| s.bg(rgb(colors.selected)))
                        .when(selected.is_none(), |s| s.hover(|s| s.bg(rgb(colors.hover))))
                        .child(icon(ICON, 15., color))
                        .child(names)
                        .child(
                            div()
                                .text_size(px(11.))
                                .truncate()
                                .text_color(rgb(color))
                                .child(state.to_owned()),
                        )
                        .on_click(cx.listener(move |this, _, _, _| this.focus_debug_session(&id))),
                );
            }
            let mut stops = row().px(px(6.)).flex_shrink_0().flex_wrap();
            if self.debug.show_stop_group() {
                stops = stops.child(control(
                    "debug.stopGroup",
                    "Stop Group",
                    "Stop the Selected Launch Group",
                    cx,
                ));
            }
            body = body.child(stops.child(control(
                "debug.stopAll",
                "Stop All",
                "Stop All Debug Sessions",
                cx,
            )));
        }
        if self.debug.sessions.iter().any(|session| {
            self.debug.session_id.as_ref() == Some(&session.id)
                && session.loaded_sources
                && matches!(session.status, Status::Paused | Status::Running)
        }) {
            body = body.child(
                row().px(px(6.)).flex_shrink_0().child(control(
                    "debug.loadedSources",
                    row()
                        .gap(px(6.))
                        .child(icon(icons::CODE, 15., colors.link))
                        .child("Loaded Sources…"),
                    "Open Loaded Script",
                    cx,
                )),
            );
        }
        if let Some(info) = &self.debug.exception_info {
            body = body.child(exception::section_view(info, exception_closed, cx));
        }
        body = body.child(section(0, "VARIABLES", variables_closed, cx));
        let mut variables = Vec::new();
        if !variables_closed {
            self.variable_rows(Some(0), 0, 0, &mut variables, cx);
        }
        let mut header = section(3, "WATCH", watches_closed, cx)
            .child(spacer())
            .pr(px(5.));
        for (action, glyph, title) in [
            ("debug.watchAdd", icons::ADD, "Add Expression"),
            (
                "debug.watchRefresh",
                icons::REFRESH,
                "Refresh Watch Expressions",
            ),
            ("debug.watchClear", icons::TRASH, "Remove All Expressions"),
        ] {
            header = header.child(
                tool_button(action, title, cx)
                    .size(px(19.))
                    .child(icon(glyph, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.command(&Cmd(action), w, cx);
                    })),
            );
        }
        let mut watches = Vec::new();
        if !watches_closed {
            self.variable_rows(None, 0, 500, &mut watches, cx);
        }
        body = body
            .children(variables)
            .child(header)
            .children(watches)
            .child(section(1, "CALL STACK", stack_closed, cx));
        let mut body = col()
            .id("debug-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.debug.scroll)
            .child(body);
        if !stack_closed {
            if self.debug.threads.len() > 1 {
                for (index, thread) in self.debug.threads.iter().enumerate() {
                    let selected = self.debug.thread_id == Some(thread.id);
                    body = body.child(self.thread_row(index, thread, selected, cx));
                    if selected {
                        body = self.frame_rows(body, 33., cx);
                    }
                }
            } else {
                body = self.frame_rows(body, 18., cx);
            }
        }
        body = body.child(
            section(2, "BREAKPOINTS", points_closed, cx)
                .child(spacer())
                .pr(px(5.))
                .child(
                    tool_button("debug.functionAdd", "Add Function Breakpoint", cx)
                        .size(px(19.))
                        .child(icon(icons::ADD, 14., colors.sidebar_text))
                        .on_click(cx.listener(|app, _, w, cx| {
                            cx.stop_propagation();
                            app.command(&Cmd("debug.functionAdd"), w, cx);
                        })),
                ),
        );
        if !points_closed {
            for (index, point) in self.debug.exceptions.iter().enumerate() {
                body = body.child(Self::exception_row(index, point, cx));
            }
            for (index, point) in self.debug.data.iter().enumerate() {
                body = body.child(Self::data_row(index, point, cx));
            }
            for (index, point) in self.debug.functions.iter().enumerate() {
                body = body.child(Self::function_row(index, point, cx));
            }
            for (index, point) in self.debug.generated.iter().enumerate() {
                let id = point.id.clone();
                let session = point.session.clone();
                let remove = id.clone();
                let owner = session.clone();
                let binding = &point.binding;
                let label = format!("{}:{}", point.title, binding.line);
                let mut summary = binding.summary();
                if point.requested != binding.line {
                    if !summary.is_empty() {
                        summary.push_str(" · ");
                    }
                    summary.push_str(&format!("Requested line {}", point.requested));
                }
                let title = format!("Debug source · {label}");
                let color = if binding.enabled && binding.verified != Some(false) {
                    0xf14c4c
                } else {
                    colors.dim
                };
                body = body.child(
                    row()
                        .id(("generated-breakpoint", index))
                        .w_full().min_h(px(23.)).gap(px(6.)).px(px(12.))
                        .cursor_pointer().hover(|s| s.bg(rgb(colors.hover)))
                        .tooltip(move |w,cx| Tooltip::new(title.clone()).build(w,cx))
                        .child(icon(binding.glyph(), 13., color))
                        .child(col().flex_1().min_w_0()
                            .child(div().truncate().child(label))
                            .when(!summary.is_empty(), |s| s.child(div().text_size(px(11.)).text_color(rgb(colors.dim)).truncate().child(summary))))
                        .child(row().id(("remove-generated-breakpoint", index))
                            .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                            .on_click(cx.listener(move |this,_,_,cx| {
                                cx.stop_propagation();
                                this.send(json!({"type":"debug","action":"removeGenerated","id":remove,"sessionId":owner}));
                            })))
                        .on_click(cx.listener(move |this,_,_,cx| {
                            if this.require_trust(cx) {
                                this.send(json!({"type":"debug","action":"revealGenerated","id":id,"sessionId":session}));
                            }
                        })),
                );
            }
        }
        let points: &[_] = if points_closed {
            &[]
        } else {
            &self.debug.points
        };
        for (i, point) in points.iter().enumerate() {
            let path = point.path.clone();
            let file = path.clone();
            let menu_path = path.clone();
            let summary = point.summary();
            let help = if summary.is_empty() {
                path.display().to_string()
            } else {
                summary.clone()
            };
            let line = point.line;
            let color = if point.enabled && point.verified != Some(false) {
                0xf14c4c
            } else {
                colors.dim
            };
            body = body.child(
                row()
                    .id(("breakpoint", i))
                    .w_full()
                    .min_h(px(23.))
                    .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
                    .gap(px(6.))
                    .px(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .child(icon(point.glyph(), 13., color))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(name(&path)))
                            .when(!summary.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.))
                                        .truncate()
                                        .text_color(rgb(colors.dim))
                                        .child(summary),
                                )
                            }),
                    )
                    .child(line.to_string())
                    .child(
                        row()
                            .id(("edit-point", i))
                            .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                            .tooltip(|w, cx| Tooltip::new("Edit Breakpoint").build(w, cx))
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                crate::workbench::debug::point_menu(&menu_path, line).show(
                                    w.mouse_position(),
                                    w,
                                    cx,
                                );
                            }),
                    )
                    .child(
                        row()
                            .id(("remove-breakpoint", i))
                            .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_point(path.clone(), line, cx);
                            })),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.open_file(
                            &file,
                            Some(Pos {
                                line: line.saturating_sub(1),
                                character: 0,
                            }),
                            w,
                            cx,
                        );
                    })),
            );
        }
        list.child(body).child(
            row()
                .px(px(8.))
                .pb(px(8.))
                .child(control(
                    "debug.console",
                    "Debug Console",
                    "Show Debug Console",
                    cx,
                ))
                .when(self.debug.status == Status::Paused, |s| {
                    s.child(control(
                        "debug.evaluate",
                        "Evaluate…",
                        "Evaluate Expression",
                        cx,
                    ))
                }),
        )
    }

    fn exception_row(
        index: usize,
        point: &host::debug::ExceptionFilter,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let help = point
            .description
            .clone()
            .unwrap_or_else(|| point.label.clone());
        let failed = point.verified == Some(false);
        let summary = point
            .message
            .clone()
            .or_else(|| failed.then(|| "Unverified exception breakpoint".to_owned()))
            .or_else(|| point.condition.clone());
        let help = match &summary {
            Some(detail) => format!("{help}\n{detail}"),
            None => help,
        };
        row()
            .id(("exception-filter", index))
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .child(
                div()
                    .w(px(18.))
                    .text_center()
                    .child(if point.enabled { "☑" } else { "☐" }),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(point.label.clone()))
                    .when_some(summary, |s, detail| {
                        s.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(if failed { 0xf14c4c } else { colors.dim }))
                                .child(detail),
                        )
                    }),
            )
            .on_click(cx.listener(move |app, _, w, cx| app.edit_exception(index, false, w, cx)))
            .when(point.supports_condition || point.condition.is_some(), |s| {
                let (title, glyph) = if point.supports_condition {
                    ("Edit Exception Condition", EDIT)
                } else {
                    ("Clear Unsupported Condition", icons::CLOSE)
                };
                s.child(
                    tool_button(("edit-exception", index), title, cx)
                        .size(px(18.))
                        .child(icon(glyph, 14., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.edit_exception(index, true, w, cx);
                        })),
                )
            })
    }

    fn function_row(
        index: usize,
        point: &host::debug::FunctionBreakpoint,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        static FUNCTION: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb88}').unwrap());
        static UNVERIFIED: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eb87}').unwrap());
        let colors = theme::palette(cx);
        let (glyph, color) = match (point.enabled, point.verified) {
            (false, _) => (&*FUNCTION, colors.dim),
            (true, Some(false)) => (&*UNVERIFIED, colors.dim),
            _ => (&*FUNCTION, 0xf14c4c),
        };
        let summary = point.summary();
        let help = format!("Function: {}\n{summary}", point.function_name)
            .trim_end()
            .to_owned();
        let menu_id = point.id.clone();
        let edit = FunctionEdit::at(&point.id, FunctionField::FunctionName);
        let toggle = FunctionEdit::at(&point.id, FunctionField::Enabled);
        let remove = FunctionEdit::at(&point.id, FunctionField::Remove);
        row()
            .id(("function-breakpoint", index))
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .on_click(cx.listener(move |app, _, w, cx| app.edit_function(&edit, w, cx)))
            .child(
                tool_button(
                    ("enable-function", index),
                    if point.enabled {
                        "Disable Breakpoint"
                    } else {
                        "Enable Breakpoint"
                    },
                    cx,
                )
                .size(px(18.))
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.edit_function(&toggle, w, cx);
                })),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .when(!point.enabled, |s| s.text_color(rgb(colors.dim)))
                    .child(div().truncate().child(point.function_name.clone()))
                    .when(!summary.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .truncate()
                                .text_color(rgb(colors.dim))
                                .child(summary),
                        )
                    }),
            )
            .child(
                tool_button(("edit-function", index), "Edit Function Breakpoint", cx)
                    .size(px(18.))
                    .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                    .on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        function_menu(&menu_id).show(w.mouse_position(), w, cx);
                    }),
            )
            .child(
                tool_button(("remove-function", index), "Remove Function Breakpoint", cx)
                    .size(px(18.))
                    .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.edit_function(&remove, w, cx);
                    })),
            )
    }

    fn data_row(
        index: usize,
        point: &host::debug::DataBreakpoint,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        static UNVERIFIED: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eaa8}').unwrap());
        let colors = theme::palette(cx);
        let (glyph, color) = match (point.enabled, point.verified) {
            (false, _) => (&*DATA, colors.dim),
            (true, Some(false)) => (&*UNVERIFIED, colors.dim),
            _ => (&*DATA, 0xf14c4c),
        };
        let summary = point.summary();
        let help = format!(
            "Data breakpoint · {} · {}\n{summary}",
            point.debug_type, point.label
        );
        let menu_id = point.id.clone();
        let toggle = DataEdit::at(&point.id, DataField::Enabled);
        let remove = DataEdit::at(&point.id, DataField::Remove);
        row()
            .id(("data-breakpoint", index))
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .child(
                tool_button(
                    ("enable-data", index),
                    if point.enabled {
                        "Disable Breakpoint"
                    } else {
                        "Enable Breakpoint"
                    },
                    cx,
                )
                .size(px(18.))
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(move |app, _, w, cx| app.edit_data(&toggle, w, cx))),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .when(!point.enabled, |s| s.text_color(rgb(colors.dim)))
                    .child(div().truncate().child(point.label.clone()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child(summary),
                    ),
            )
            .child(
                tool_button(("edit-data", index), "Edit Data Breakpoint", cx)
                    .size(px(18.))
                    .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                    .on_click(move |_, w, cx| data_menu(&menu_id).show(w.mouse_position(), w, cx)),
            )
            .child(
                tool_button(("remove-data", index), "Remove Data Breakpoint", cx)
                    .size(px(18.))
                    .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| app.edit_data(&remove, w, cx))),
            )
    }

    fn variable_rows(
        &self,
        parent: Option<i64>,
        depth: usize,
        offset: usize,
        rows: &mut Vec<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) {
        let colors = theme::palette(cx);
        if depth >= 8 {
            return;
        }
        let items = match parent {
            Some(id) => {
                let Some(items) = self.debug.variables.get(&id) else {
                    return;
                };
                items
            }
            None => &self.debug.watches,
        };
        for item in items {
            if rows.len() >= 500 {
                return;
            }
            let id = item.reference;
            let expandable = id > 0 || (id < 0 && item.visualization == Some(id));
            let expanded = expandable && self.debug.variables.contains_key(&id);
            let index = rows.len() + offset;
            let tip = if item.value.is_empty() {
                item.name.clone()
            } else {
                format!("{}: {}", item.name, item.value)
            };
            rows.push(
                row()
                    .id(("variable", index))
                    .group("debug-value")
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .pl(px(11. + 12. * depth as f32))
                    .pr(px(5.))
                    .gap(px(4.))
                    .h(px(22.))
                    .flex_shrink_0()
                    .when(expandable, |s| {
                        s.cursor_pointer()
                            .hover(|s| s.bg(rgb(colors.hover)))
                            .child(icon(
                                if expanded {
                                    icons::CHEVRON_DOWN
                                } else {
                                    icons::CHEVRON_RIGHT
                                },
                                13.,
                                colors.sidebar_text,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.debug.replace_variables(id, None) {
                                    this.variable_action("variables", id);
                                }
                                cx.notify()
                            }))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(colors.link))
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .font_family(fonts::mono(cx))
                            .text_size(px(12.))
                            .when(item.failed, |s| s.text_color(rgb(0xef7777)))
                            .truncate()
                            .child(item.value.clone()),
                    )
                    .child(spacer())
                    .when_some(item.visualizer, |s, handle| {
                        s.child(
                            tool_button(("visualize", index), "Visualize Variable…", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(icons::PREVIEW, 15., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.variable_action("visualize", handle);
                                })),
                        )
                    })
                    .when_some(
                        item.visualization.filter(|_| parent.is_some_and(|p| p > 0)),
                        |s, handle| {
                            s.child(
                                tool_button(
                                    ("reset-visualization", index),
                                    "Show Original Variable",
                                    cx,
                                )
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(icons::ARROW_LEFT, 15., colors.sidebar_text))
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        cx.stop_propagation();
                                        app.variable_action("resetVisualization", handle);
                                    },
                                )),
                            )
                        },
                    )
                    .when_some(self.debug.data_target(parent, item), |s, target| {
                        let action = target.clone();
                        s.on_mouse_down(MouseButton::Right, move |event, w, cx| {
                            cx.stop_propagation();
                            target.menu().show(event.position, w, cx);
                        })
                        .child(
                            tool_button(("add-data", index), "Add Data Breakpoint…", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(&DATA, 15., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.add_data(&action, w, cx);
                                })),
                        )
                    })
                    .when(item.editable, |s| {
                        let name = item.name.clone();
                        let visualization = item.visualization;
                        s.child(
                            tool_button(("set-value", index), "Set Value…", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    if let Some(handle) = visualization {
                                        app.variable_action("editVisualization", handle);
                                    } else {
                                        app.edit_debug_value(parent, &name, w, cx);
                                    }
                                })),
                        )
                    })
                    .when(parent.is_none(), |s| {
                        let expression = item.name.clone();
                        let remove = expression.clone();
                        s.child(
                            tool_button(("edit-watch", index), "Edit Watch Expression…", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(EDIT, 14., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.edit_watch(Some(&expression), w, cx);
                                })),
                        )
                        .child(
                            tool_button(("remove-watch", index), "Remove Expression", cx)
                                .size(px(17.))
                                .invisible()
                                .group_hover("debug-value", |s| s.visible())
                                .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.debug.watches.retain(|watch| watch.name != remove);
                                    cx.notify();
                                })),
                        )
                    }),
            );
            if expanded {
                self.variable_rows(Some(id), depth + 1, offset, rows, cx);
            }
        }
    }
}
