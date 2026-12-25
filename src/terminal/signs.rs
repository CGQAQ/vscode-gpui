//! Signs beside commands: how each one ended, a bar along the one under the
//! mouse, and a lamp where something can be tried.
use super::{
    buffer::Line,
    fixes::{self, Fix},
    marks::{Command, Marks},
    *,
};
use crate::{
    theme,
    workbench::{
        ages,
        icons::codicon,
        locale::{Tooltip, phrase, translated},
    },
};
use gpui::{ClickEvent, Div, SharedString, Stateful, rgba};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The space at the left of the text.
const GUTTER: f32 = 16.;

/// Which signs there are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shows {
    pub gutter: bool,
    /// Beside the scroll bar.
    pub ruler: bool,
    guide: bool,
    lamp: bool,
}

impl Shows {
    pub fn read(get: impl Fn(&str) -> Value) -> Self {
        let place = get("shellIntegration.decorationsEnabled");
        let shows =
            |other| !matches!(place.as_str(), Some(name) if name == other || name == "never");
        Self {
            gutter: shows("overviewRuler"),
            ruler: shows("gutter"),
            guide: get("shellIntegration.showCommandGuide") != false,
            lamp: get("shellIntegration.quickFixEnabled") != false,
        }
    }
}

#[derive(Default)]
pub(super) struct Signs {
    /// The prompt of the command under the mouse.
    over: Option<Line>,
    /// The prompt of the command that has a menu.
    chosen: Option<Line>,
    /// Where they are offered.
    fixes: Option<(Line, Vec<Fix>)>,
}

impl Signs {
    /// Someone types, or the mouse is somewhere else.
    pub fn leave(&mut self) {
        self.over = None;
    }
}

/// How a command ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum State {
    /// Not yet, or it was empty.
    Open,
    Well,
    Badly,
}

impl State {
    pub fn of(command: &Command) -> Self {
        match command.code {
            None => Self::Open,
            Some(0) => Self::Well,
            Some(_) => Self::Badly,
        }
    }

    pub fn color(self, cx: &App) -> gpui::Rgba {
        let kind = cx.global::<theme::Active>().kind.as_str();
        let (key, dark, light) = match (self, kind) {
            (Self::Open, "hcDark") => ("default", 0xffffff80, 0),
            (Self::Open, _) => ("default", 0xffffff40, 0x00000040),
            (Self::Well, "hcLight") => ("success", 0, 0x007100ff),
            (Self::Well, _) => ("success", 0x1b81a8ff, 0x2090d3ff),
            (Self::Badly, "hcLight") => ("error", 0, 0xb5200dff),
            (Self::Badly, _) => ("error", 0xf14c4cff, 0xe51400ff),
        };
        let key = format!("terminalCommandDecoration.{key}Background");
        rgba(theme::ink(cx, &key, dark, light))
    }
}

/// How long something took, in the words of VS Code.
fn span(time: Duration) -> String {
    let ms = time.as_millis();
    let round = |unit: u128| (ms + unit / 2) / unit;
    match ms {
        0..1000 => format!("{ms}ms"),
        1000..60_000 => format!("{}s", ms as f64 / 1000.),
        60_000..3_600_000 => format!("{} mins", round(60_000)),
        3_600_000..86_400_000 => format!("{} hrs", round(3_600_000)),
        _ => format!("{} days", round(86_400_000)),
    }
}

/// What the sign of a command says about it.
fn about(command: &Command, now: SystemTime) -> String {
    let seconds = |time: SystemTime| {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        since.as_secs() as i64
    };
    let ago = (command.began)
        .map(|began| ages::from_now(seconds(now), seconds(began), true, false))
        .unwrap_or_default();
    let took = command.took.map(span);
    // Whole sentences, as language packs have them.
    let text = match (took, command.code) {
        (Some(took), None | Some(0)) => format!("Command executed {ago} and took {took}"),
        (Some(took), Some(-1)) => format!("Command executed {ago}, took {took} and failed"),
        (Some(took), Some(code)) => {
            format!("Command executed {ago}, took {took} and failed (Exit Code {code})")
        }
        (None, None | Some(0)) => format!("Command executed {ago}"),
        (None, Some(-1)) => format!("Command executed {ago} and failed"),
        (None, Some(code)) => format!("Command executed {ago} and failed (Exit Code {code})"),
    };
    match ago.is_empty() {
        true => text.replacen("executed ", "executed", 1),
        false => phrase(&text).into_owned(),
    }
}

/// The commands with a sign in these rows, each with its row.
fn signs(marks: &Marks, view: Line, rows: u16) -> Vec<(u16, Command)> {
    let end = view + Line::from(rows);
    let done = marks.on(0..end).iter().rev();
    let done = done.take_while(|command| command.whole().end > view);
    let now = marks.now().filter(|now| now.has_input());
    let all = now.into_iter().chain(done);
    all.filter(|command| (view..end).contains(&command.row()))
        .map(|command| ((command.row() - view) as u16, command.clone()))
        .collect()
}

impl Terminal {
    /// All signs in view.
    pub(super) fn sign_views(
        &self,
        buffer: &mut Buffer,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut views = vec![];
        if buffer.screen().alternate_screen() {
            return views;
        }
        let shows = self.options.signs;
        let (view, rows) = (buffer.view(), buffer.screen().size().0);
        if let Some(over) = self.signs.over
            && shows.guide
            && let Some(command) = buffer.marks().around(over)
        {
            let whole = command.whole();
            let cell = self.look.cell.height;
            let first = whole.start.max(view);
            let last = whole.end.min(view + Line::from(rows));
            if first < last {
                let bar = self.beside((first - view) as u16).left_0().w(px(3.));
                let bar = bar.h(cell * (last - first) as f32);
                views.push(bar.bg(guide(cx)).into_any_element());
            }
        }
        let lamp = self.lamp_row(buffer);
        if shows.gutter {
            for (row, command) in signs(buffer.marks(), view, rows) {
                if lamp != Some(row) {
                    views.push(self.sign(row, command, cx));
                }
            }
        }
        if let Some(row) = lamp {
            let color = theme::ink(cx, "editorLightBulb.foreground", 0xffcc00ff, 0xddb100ff);
            let lamp = self
                .icon(row, '\u{ea61}', rgba(color))
                .id("terminal-fixes")
                .role(gpui::Role::Button)
                .aria_label(translated("Show Terminal Quick Fixes"))
                .cursor_pointer()
                .tooltip(|w, cx| Tooltip::new("Show Terminal Quick Fixes").build(w, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|_, event: &ClickEvent, _, cx| {
                    cx.emit(Wish::Fixes(event.position()));
                }));
            views.push(lamp.into_any_element());
        }
        views
    }

    /// Something in the space at the left of a row.
    fn beside(&self, row: u16) -> Div {
        let cell = self.look.cell.height;
        div().absolute().top(self.top_of(row)).h(cell)
    }

    /// From the top of the terminal to a row.
    pub(super) fn top_of(&self, row: u16) -> Pixels {
        let hidden = self.place.origin.y - self.bounds.origin.y;
        px(5.) - hidden + self.look.cell.height * f32::from(row)
    }

    fn icon(&self, row: u16, ch: char, color: gpui::Rgba) -> Div {
        // Icons fit letters of 14 pixels.
        let size = (self.look.size / px(14.) * GUTTER).min(GUTTER);
        let icon = codicon(ch).map(|svg| {
            let svg = gpui::svg().data(&svg).size(px(size)).flex_shrink_0();
            svg.text_color(color)
        });
        let place = self.beside(row).left_0().w(px(GUTTER));
        let place = place.flex().items_center().justify_center();
        place.children(icon)
    }

    fn sign(&self, row: u16, command: Command, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = State::of(&command);
        let ch = match state {
            State::Open => '\u{eabc}',
            State::Well => '\u{ea71}',
            State::Badly => '\u{ebfb}',
        };
        let sign = self.icon(row, ch, state.color(cx));
        if state == State::Open {
            return sign.into_any_element();
        }
        let line = command.prompt();
        let sign: Stateful<Div> = sign.id(("terminal-sign", line)).cursor_pointer();
        let name = format!(
            "{}, {}",
            translated("Show Command Actions"),
            about(&command, SystemTime::now())
        );
        let sign = sign.role(gpui::Role::Button).aria_label(name);
        sign.tooltip(move |w, cx| {
            let text = about(&command, SystemTime::now());
            let lines = [translated("Show Command Actions"), SharedString::from(text)];
            Tooltip::element(move |_, _| {
                div().children(lines.clone().map(|line| div().child(line)))
            })
            .build(w, cx)
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            this.signs.chosen = Some(line);
            cx.emit(Wish::Command(event.position(), false));
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.signs.chosen = Some(line);
                cx.emit(Wish::Command(event.position, true));
            }),
        )
        .into_any_element()
    }

    /// The bar follows the mouse.
    pub(super) fn hover_command(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let over = at.filter(|_| self.options.signs.guide).and_then(|at| {
            let row = ((at.y - self.bounds.origin.y) / self.look.cell.height).max(0.) as Line;
            let mut buffer = self.buffer();
            let line = buffer.view() + row;
            let command = buffer.marks().around(line)?;
            Some(command.prompt())
        });
        if self.signs.over != over {
            self.signs.over = over;
            cx.notify();
        }
    }

    /// The command whose menu is open, if it is still there.
    pub fn chosen_command(&self) -> Option<Command> {
        let line = self.signs.chosen?;
        let mut buffer = self.buffer();
        let found = buffer.marks().on(line..line + 1).last();
        found.cloned()
    }

    /// Look for what may help when a command ended.
    pub(super) fn find_fixes(&mut self, cx: &mut Context<Self>) {
        let mut buffer = self.buffer();
        let Some(command) = buffer.marks().take_ended() else {
            return;
        };
        let line = buffer.cursor_line();
        drop(buffer);
        // The host knows more about terminals of extensions.
        if self.run.is_none() || command.text().trim().is_empty() {
            return;
        }
        let output = self.output(&command).unwrap_or_default();
        let fixes = fixes::find(command.text(), command.code, &output);
        self.signs.fixes = (!fixes.is_empty()).then_some((line, fixes));
        if self.signs.fixes.is_some() && self.options.signs.lamp {
            cx.emit(Wish::Fixable);
        }
        cx.notify();
    }

    pub fn fixes(&self) -> &[Fix] {
        let fixes = self.signs.fixes.as_ref();
        let fixes = fixes.filter(|_| self.options.signs.lamp);
        fixes.map_or(&[], |(_, fixes)| fixes)
    }

    fn lamp_row(&self, buffer: &Buffer) -> Option<u16> {
        let (line, _) = self.signs.fixes.as_ref()?;
        let row = line.checked_sub(buffer.view())?;
        let seen = row < Line::from(buffer.screen().size().0);
        (seen && self.options.signs.lamp).then_some(row as u16)
    }

    /// Below the lamp, or in the first row if that is out of view.
    pub fn lamp_place(&self) -> Point<Pixels> {
        let row = self.lamp_row(&self.buffer()).unwrap_or(0);
        let down = self.look.cell.height * f32::from(row + 1);
        let (left, top) = (self.place.origin.x, self.bounds.origin.y);
        gpui::point(left - px(GUTTER), top + down)
    }
}

#[cfg(feature = "smoke")]
impl Terminal {
    /// The rows with a sign, from the first one, and how their commands ended.
    pub fn shown_signs(&self) -> Vec<(u16, Option<bool>)> {
        let mut buffer = self.buffer();
        let (view, rows) = (buffer.view(), buffer.screen().size().0);
        let mut signs: Vec<_> = signs(buffer.marks(), view, rows)
            .into_iter()
            .map(|(row, command)| (row, command.code.map(|code| code == 0)))
            .collect();
        signs.sort();
        signs
    }

    /// The text of the command with a bar beside it.
    pub fn guided(&self) -> Option<String> {
        let mut buffer = self.buffer();
        let command = buffer.marks().around(self.signs.over?)?;
        Some(command.text().to_owned())
    }

    pub fn choose_last_command(&mut self) {
        let command = self.buffer().marks().commands().last().map(Command::row);
        self.signs.chosen = command;
    }

    /// Choose the command in a row, as a click on its sign does.
    pub fn choose_sign(&mut self, row: u16) {
        let mut buffer = self.buffer();
        let line = buffer.view() + Line::from(row);
        let chosen = buffer.marks().around(line).map(Command::prompt);
        drop(buffer);
        self.signs.chosen = chosen;
    }
}

fn guide(cx: &App) -> gpui::Rgba {
    let (dark, light) = match cx.global::<theme::Active>().kind.starts_with("hc") {
        true => (0x6fc3dfff, 0x0f4a85ff),
        false => {
            let ink = |dark, light| theme::ink(cx, "list.inactiveSelectionBackground", dark, light);
            (ink(0x37373dff, 0), ink(0, 0xe4e6f1ff))
        }
    };
    rgba(theme::ink(
        cx,
        "terminalCommandGuide.foreground",
        dark,
        light,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_setting_chooses_the_places_of_signs() {
        let read = |place: Value| {
            let shows = Shows::read(|key| match key {
                "shellIntegration.decorationsEnabled" => place.clone(),
                _ => Value::Null,
            });
            assert!(shows.guide && shows.lamp);
            (shows.gutter, shows.ruler)
        };
        assert_eq!(read(json!(null)), (true, true));
        assert_eq!(read(json!("both")), (true, true));
        assert_eq!(read(json!("gutter")), (true, false));
        assert_eq!(read(json!("overviewRuler")), (false, true));
        assert_eq!(read(json!("never")), (false, false));
    }

    #[test]
    fn a_sign_tells_when_and_how_a_command_ended() {
        let now = SystemTime::now();
        let command = |code, took| {
            let mut command = Command::ran("x", code, "/");
            command.began = Some(now - Duration::from_secs(180));
            command.took = Some(Duration::from_millis(took));
            command
        };
        assert_eq!(
            about(&command(Some(0), 15), now),
            "Command executed 3 mins ago and took 15ms"
        );
        assert_eq!(
            about(&command(Some(2), 1500), now),
            "Command executed 3 mins ago, took 1.5s and failed (Exit Code 2)"
        );
        let mut short = command(Some(-1), 0);
        short.took = None;
        assert_eq!(about(&short, now), "Command executed 3 mins ago and failed");
        for (seconds, text) in [
            (59, "59s"),
            (100, "2 mins"),
            (3600 * 5, "5 hrs"),
            (86400 * 3, "3 days"),
        ] {
            assert_eq!(span(Duration::from_secs(seconds)), text);
        }
    }

    #[test]
    fn signs_are_where_commands_were_typed() {
        let mut buffer = Buffer::new(6, 30, 100, mpsc::channel().0);
        for code in [0, 1] {
            // This prompt has two rows.
            buffer.process(b"\x1b]633;A\x07~/code\r\n$ \x1b]633;B\x07ls\r\n\x1b]633;C\x07a\r\n");
            buffer.process(format!("\x1b]633;D;{code}\x07").as_bytes());
        }
        buffer.process(b"\x1b]633;A\x07~/code\r\n$ \x1b]633;B\x07");
        assert_eq!(buffer.top(), 2);
        let shown = |buffer: &mut Buffer| {
            let (view, rows) = (buffer.view(), buffer.screen().size().0);
            let mut signs = signs(buffer.marks(), view, rows);
            signs.sort_by_key(|(row, _)| *row);
            let signs = signs.iter();
            signs
                .map(|(row, command)| (*row, State::of(command)))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&mut buffer), [(2, State::Badly), (5, State::Open)]);
        buffer.scroll_to(1);
        assert_eq!(shown(&mut buffer), [(0, State::Well), (3, State::Badly)]);
    }
}
