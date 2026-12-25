//! Keeps the command in view while someone reads what it printed.
use super::{
    actions::extent,
    buffer::Line,
    marks::Command,
    rows::{Paint, Rows},
    *,
};
use crate::theme;
use gpui::{ClickEvent, SharedString, Stateful, point, rgba};
use gpui_kit::component::tooltip::Tooltip;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sticky {
    enabled: bool,
    most: u16,
    /// Whole command lines, in small letters.
    ignored: Vec<String>,
}

/// Programs that draw all rows by themselves, and commands that leave none.
pub const IGNORED: [&str; 9] = [
    "clear",
    "cls",
    "clear-host",
    "agent",
    "agy",
    "copilot",
    "claude",
    "codex",
    "gemini",
];

impl Sticky {
    pub fn read(get: impl Fn(&str) -> Value) -> Self {
        let names = match get("stickyScroll.ignoredCommands") {
            Value::Array(names) => names
                .iter()
                .filter_map(|name| Some(name.as_str()?.to_lowercase()))
                .collect(),
            _ => IGNORED.map(str::to_owned).to_vec(),
        };
        let most = get("stickyScroll.maxLineCount").as_f64().unwrap_or(5.);
        Self {
            enabled: get("stickyScroll.enabled") != false,
            most: most.clamp(1., 10.) as u16,
            ignored: names,
        }
    }

    fn ignores(&self, command: &str) -> bool {
        self.ignored.contains(&command.trim().to_lowercase())
    }
}

/// The rows to show above the others.
#[derive(Debug, PartialEq)]
struct Pinned {
    rows: Range<Line>,
    /// There are more of them.
    cut: bool,
    /// Rows that are moved out of view, because the next command begins.
    hidden: u16,
}

/// Which of these rows to show, when the view begins at a line. A command that
/// ended tells where.
fn pin(typed: Range<Line>, end: Option<Line>, view: Line, rows: u16, most: u16) -> Option<Pinned> {
    if view <= typed.start {
        return None;
    }
    let count = typed.end - typed.start;
    let shown = count.min(Line::from(most.min(rows * 2 / 5)));
    let hidden = end.map_or(0, |end| (view + shown).saturating_sub(end));
    (hidden < shown).then_some(Pinned {
        rows: typed.start..typed.start + shown,
        cut: shown < count,
        hidden: hidden as u16,
    })
}

/// Whether the last row looks like that of `less`. It covers what is above
/// with its own text.
fn is_pager(screen: &Screen) -> bool {
    let (row, col) = screen.cursor_position();
    let begins = |text: &str| screen.contents_between(row, 0, row, col) == text;
    row + 1 == screen.size().0 && (col == 1 && begins(":") || col == 5 && begins("(END)"))
}

pub(super) struct Shown {
    rows: Rows,
    count: u16,
    hidden: u16,
    /// Where its prompt is.
    line: Line,
}

impl Terminal {
    /// The command whose output begins above the view.
    pub(super) fn sticky(&self, buffer: &mut Buffer, colors: Colors) -> Option<Shown> {
        let options = &self.options.sticky;
        if !options.enabled || buffer.screen().alternate_screen() {
            return None;
        }
        let (view, size) = (buffer.view(), buffer.screen().size());
        let bottom = view == buffer.top();
        let marks = buffer.marks();
        let ended = marks.around(view).cloned();
        let runs = |now: &&Command| now.prompt() <= view && now.runs();
        let command = ended.or_else(|| marks.now().filter(runs).cloned())?;
        if options.ignores(command.text()) || bottom && command.runs() && is_pager(buffer.screen())
        {
            return None;
        }
        // Prompts like to begin with an empty row.
        let mut typed = command.typed();
        let empty = |buffer: &mut Buffer, line| {
            let end = (line, size.1);
            buffer.text((line, 0)..end).trim_end().is_empty()
        };
        while typed.start < command.row() && empty(buffer, typed.start) {
            typed.start += 1;
        }
        let end = (!command.runs()).then(|| command.whole().end);
        let pinned = pin(typed, end, view, size.0, options.most)?;
        if command.runs() && pinned.rows.clone().all(|line| empty(buffer, line)) {
            return None;
        }
        let paint = Paint {
            colors,
            focused: false,
            cursor: None,
            link: None,
            anchors: vec![],
            picked: buffer::Picked::none(),
            pictures: buffer.pictures.shown(),
        };
        let mut rows = self.lines(buffer, pinned.rows.clone(), &paint);
        if pinned.cut {
            rows.more(size.1, colors.fg);
        }
        Some(Shown {
            rows,
            count: (pinned.rows.end - pinned.rows.start) as u16,
            hidden: pinned.hidden,
            line: command.prompt(),
        })
    }

    pub(super) fn sticky_view(&self, shown: Shown, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let Shown {
            rows, count, line, ..
        } = shown;
        let cell = self.look.cell.height;
        let aside = self.place.origin.x - self.bounds.origin.x;
        let colors = cx.global::<theme::Active>().terminal;
        let ink = |key: &str, dark, light| rgba(theme::ink(cx, key, dark, light));
        // The rows below don't shine through, whatever the theme has.
        let own = theme::ink(cx, "terminalStickyScroll.background", 0, 0);
        let back = theme::over(own, colors.bg);
        let contrast = cx.global::<theme::Active>().kind.starts_with("hc");
        let (dark, light) = match contrast {
            true => (0xe48b39ff, 0x0f4a85ff),
            false => (0x2a2d2eff, 0xf0f0f0ff),
        };
        let hover = theme::ink(cx, "terminalStickyScrollHover.background", dark, light);
        let hover = theme::over(hover, back);
        let line_below = match contrast {
            true => ink("terminalStickyScroll.border", 0x6fc3dfff, 0x0f4a85ff),
            false => ink("terminalStickyScroll.border", 0, 0),
        };
        let shadow = ink("scrollbar.shadow", 0x000000ff, 0xddddddff);
        div()
            .id("terminal-sticky-scroll")
            .role(gpui::Role::Button)
            .aria_label(crate::workbench::locale::translated("Navigate to Command"))
            .absolute()
            .left_0()
            .right(px(ruler::WIDTH))
            .top(-cell * f32::from(shown.hidden))
            .h(cell * f32::from(count) + px(6.))
            .pt(px(5.))
            .pl(px(16.))
            .bg(rgb(back))
            .border_b_1()
            .border_color(line_below)
            .when(!contrast, |el| {
                el.shadow(vec![gpui::BoxShadow {
                    color: gpui::Hsla::from(shadow),
                    offset: point(px(0.), px(3.)),
                    blur_radius: px(2.),
                    spread_radius: px(-2.),
                    inset: false,
                }])
            })
            .cursor_pointer()
            .hover(|el| el.bg(rgb(hover)))
            .tooltip(|w, cx| Tooltip::new(SharedString::from("Navigate to Command")).build(w, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(Wish::Sticky(event.position));
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                this.go_to_command(line, cx);
                w.focus(&this.focus, cx);
            }))
            .child(
                div().size_full().overflow_hidden().child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            rows.paint(bounds.origin - point(aside, px(0.)), w, cx);
                        },
                    )
                    .size_full(),
                ),
            )
    }

    /// The rows that stay at the top, without those that moved out of view.
    #[cfg(feature = "smoke")]
    pub fn stuck_rows(&self, cx: &App) -> u16 {
        let colors = cx.global::<theme::Active>().terminal;
        let shown = self.sticky(&mut self.buffer(), colors);
        shown.map_or(0, |shown| shown.count - shown.hidden)
    }

    /// Show the command that has its prompt on this line.
    pub(super) fn go_to_command(&mut self, line: Line, cx: &mut Context<Self>) {
        let mut walk = std::mem::take(&mut self.walk);
        let mut buffer = self.buffer();
        let place = extent(&mut buffer);
        let first = walk.go(line, place);
        buffer.scroll_to(first);
        drop(buffer);
        self.walk = walk;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_command_stays_until_the_next_one_comes() {
        let pinned = |rows, cut, hidden| Some(Pinned { rows, cut, hidden });
        assert_eq!(pin(10..11, Some(60), 10, 20, 5), None);
        assert_eq!(pin(10..11, Some(60), 11, 20, 5), pinned(10..11, false, 0));
        assert_eq!(pin(10..11, Some(60), 59, 20, 5), pinned(10..11, false, 0));
        assert_eq!(pin(10..11, Some(60), 60, 20, 5), None);
        // Long commands use up to 40 percent of the rows.
        assert_eq!(pin(10..13, None, 90, 20, 5), pinned(10..13, false, 0));
        assert_eq!(pin(10..18, None, 90, 20, 5), pinned(10..15, true, 0));
        assert_eq!(pin(10..18, None, 90, 10, 5), pinned(10..14, true, 0));
        assert_eq!(pin(10..18, None, 90, 2, 5), None);
        assert_eq!(pin(10..13, Some(60), 58, 20, 5), pinned(10..13, false, 1));
        assert_eq!(pin(10..13, Some(60), 59, 20, 5), pinned(10..13, false, 2));
    }

    #[test]
    fn settings_have_limits_and_ignored_commands_are_whole_lines() {
        let read = |value: Value| Sticky::read(|key| value[key].clone());
        let usual = read(json!(null));
        assert!(usual.enabled && usual.most == 5);
        assert!(usual.ignores(" CLS ") && !usual.ignores("cls now"));
        let set = read(json!({
            "stickyScroll.enabled": false,
            "stickyScroll.maxLineCount": 99,
            "stickyScroll.ignoredCommands": ["Make", 5],
        }));
        assert!(!set.enabled && set.most == 10);
        assert!(set.ignores("make") && !set.ignores("cls"));
        let none = read(json!({ "stickyScroll.maxLineCount": 0 }));
        assert_eq!(none.most, 1);
    }

    #[test]
    fn a_pager_has_its_prompt_in_the_last_row() {
        let shows = |bytes: &[u8]| {
            let mut buffer = Buffer::new(3, 10, 10, mpsc::channel().0);
            buffer.process(bytes);
            is_pager(buffer.screen())
        };
        assert!(shows(b"a\r\nb\r\n:"));
        assert!(shows(b"a\r\nb\r\n(END)"));
        assert!(!shows(b"a\r\n:"));
        assert!(!shows(b"a\r\nb\r\n$"));
        assert!(!shows(b"a\r\nb\r\n: x"));
    }
}
