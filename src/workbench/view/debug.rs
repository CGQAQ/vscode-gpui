mod disassembly;
mod exception;
mod exception_box;
mod launcher;
mod memory;
mod notebook_variables;
mod point_widget;
mod points;
mod scripts;
pub(super) mod values;
use super::*;
use crate::workbench::debug::{
    DataEdit, DataField, FramePart, FunctionEdit, FunctionField, Tone, Toolbar, data_menu,
    disassembly::OPEN as OPEN_DISASSEMBLY,
    function_menu, list, session_menu,
    stack::{COLLAPSE as COLLAPSE_STACK, StackRow},
    values::Pane,
    welcome,
};
use crate::workbench::list_commands::List;
use crate::workbench::locale::NativeMenu;
use crate::workbench::menus::{MenuSpot, between};
use gpui::{AnyElement, ScrollHandle, canvas};
use std::ops::Range;
use std::{rc::Rc, sync::LazyLock};
static GRIP: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb04}').unwrap());
static DATA: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eaa9}').unwrap());
static RESTART_FRAME: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb90}').unwrap());
static STEP_BACK: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb8f}').unwrap());
static REVERSE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb8e}').unwrap());
static TARGET: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebf8}').unwrap());
static RESTART: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ead2}').unwrap());
static DISCONNECT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ead0}').unwrap());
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

const STACK: &str = "debug/callstack/context";

fn section(
    index: usize,
    title: impl Into<SharedString>,
    collapsed: bool,
    side: Side,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let title = title.into();
    heading(title.clone(), collapsed, side, cx)
        .id(("debug-section", index))
        .named(Role::Button, title)
        .aria_expanded(!collapsed)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.toggle_debug_section(index, cx)))
}

fn heading(title: impl Into<SharedString>, collapsed: bool, side: Side, cx: &gpui::App) -> Div {
    let colors = theme::palette(cx);
    header_colors(row(), side, cx)
        .flex_shrink_0()
        .h(px(27.))
        .gap(px(5.))
        .pl(px(6.))
        .mt(px(8.))
        .border_t_1()
        .border_color(header_line(side, false, cx))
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
        .child(title.into())
}

/// In the chosen row of a list: scrolls it into view once after a key, and
/// notes where it is.
fn in_view<T>(list: &list::List<T>, scroll: &ScrollHandle) -> impl IntoElement + use<T> {
    let (reveal, place) = (list.reveal.clone(), list.place.clone());
    let scroll = scroll.clone();
    canvas(
        move |mut bounds, w, _| {
            let view = scroll.bounds();
            let above = view.top() - bounds.top();
            let below = bounds.bottom() - view.bottom();
            if reveal.take() && (above > px(0.) || below > px(0.)) {
                let by = if above > px(0.) { above } else { -below };
                let mut offset = scroll.offset();
                offset.y += by;
                scroll.set_offset(offset);
                bounds.origin.y += by;
                w.request_animation_frame();
            }
            place.set(Some(bounds));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

impl Workbench {
    /// A button in the header of a section.
    fn header_button(
        &self,
        bar: &Bar,
        id: &'static str,
        title: &'static str,
        glyph: &[u8],
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let button = tool_button(id, title, cx)
            .size(px(19.))
            .child(icon(glyph, 14., colors.sidebar_text))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.command(&Cmd(id), w, cx);
            }));
        self.on_bar(bar, id, title, button, cx)
    }
}

/// What a session or a thread does. One that stopped has a background.
fn state_label(state: &str, paused: bool, cx: &gpui::App) -> Div {
    let colors = theme::palette(cx);
    let kind = match state.to_lowercase().contains("exception") {
        true => "exception",
        false => "state",
    };
    let name = |part| format!("debugView.{kind}Label{part}");
    let label = div().min_w_0().truncate().child(state.to_owned());
    if !paused {
        return label.text_color(rgb(colors.dim));
    }
    label
        .px(px(3.))
        .rounded(px(3.))
        .bg(theme::line(cx, &name("Background")))
        .text_color(rgb(theme::named(cx, &name("Foreground"), colors.sidebar)))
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
        .named(Role::Button, title)
        .h(px(25.))
        .px(px(7.))
        .justify_center()
        .rounded(px(3.))
        .cursor_pointer()
        .hover(|s| s.hovered(colors))
        .text_color(rgb(colors.link))
        .child(content)
        .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}

/// Where a button of the toolbar is among those of extensions. The numbers are
/// those of Code - OSS.
fn toolbar_order(id: &str) -> f64 {
    match id {
        "debug.start" | "debug.pause" => 10.,
        "debug.next" => 20.,
        "debug.stepIn" => 30.,
        "debug.stepOut" => 40.,
        "debug.stepBack" => 50.,
        "debug.reverseContinue" => 55.,
        "debug.stepIntoTarget" => 57.,
        "debug.restart" => 60.,
        "debug.stop" | "debug.disconnect" => 70.,
        _ => 100.,
    }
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
        let is_chosen = self.debug.stack.chosen == Some(StackRow::Thread(id));
        let tip = format!(
            "{} (#{}): {}",
            thread.name,
            id,
            thread.reason.as_deref().unwrap_or("Running")
        );
        let spot = MenuSpot::new(STACK, thread.menu, json!({"session":session, "thread":id}));
        let has_menu = self.debug.ends_threads || !self.spot_entries(&spot).is_empty();
        let bar = self.row_buttons(
            "thread",
            self.debug.stack.focus.as_ref().filter(|_| is_chosen),
            &id,
        );
        let line = row()
            .id(("debug-thread", index))
            .group("debug-thread")
            .role(Role::TreeItem)
            .says(roles::words([
                &*thread.name,
                thread.reason.as_deref().unwrap_or("Running"),
            ]))
            .follows(is_chosen, self)
            .relative()
            .h(px(23.))
            .px(px(8.))
            .gap(px(5.))
            .flex_shrink_0()
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .when(selected, |s| s.chosen(colors))
            .when(thread.paused, |s| {
                let session = session.clone();
                s.cursor_pointer()
                    .when(!selected, |s| s.hover(|s| s.hovered(colors)))
                    .child(
                        div()
                            .id("arrow")
                            .child(icon(
                                match self.debug.shows_frames(id) {
                                    true => icons::CHEVRON_DOWN,
                                    false => icons::CHEVRON_RIGHT,
                                },
                                13.,
                                colors.sidebar_text,
                            ))
                            .when(selected, |s| {
                                s.on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.choose_stack_row(StackRow::Thread(id), w, cx);
                                    app.toggle_thread(id, w, cx);
                                }))
                            }),
                    )
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.choose_stack_row(StackRow::Thread(id), w, cx);
                        if app.debug.session_id == session {
                            app.debug_thread_action("thread", id, revision);
                        }
                    }))
            })
            .when(is_chosen, |s| {
                s.bg(rgb(colors.hover)).outlined(colors).child(in_view(
                    &self.debug.stack,
                    self.debug_scroll(Inner::CallStack),
                ))
            })
            .when(has_menu, |s| {
                let spot = spot.clone();
                s.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        app.choose_stack_row(StackRow::Thread(id), w, cx);
                        let mut menu = NativeMenu::new();
                        if app.debug.ends_threads {
                            let end = Box::new(Cmd("debug.terminateThread"));
                            menu = menu.menu("Terminate Thread", end);
                        }
                        let menu = app.spot_menu(menu, &spot);
                        if !menu.is_empty() {
                            menu_key::show("thread", menu, event.position, w, cx);
                        }
                    }),
                )
            })
            .when(!thread.paused, |s| s.child(div().w(px(13.))))
            .child(div().flex_1().min_w_0().truncate().child(self.frame_title(
                &StackRow::Thread(id),
                &thread.name,
                cx,
            )))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .child(state_label(
                        thread.reason.as_deref().unwrap_or("Running"),
                        thread.paused,
                        cx,
                    )),
            )
            .when(
                thread.paused && self.debug.single_thread && self.debug.supports_step_back,
                |s| {
                    let session = session.clone();
                    s.child(
                        self.in_row(
                            "reverse",
                            tool_button(
                                "reverseContinueThread",
                                "Reverse Continue This Thread",
                                cx,
                            )
                            .size(px(19.))
                            .child(icon(
                                self.product_icons.get("debug-reverse-continue", &REVERSE),
                                14.,
                                colors.link,
                            ))
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    if app.debug.session_id == session {
                                        app.debug_thread_action(
                                            "reverseContinueThread",
                                            id,
                                            revision,
                                        );
                                    }
                                },
                            )),
                            cx,
                        ),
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
                    self.in_row(
                        "run",
                        tool_button(action, title, cx)
                            .size(px(19.))
                            .child(icon(glyph, 14., colors.link))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                if app.debug.session_id == session {
                                    app.debug_thread_action(action, id, revision);
                                }
                            })),
                        cx,
                    ),
                )
            })
            .children(self.spot_buttons(&spot, "debug-thread", is_chosen, cx));
        bar.close(line, cx)
    }

    /// The row that shows the frames behind it.
    fn quiet_frames(&self, group: Range<usize>, indent: f32, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme::palette(cx);
        let row = StackRow::Quiet(self.debug.frames[group.start].id);
        let is_chosen = self.debug.stack.chosen.as_ref() == Some(&row);
        let name = self.debug.quiet_name(group.clone());
        list_row(group.start, false, colors)
            .says(name.clone())
            .follows(is_chosen, self)
            .relative()
            .flex_shrink_0()
            .pl(px(indent))
            .when(is_chosen, |s| {
                s.bg(rgb(colors.hover)).outlined(colors).child(in_view(
                    &self.debug.stack,
                    self.debug_scroll(Inner::CallStack),
                ))
            })
            .text_color(rgb(colors.link))
            .child(self.frame_title(&row, &name, cx))
            .on_click(cx.listener(move |app, _, w, cx| {
                app.choose_stack_row(row.clone(), w, cx);
                app.open_stack_row(&row, w, cx);
            }))
            .into_any_element()
    }

    fn frame_rows(
        &self,
        mut body: Stateful<Div>,
        indent: f32,
        hides: &dyn Fn(&StackRow) -> bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        for part in self.debug.frame_parts() {
            let i = match part {
                FramePart::One(ix) => ix,
                FramePart::Quiet(group) => {
                    if hides(&StackRow::Quiet(self.debug.frames[group.start].id)) {
                        continue;
                    }
                    let row = self.quiet_frames(group, indent, cx);
                    body = body.child(row);
                    continue;
                }
            };
            let frame = &self.debug.frames[i];
            let id = frame.id;
            if hides(&StackRow::Frame(id)) {
                continue;
            }
            let is_chosen = self.debug.stack.chosen == Some(StackRow::Frame(id));
            let is_selected = Some(id) == self.debug.selected;
            let restart = self.debug.restart_target(frame);
            let context = self.debug.context.clone();
            let target = json!({"session":self.debug.session_id, "frame":id});
            let spot = MenuSpot::new(STACK, frame.menu, target);
            let location = self.debug.frame_place(frame);
            let tip = frame.tip();
            let is_dim = frame.quiet || tip.is_empty();
            let bar = self.row_buttons(
                "frame",
                self.debug.stack.focus.as_ref().filter(|_| is_chosen),
                &id,
            );
            let line = list_row(i, is_selected, colors)
                .says(roles::words([&*frame.name, &location]))
                .follows(is_chosen, self)
                .group("debug-frame")
                .relative()
                .flex_shrink_0()
                .pl(px(indent))
                .when(is_chosen, |s| {
                    s.when(!is_selected, |s| s.bg(rgb(colors.hover)).outlined(colors))
                        .child(in_view(
                            &self.debug.stack,
                            self.debug_scroll(Inner::CallStack),
                        ))
                })
                .when(is_dim, |s| s.text_color(rgb(colors.dim)))
                .when(frame.label, |s| s.italic())
                .child(div().truncate().child(self.frame_title(
                    &StackRow::Frame(id),
                    &frame.name,
                    cx,
                )))
                .child(spacer())
                .child(
                    div()
                        .id(("frame-place", i))
                        .truncate()
                        .text_color(rgb(colors.dim))
                        .child(location)
                        .when(!tip.is_empty(), |s| {
                            s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                .tooltip_show_delay(tip_delay::delay())
                        }),
                )
                .on_mouse_down(MouseButton::Right, {
                    let restart = restart.clone();
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        app.choose_stack_row(StackRow::Frame(id), w, cx);
                        let mut menu = NativeMenu::new();
                        if let Some(target) = &restart {
                            menu = menu.menu("Restart Frame", Box::new(target.clone()));
                        }
                        let mut frames = app.debug.frames.iter();
                        if (frames.find(|f| f.id == id))
                            .is_some_and(|frame| app.debug.frame_disassembles(frame))
                        {
                            let open = Box::new(Cmd(OPEN_DISASSEMBLY));
                            menu = menu.menu("Open Disassembly View", open);
                        }
                        let menu =
                            menu.menu("Copy Call Stack", Box::new(Cmd("debug.copyStackTrace")));
                        let menu = app.spot_menu(menu, &spot);
                        menu_key::show("frame", menu, event.position, w, cx);
                    })
                })
                .when_some(restart, |s, action| {
                    s.child(
                        self.in_row(
                            "restart",
                            tool_button(("restart-frame", i), "Restart Frame", cx)
                                .size(px(17.))
                                .when(!is_chosen, |s| {
                                    s.invisible().group_hover("debug-frame", |s| s.visible())
                                })
                                .child(icon(&RESTART_FRAME, 15., colors.sidebar_text))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.restart_debug_frame(&action, w, cx);
                                })),
                            cx,
                        ),
                    )
                })
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.choose_stack_row(StackRow::Frame(id), w, cx);
                    if this.debug.context == context {
                        this.select_debug_frame(id);
                    }
                }));
            body = body.child(bar.close(line, cx));
        }
        body.when(self.debug.more_frames && !hides(&StackRow::More), |s| {
            let context = self.debug.context.clone();
            let is_chosen = self.debug.stack.chosen == Some(StackRow::More);
            s.child(
                list_row(self.debug.frames.len(), false, colors)
                    .says("Load More Stack Frames")
                    .follows(is_chosen, self)
                    .relative()
                    .flex_shrink_0()
                    .pl(px(indent))
                    .when(is_chosen, |s| {
                        s.bg(rgb(colors.hover)).outlined(colors).child(in_view(
                            &self.debug.stack,
                            self.debug_scroll(Inner::CallStack),
                        ))
                    })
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
    ) -> Stateful<Div> {
        self.tool_row("debug", "Debug", cx, |cx| {
            self.debug_buttons(location, width, height, cx)
        })
    }

    fn debug_buttons(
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
        let shows_children = self.debug_flag("debug.showSubSessionsInToolBar");
        let stop_label = match selected {
            Some(s) if s.managed && !shows_children => "Stop Parent and Managed Sessions (⇧F5)",
            Some(s) if s.stop_all => "Stop Launch Group (⇧F5)",
            _ => "Stop (⇧F5)",
        };
        let attached = selected.is_some_and(|s| s.attached);
        let reverse = self.debug.can_reverse() && can_pause;
        let ink = |name, dark, light| {
            theme::tint(cx, &format!("debugIcon.{name}Foreground"), dark, light)
        };
        let step = |name| ink(name, 0x75beff, 0x007acc);
        let end = |name| ink(name, 0xf48771, 0xa1260d);
        let toolbar = [
            (
                paused,
                "debug.start",
                RESUME,
                "Continue (F5)",
                step("continue"),
            ),
            (
                paused,
                "debug.next",
                OVER,
                "Step Over (F10)",
                step("stepOver"),
            ),
            (
                paused,
                "debug.stepIn",
                INTO,
                "Step Into (F11)",
                step("stepInto"),
            ),
            (
                paused,
                "debug.stepOut",
                OUT,
                "Step Out (⇧F11)",
                step("stepOut"),
            ),
            (
                reverse,
                "debug.stepBack",
                self.product_icons.get("debug-step-back", &STEP_BACK),
                "Step Back",
                step("stepBack"),
            ),
            (
                reverse,
                "debug.reverseContinue",
                self.product_icons.get("debug-reverse-continue", &REVERSE),
                "Reverse Continue",
                step("stepBack"),
            ),
            (
                paused && self.debug.supports_targets,
                "debug.stepIntoTarget",
                &TARGET,
                "Step Into Target…",
                step("stepInto"),
            ),
            (
                self.debug.status == Status::Running && can_pause,
                "debug.pause",
                PAUSE,
                "Pause (F6)",
                step("pause"),
            ),
            (
                true,
                "debug.restart",
                self.product_icons.get("debug-restart", &RESTART),
                if cfg!(target_os = "macos") {
                    "Restart (⇧⌘F5)"
                } else {
                    "Restart (Ctrl+Shift+F5)"
                },
                ink("restart", 0x89d185, 0x388a34),
            ),
            (!attached, "debug.stop", STOP, stop_label, end("stop")),
            (
                attached,
                "debug.disconnect",
                self.product_icons.get("debug-disconnect", &DISCONNECT),
                "Disconnect (⇧F5)",
                end("disconnect"),
            ),
            (
                true,
                "debug.selectAndStart",
                icons::ADD,
                "Start a New Debug Session",
                colors.sidebar_text,
            ),
        ];
        let floating = location == Toolbar::Floating;
        let (count, session_name) = self.debug.toolbar_sessions(shows_children);
        let session_name = session_name.to_owned();
        let switch = location != Toolbar::Docked && count > 1;
        let own = self.toolbar(toolbars::DEBUG, cx);
        let shown = toolbar.into_iter().filter(|item| item.0);
        let controls = shown
            .filter_map(|(_, id, glyph, title, color)| {
                let button = control(id, icon(glyph, 16., color), title, cx)
                    .px(px(5.))
                    .flex_shrink_0();
                let button = self.on_bar(&own, id, toolbars::plain(title), button, cx)?;
                Some((toolbar_order(id), button))
            })
            .collect::<Vec<_>>();
        let spot = MenuSpot::new("debug/toolBar", Some(0), json!({}));
        let added = self.spot_entries(&spot).iter().enumerate();
        let added = added.filter(|(_, item)| item.id.is_some() && item.visible & 1 != 0);
        let added = added.filter_map(|(index, item)| {
            let button = self.spot_button(("debug-place", index), &spot, item, cx);
            let button = button.w(px(26.)).h(px(25.)).flex_shrink_0();
            let order = (item.group == "navigation").then_some(item.order);
            let name = menus::entry_name(item);
            let button = self.on_bar_as(&own, name, item.title.clone(), None, button, cx)?;
            Some((order, button))
        });
        let mut controls = between(controls, added.collect::<Vec<_>>());
        controls.extend(self.hidden_button(&own, "debug-hidden", cx));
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
                        .tooltip_show_delay(tip_delay::delay())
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
            let session = control(
                "debug.selectToolbarSession",
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(12.))
                            .child(session_name),
                    )
                    .child(icon(icons::CHEVRON_DOWN, 12., colors.text)),
                "Select Debug Session",
                cx,
            );
            let session = session.w(px(120.)).text_color(rgb(colors.text));
            s.child(self.in_header(session, cx))
        })
    }

    pub(super) fn run_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.empty_view(welcome::VIEW, &self.debug_welcome(cx), cx)
    }

    pub(super) fn debug_view(&self, cx: &mut Context<Self>) -> Div {
        if !self.trust.trusted {
            return self.restricted_panel("Debugging", cx);
        }
        let colors = theme::palette(cx);
        let mut list = col().flex_1().min_h_0();
        if self.inner_shown(Inner::Run) {
            let closed = self.debug.collapsed[welcome::SECTION];
            list = list.child(self.debug_header(Inner::Run, closed, cx));
            let content = (!closed).then(|| self.run_view(cx)).flatten();
            list = list.children(content.map(|s| s.flex_none()));
        }
        if self.debug.status != Status::Idle {
            let paused = self.debug.status == Status::Paused;
            let state = if paused {
                self.debug.words.as_deref().unwrap_or("Paused")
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
            ..,
        ] = self.debug.collapsed;
        let here = |inner| self.inner_shown(inner);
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
                let paused = session.status == Status::Paused;
                let id = session.id.clone();
                let clicked = session.clone();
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
                            .named(Role::Button, title.clone())
                            .min_w_0()
                            .truncate()
                            .child(member.name.clone())
                            .when(self.debug.session_id.as_ref() == Some(&member.id), |s| {
                                s.font_weight(FontWeight::SEMIBOLD)
                            })
                            .hover(|s| s.underline())
                            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                            .tooltip_show_delay(tip_delay::delay())
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                app.focus_debug_session(&target);
                            })),
                    );
                }
                let spoken = roles::words([&*session.name, state]);
                let spot = MenuSpot::new(STACK, session.menu, json!({"session":session.id}));
                let buttons = self.spot_buttons(&spot, "debug-session", selected.is_some(), cx);
                body = body.child(
                    row()
                        .id(("debug-session", index))
                        .group("debug-session")
                        .named(Role::Button, spoken)
                        .w_full()
                        .h(px(23.))
                        .pl(px(12. + self.indent_of(line.depth.min(5))))
                        .pr(px(12.))
                        .gap(px(6.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .when(selected.is_some(), |s| s.chosen(colors))
                        .when(selected.is_none(), |s| s.hover(|s| s.hovered(colors)))
                        .child(icon(ICON, 15., colors.icon))
                        .child(names)
                        .child(
                            div()
                                .text_size(px(11.))
                                .truncate()
                                .child(state_label(state, paused, cx)),
                        )
                        .children(buttons)
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                                cx.stop_propagation();
                                let menu = app.spot_menu(session_menu(&clicked), &spot);
                                menu_key::show("session", menu, event.position, w, cx);
                            }),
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
        let side = self.debug_side();
        if let Some(info) = &self.debug.exception_info {
            body = body.child(exception::section_view(info, exception_closed, side, cx));
        }
        for (inner, pane, closed) in [
            (Inner::Variables, Pane::Variables, variables_closed),
            (Inner::Watch, Pane::Watch, watches_closed),
        ] {
            if here(inner) {
                body = body
                    .child(self.debug_header(inner, closed, cx))
                    .when(!closed, |s| s.child(self.value_list(pane, cx)));
            }
        }
        if here(Inner::CallStack) {
            body = body.child(self.debug_header(Inner::CallStack, stack_closed, cx));
        }
        let mut body = col()
            .id("debug-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.debug.scroll)
            .child(body);
        if here(Inner::CallStack) && !stack_closed {
            body = body.child(self.stack_list(cx));
        }
        body = body.children(self.script_section(cx));
        if here(Inner::Breakpoints) {
            body = body
                .child(self.debug_header(Inner::Breakpoints, points_closed, cx))
                .when(!points_closed, |s| s.child(self.point_list(cx)));
        }
        body = body.children(self.notebook_variables(cx));
        list.child(body)
            .when(self.debug.status == Status::Paused, |s| {
                s.child(row().px(px(8.)).pb(px(8.)).child(control(
                    "debug.evaluate",
                    "Evaluate…",
                    "Evaluate Expression",
                    cx,
                )))
            })
    }

    /// The name at the start of a row, with what a search found in it.
    fn frame_title(&self, row: &StackRow, name: &str, cx: &gpui::App) -> gpui::StyledText {
        let whole = self.debug.stack_names(row).concat();
        let marks = self.part_runs(List::Stack, &whole, 0, name, cx);
        gpui::StyledText::new(SharedString::from(name.to_owned())).with_highlights(marks)
    }

    pub(super) fn stack_list(&self, cx: &mut Context<Self>) -> Div {
        let shown = (self.debug.stack.wanted.as_ref()).map(|_| self.debug.shown_stack());
        let hides = |row: &StackRow| shown.as_ref().is_some_and(|rows| !rows.contains(row));
        let mut stack = col()
            .id("call-stack")
            .rows("Call Stack", self.debug.frames.len())
            .w_full()
            .flex_shrink_0()
            .key_context("CallStack")
            .on_key_down(cx.listener(|app, event, w, cx| app.stack_key(event, w, cx)))
            .when_some(self.debug.stack.focus.as_ref(), |s, focus| {
                s.track_focus(focus)
            });
        if self.debug.threads.len() < 2 {
            let stack = self.frame_rows(stack, 18., &hides, cx);
            return self.with_field(List::Stack, stack, cx);
        }
        for (index, thread) in self.debug.threads.iter().enumerate() {
            if hides(&StackRow::Thread(thread.id)) {
                continue;
            }
            let selected = self.debug.thread_id == Some(thread.id);
            stack = stack.child(self.thread_row(index, thread, selected, cx));
            if self.debug.shows_frames(thread.id) {
                stack = self.frame_rows(stack, 33., &hides, cx);
            }
        }
        self.with_field(List::Stack, stack, cx)
    }

    fn debug_header(&self, inner: Inner, closed: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let list = inner.list().unwrap_or_default();
        let tools = self.section_toolbar(inner, cx);
        let title = cards::heading(inner.title());
        let header = section(list, title, closed, self.debug_side(), cx)
            .child(spacer())
            .pr(px(5.))
            .child(tools);
        let header = self.carried_view(header, inner.view(), cx);
        self.inner_menu(header, inner.view(), cx)
    }

    pub(super) fn debug_tools(&self, inner: Inner, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let buttons: &[(&'static str, &[u8], &'static str)] = match inner {
            Inner::Variables => &[("variables.collapse", icons::COLLAPSE, "Collapse All")],
            Inner::Watch => &[
                ("debug.watchAdd", icons::ADD, "Add Expression"),
                (
                    "debug.watchRefresh",
                    icons::REFRESH,
                    "Refresh Watch Expressions",
                ),
                ("debug.watchClear", icons::TRASH, "Remove All Expressions"),
                ("watch.collapse", icons::COLLAPSE, "Collapse All"),
            ],
            Inner::Breakpoints => return self.point_tools(cx),
            // One thread has no row of its own.
            Inner::CallStack if self.debug.threads.len() > 1 => {
                &[(COLLAPSE_STACK, icons::COLLAPSE, "Collapse All")]
            }
            _ => &[],
        };
        let bar = self.toolbar(toolbars::VIEW, cx);
        let mut tools = vec![];
        for (id, glyph, title) in buttons {
            tools.extend(self.header_button(&bar, id, title, glyph, cx));
        }
        let hidden = match inner {
            Inner::Watch => "watch-hidden",
            _ => "variables-hidden",
        };
        tools.extend(self.hidden_button(&bar, hidden, cx));
        tools
    }

    fn exception_row(
        &self,
        index: usize,
        point: &host::debug::ExceptionFilter,
        mode: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let help = point
            .description
            .clone()
            .unwrap_or_else(|| point.label.clone());
        let failed = point.verified == Some(false);
        let red = theme::named(cx, "errorForeground", colors.sidebar);
        let summary = point
            .message
            .clone()
            .or_else(|| failed.then(|| "Unverified Exception Breakpoint".to_owned()))
            .or_else(|| point.condition.clone());
        let help = match &summary {
            Some(detail) => format!("{help}\n{detail}"),
            None => help,
        };
        row()
            .id(("exception-filter", index))
            .ticked(Role::CheckBox, point.label.clone(), point.enabled)
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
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
                                .text_color(rgb(if failed { red } else { colors.dim }))
                                .child(detail),
                        )
                    }),
            )
            .children(mode.map(|mode| div().child(mode.to_owned())))
            .on_click(cx.listener(move |app, _, w, cx| app.edit_exception(index, false, w, cx)))
            .when(point.supports_condition || point.condition.is_some(), |s| {
                let (title, glyph) = if point.supports_condition {
                    ("Edit Exception Condition", EDIT)
                } else {
                    ("Clear Unsupported Condition", icons::CLOSE)
                };
                s.child(
                    self.in_row(
                        "edit",
                        tool_button(("edit-exception", index), title, cx)
                            .size(px(18.))
                            .child(icon(glyph, 14., colors.sidebar_text))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.edit_exception(index, true, w, cx);
                            })),
                        cx,
                    ),
                )
            })
    }

    fn function_row(
        &self,
        index: usize,
        point: &host::debug::FunctionBreakpoint,
        is_inactive: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        static FUNCTION: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb88}').unwrap());
        static UNVERIFIED: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eb87}').unwrap());
        let colors = theme::palette(cx);
        let (glyph, color) = match (point.enabled && !is_inactive, point.verified) {
            (false, _) => (&*FUNCTION, Tone::Off.color(cx)),
            (true, Some(false)) => (&*UNVERIFIED, Tone::Unverified.color(cx)),
            _ => (&*FUNCTION, Tone::On.color(cx)),
        };
        let words = point.words();
        let (summary, help) = (words.summary(), words.tip(is_inactive, ""));
        let menu_id = point.id.clone();
        let edit = FunctionEdit::at(&point.id, FunctionField::FunctionName);
        let toggle = FunctionEdit::at(&point.id, FunctionField::Enabled);
        let remove = FunctionEdit::at(&point.id, FunctionField::Remove);
        row()
            .id(("function-breakpoint", index))
            .named(Role::Button, point.function_name.clone())
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                if event.click_count() > 1 {
                    app.edit_function(&edit, w, cx);
                }
            }))
            .child(
                self.in_row(
                    "enable",
                    tool_button(
                        ("enable-function", index),
                        points::enable_title(point.enabled),
                        cx,
                    )
                    .size(px(18.))
                    .child(icon(glyph, 16., color))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.edit_function(&toggle, w, cx);
                    })),
                    cx,
                ),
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
                self.in_row(
                    "edit",
                    tool_button(("edit-function", index), "Edit Function Breakpoint", cx)
                        .size(px(18.))
                        .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_menu("breakpoint", function_menu(&menu_id), w, cx);
                        })),
                    cx,
                ),
            )
            .child(
                self.in_row(
                    "remove",
                    tool_button(("remove-function", index), "Remove Function Breakpoint", cx)
                        .size(px(18.))
                        .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.edit_function(&remove, w, cx);
                        })),
                    cx,
                ),
            )
    }

    fn data_row(
        &self,
        index: usize,
        point: &host::debug::DataBreakpoint,
        is_inactive: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        static UNVERIFIED: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eaa8}').unwrap());
        let colors = theme::palette(cx);
        let (glyph, color) = match (point.enabled && !is_inactive, point.verified) {
            (false, _) => (&*DATA, Tone::Off.color(cx)),
            (true, Some(false)) => (&*UNVERIFIED, Tone::Unverified.color(cx)),
            _ => (&*DATA, Tone::On.color(cx)),
        };
        let summary = point.summary();
        let help = point.words().tip(is_inactive, "");
        let menu_id = point.id.clone();
        let has_address = point.address.is_some();
        let toggle = DataEdit::at(&point.id, DataField::Enabled);
        let remove = DataEdit::at(&point.id, DataField::Remove);
        row()
            .id(("data-breakpoint", index))
            .w_full()
            .flex_shrink_0()
            .min_h(px(23.))
            .px(px(9.))
            .gap(px(4.))
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(
                self.in_row(
                    "enable",
                    tool_button(
                        ("enable-data", index),
                        points::enable_title(point.enabled),
                        cx,
                    )
                    .size(px(18.))
                    .child(icon(glyph, 16., color))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.edit_data(&toggle, w, cx);
                    })),
                    cx,
                ),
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
                self.in_row(
                    "edit",
                    tool_button(("edit-data", index), "Edit Data Breakpoint", cx)
                        .size(px(18.))
                        .child(icon(icons::ELLIPSIS, 15., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_menu("breakpoint", data_menu(&menu_id, has_address), w, cx);
                        })),
                    cx,
                ),
            )
            .child(
                self.in_row(
                    "remove",
                    tool_button(("remove-data", index), "Remove Data Breakpoint", cx)
                        .size(px(18.))
                        .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.edit_data(&remove, w, cx);
                        })),
                    cx,
                ),
            )
    }
}
