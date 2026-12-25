//! What rows of the call stack have: buttons for a program or a thread, and
//! menus. The table has both, as VS Code registers them.
use super::*;
use crate::workbench::{
    debug::StackCommand,
    menus::{
        items::{Fact, Facts, Row, flag},
        rows::{RowMenu, tools},
    },
};
use host::debug::{Session, Thread};

const MENU: &str = "DebugCallStackContext";

/// A program, or one of its threads.
#[derive(Clone)]
pub(super) struct Target {
    pub session: String,
    pub thread: Option<i64>,
}

impl Target {
    fn command(&self, id: &'static str) -> StackCommand {
        StackCommand {
            id,
            session: self.session.clone(),
            thread: self.thread,
        }
    }
}

fn session_facts(session: &Session) -> [Fact; 5] {
    [
        ("callStackItemType", "session".into()),
        ("callStackSessionIsAttach", flag(session.attached)),
        (
            "callStackItemStopped",
            flag(session.status == Status::Paused),
        ),
        ("callStackSessionHasOneThread", flag(session.single)),
        ("threadHasMultipleStackFrames", flag(session.deep)),
    ]
}

impl Workbench {
    /// Only the frames of one thread are here. Another one can have more
    /// than one frame.
    fn thread_facts(&self, thread: &Thread) -> [Fact; 3] {
        let debug = &self.debug;
        let is_known = debug.thread_id == Some(thread.id) && !debug.frames.is_empty();
        let deep = !is_known || debug.frames.len() > 1 || debug.more_frames;
        [
            ("callStackItemType", "thread".into()),
            ("callStackItemStopped", flag(thread.paused)),
            ("threadHasMultipleStackFrames", flag(deep)),
        ]
    }

    /// The state of the chosen program, for the toolbar.
    pub(super) fn toolbar_facts(&self) -> [Fact; 7] {
        let debug = &self.debug;
        let session = debug.active_session();
        let is = |yes: fn(&Session) -> bool| flag(session.is_some_and(yes));
        let state = match debug.status {
            Status::Idle => "inactive",
            Status::Starting => "initializing",
            Status::Running => "running",
            Status::Paused => "stopped",
        };
        [
            ("debugState", state.into()),
            ("focusedSessionIsNoDebug", is(|session| session.no_debug)),
            ("focusedSessionIsAttach", is(|session| session.attached)),
            ("terminateDebuggeeSupported", is(|session| session.detaches)),
            ("suspendDebuggeeSupported", is(|session| session.suspends)),
            ("stepBackSupported", flag(debug.supports_step_back)),
            (
                "threadHasMultipleStackFrames",
                flag(debug.frames.len() > 1 || debug.more_frames),
            ),
        ]
    }

    /// The mark of a command for a program, and its color.
    pub(super) fn debug_mark(&self, id: &str, cx: &gpui::App) -> (&[u8], u32) {
        let ink = |name, dark, light| {
            theme::tint(cx, &format!("debugIcon.{name}Foreground"), dark, light)
        };
        let step = |name| ink(name, 0x75beff, 0x007acc);
        let end = |name| ink(name, 0xf48771, 0xa1260d);
        let (name, own, color): (_, &[u8], _) = match id {
            "debug.pause" => ("debug-pause", PAUSE, step("pause")),
            "debug.next" => ("debug-step-over", OVER, step("stepOver")),
            "debug.stepIn" => ("debug-step-into", INTO, step("stepInto")),
            "debug.stepOut" => ("debug-step-out", OUT, step("stepOut")),
            "debug.stepBack" => ("debug-step-back", &STEP_BACK, step("stepBack")),
            "debug.reverseContinue" => ("debug-reverse-continue", &REVERSE, step("stepBack")),
            "debug.restart" => {
                let color = ink("restart", 0x89d185, 0x388a34);
                ("debug-restart", &RESTART, color)
            }
            "debug.stop" => ("debug-stop", STOP, end("stop")),
            "debug.disconnect" => ("debug-disconnect", &DISCONNECT, end("disconnect")),
            _ => ("debug-continue", RESUME, step("continue")),
        };
        (self.product_icons.get(name, own), color)
    }

    /// The buttons over the end of a row. They come with the pointer, and
    /// `shown` is for the row with the keyboard.
    fn stack_buttons(
        &self,
        facts: impl IntoIterator<Item = Fact>,
        target: &Target,
        spot: &MenuSpot,
        (group, selected, shown): (&'static str, bool, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        let no_debug = self.debug.active_session().is_some_and(|s| s.no_debug);
        let facts = Facts::default().with(facts);
        let facts = facts.with([("focusedSessionIsNoDebug", flag(no_debug))]);
        let mut own = vec![];
        for tool in tools(MENU, &facts) {
            let (glyph, color) = self.debug_mark(tool.id, cx);
            let command = target.command(tool.id);
            let button = tool_button(tool.id, tool.title, cx)
                .size(px(19.))
                .child(icon(glyph, 14., color));
            let button = match tool.enabled {
                true => {
                    let button = button.on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.run_in_row(&command, w, cx);
                    }));
                    self.in_row(tool.id, button, cx)
                }
                false => (button.opacity(0.5).cursor_default())
                    .on_click(|_, _, cx| cx.stop_propagation()),
            };
            own.push((tool.order, button));
        }
        let buttons = between(own, self.spot_tools(spot, group, cx));
        row_files::above_end(group, selected, theme::palette(cx))
            .when(shown, |s| s.visible())
            .children(buttons)
    }

    pub(super) fn thread_buttons(
        &self,
        thread: &Thread,
        target: &Target,
        spot: &MenuSpot,
        [selected, shown]: [bool; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let look = ("debug-thread", selected, shown);
        self.stack_buttons(self.thread_facts(thread), target, spot, look, cx)
    }

    pub(super) fn session_buttons(
        &self,
        session: &Session,
        spot: &MenuSpot,
        [selected, shown]: [bool; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let target = Target {
            session: session.id.clone(),
            thread: None,
        };
        let look = ("debug-session", selected, shown);
        self.stack_buttons(session_facts(session), &target, spot, look, cx)
    }

    pub(super) fn thread_menu(
        &self,
        target: &Target,
        spot: &MenuSpot,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
        let mut threads = self.debug.threads.iter();
        let Some(thread) = threads.find(|thread| Some(thread.id) == target.thread) else {
            return NativeMenu::new();
        };
        let own = target.clone();
        let menu = RowMenu::new(MENU)
            .with(self.thread_facts(thread))
            .more(self.alone(thread, target))
            .act(move |id| {
                Some(match id {
                    "debug.terminateThread" => Box::new(Cmd(id)),
                    _ => Box::new(own.command(id)),
                })
            });
        self.menu_of(menu, Some(spot), w, cx)
    }

    /// Some debuggers can let one thread go on while the others wait. VS Code
    /// has no command for it.
    fn alone(&self, thread: &Thread, target: &Target) -> Vec<Row> {
        let can = thread.paused && self.debug.single_thread && self.debug.threads.len() > 1;
        let back = can && self.debug.supports_step_back;
        let rows = [
            (can, 11., "Continue This Thread", "continueThread"),
            (
                back,
                12.,
                "Reverse Continue This Thread",
                "reverseContinueThread",
            ),
        ];
        let rows = rows.into_iter().filter(|row| row.0);
        rows.map(|(_, order, title, id)| Row {
            place: ("navigation", order),
            title: translated(title),
            action: Box::new(target.command(id)),
            enabled: true,
            checked: false,
        })
        .collect()
    }

    pub(super) fn session_menu(
        &self,
        id: &str,
        spot: &MenuSpot,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
        let mut sessions = self.debug.sessions.iter();
        let Some(session) = sessions.find(|session| session.id == id) else {
            return NativeMenu::new();
        };
        let target = Target {
            session: id.to_owned(),
            thread: None,
        };
        let menu = RowMenu::new(MENU)
            .with(session_facts(session))
            .act(move |id| Some(Box::new(target.command(id))));
        self.menu_of(menu, Some(spot), w, cx)
    }

    pub(super) fn frame_menu(
        &self,
        id: i64,
        spot: &MenuSpot,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
        let mut frames = self.debug.frames.iter();
        let frame = frames.find(|frame| frame.id == id);
        let restart = frame.and_then(|frame| self.debug.restart_target(frame));
        let menu = RowMenu::new(MENU)
            .with([
                ("callStackItemType", "stackFrame".into()),
                ("stackFrameSupportsRestart", flag(restart.is_some())),
            ])
            .act(move |id| {
                Some(match &restart {
                    Some(target) if id == "debug.restartFrame" => Box::new(target.clone()),
                    _ => Box::new(Cmd(id)),
                })
            });
        self.menu_of(menu, Some(spot), w, cx)
    }
}
