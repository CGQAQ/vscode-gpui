//! The sign beside the name of a terminal, and what a terminal says about
//! itself: its process, how a task is doing, the bell.
use super::*;
use crate::{
    host::terminals::TaskState as State,
    theme::Palette,
    workbench::{
        locale::{Tooltip, phrase},
        view::{self, language_status::turning},
    },
};
use gpui::{SharedString, Svg, anchored, deferred};

#[cfg(feature = "smoke")]
#[path = "../smoke/terminal_told.rs"]
pub(in crate::workbench) mod probe;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Debug, PartialEq)]
struct Sign {
    icon: &'static str,
    glyph: char,
    level: Level,
}

const fn sign(icon: &'static str, glyph: char, level: Level) -> Sign {
    Sign { icon, glyph, level }
}

trait Shown {
    fn sign(self) -> Sign;
    fn words(self, waits: bool) -> &'static str;
}

impl Shown for State {
    fn sign(self) -> Sign {
        match self {
            Self::Running => sign("loading", '\u{eb19}', Level::Info),
            Self::Succeeded => sign("check", '\u{eab2}', Level::Info),
            Self::Errors => sign("error", '\u{ea87}', Level::Error),
            Self::Warnings => sign("warning", '\u{ea6c}', Level::Warning),
            Self::Infos => sign("info", '\u{ea74}', Level::Info),
        }
    }

    /// `waits` is for a task that goes on with the next change of a file.
    fn words(self, waits: bool) -> &'static str {
        match (self, waits) {
            (Self::Running, _) => "Task is running",
            (Self::Succeeded, false) => "Task succeeded",
            (Self::Succeeded, true) => "Task succeeded and waiting...",
            (Self::Errors, false) => "Task has errors",
            (Self::Errors, true) => "Task has errors and is waiting...",
            (Self::Warnings, false) => "Task has warnings",
            (Self::Warnings, true) => "Task has warnings and is waiting...",
            (Self::Infos, false) => "Task has infos",
            (Self::Infos, true) => "Task has infos and is waiting...",
        }
    }
}

/// The worst of what there is to say. The first one wins if two are as bad.
fn worst(stale: bool, bell: bool, task: Option<State>) -> Option<Sign> {
    let stale = stale.then(|| sign("warning", '\u{ea6c}', Level::Warning));
    let bell = bell.then(|| sign("bell", '\u{eaa2}', Level::Warning));
    let signs = [stale, bell, task.map(State::sign)].into_iter().flatten();
    signs.reduce(|best, other| {
        if other.level > best.level {
            other
        } else {
            best
        }
    })
}

impl Pane {
    fn sign(&self) -> Option<Sign> {
        let task = self.task.map(|(state, _)| state);
        worst(self.added.stale.is_some(), self.bell.is_some(), task)
    }

    pub(super) fn has_sign(&self) -> bool {
        self.sign().is_some()
    }

    /// The state in one or two words, for a screen reader.
    pub(super) fn state_words(&self) -> &'static str {
        match self.task {
            Some((state, waits)) => state.words(waits),
            None => "",
        }
    }

    /// The name and all there is to know about it.
    pub(super) fn tip(&self, name: String, cx: &gpui::App) -> SharedString {
        let term = self.terminal.read(cx);
        let say = |text: String| phrase(&text).into_owned();
        let state = self.task.map(|(state, waits)| state.words(waits));
        let parts = [
            Some(name),
            (term.number()).map(|pid| say(format!("Process ID (PID): {pid}"))),
            (term.command_line()).map(|line| say(format!("Command line: {line}"))),
            self.added.stale.clone(),
            self.bell.as_ref().map(|_| say("Bell".into())),
            state.map(|words| say(words.into())),
        ];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        parts.join("\n\n").into()
    }
}

impl Workbench {
    pub(super) fn terminal_sign(
        &self,
        pane: &Pane,
        colors: Palette,
        cx: &gpui::App,
    ) -> Option<Svg> {
        let mut sign = pane.sign()?;
        let turns = sign.icon == "loading" && self.tab_setting("enableAnimation") != false;
        if sign.icon == "loading" && !turns {
            (sign.icon, sign.glyph) = ("play", '\u{eb2c}');
        }
        let color = match sign.level {
            Level::Error => theme::tint(cx, "list.errorForeground", 0xf88070, 0xb01011),
            Level::Warning => theme::tint(cx, "list.warningForeground", 0xcca700, 0x855f00),
            Level::Info => colors.text,
        };
        let glyph = self.product_icons.get(sign.icon, icons::drawn(sign.glyph));
        let picture = view::icon(glyph, 14., color);
        Some(if turns { turning(picture) } else { picture })
    }

    /// Show what the mouse would bring up at the terminal in front.
    pub(super) fn hover_terminal(&mut self, w: &gpui::Window, cx: &mut Context<Self>) {
        if !self.tab_open(Bottom::Terminal) {
            return;
        }
        let list = &self.terminals.list;
        let at = list.at.filter(|_| list.focus.is_focused(w));
        self.terminals.hover = at.or(self.terminals.layout.selected);
        cx.notify();
    }

    /// The text that a key brought up, for a place at the terminal.
    pub(super) fn terminal_hover(&self, id: Id, cx: &mut Context<Self>) -> Option<Div> {
        if self.terminals.hover != Some(id) {
            return None;
        }
        let pane = self.terminals.panes.get(&id)?;
        let text = pane.tip(pane.face.label.whole(" - "), cx);
        let tip = cx.new(|_| Tooltip::new(text));
        let close = cx.listener(|app, _, _, cx| {
            app.terminals.hover = None;
            cx.notify();
        });
        let tip = div().id("terminal-hover").occlude().child(tip);
        let tip = anchored()
            .snap_to_window_with_margin(px(4.))
            .child(tip.on_mouse_down_out(close));
        let place = div().absolute().left(px(16.)).top(px(list::ROW));
        Some(place.child(deferred(tip).with_priority(2)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_sign_is_shown() {
        let icon = |stale, bell, task| worst(stale, bell, task).map(|sign| sign.icon);
        assert_eq!(icon(false, false, None), None);
        assert_eq!(icon(false, false, Some(State::Running)), Some("loading"));
        assert_eq!(icon(false, true, Some(State::Succeeded)), Some("bell"));
        assert_eq!(icon(false, true, Some(State::Errors)), Some("error"));
        assert_eq!(icon(true, true, Some(State::Warnings)), Some("warning"));
        assert_eq!(icon(true, true, None), Some("warning"));
    }

    #[test]
    fn only_a_task_that_watches_waits() {
        assert_eq!(State::Errors.words(false), "Task has errors");
        assert!(State::Errors.words(true).ends_with("is waiting..."));
        let read = |text: &str| serde_json::from_str::<State>(text).unwrap();
        assert_eq!(read("\"running\""), State::Running);
        assert_eq!(read("\"infos\""), State::Infos);
    }
}
