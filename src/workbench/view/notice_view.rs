//! Messages in a corner of the window, and the list of all of them.
use super::*;
use crate::workbench::notices::{
    self,
    model::{self, Control, Level, Notice},
};
use gpui::{
    Animation, AnimationExt, App, HighlightStyle, InteractiveText, StyledText, TextRun, rgba,
};
use gpui_kit::component::ActiveTheme as _;

const WIDE: f32 = 450.;
const HIGH: f32 = 400.;
const LINE: f32 = 22.;
const HEADER: f32 = 35.;
/// From the edges of the window, and under the title bar.
const EDGE: f32 = 7.;
const UNDER_TITLE: f32 = 42.;
const TOOL: f32 = 22.;

/// The colors of messages. Most themes name only some of them.
struct Colors {
    back: u32,
    text: u32,
    line: u32,
    header: u32,
    header_text: u32,
    link: u32,
    ring: u32,
}

impl Colors {
    fn of(cx: &App) -> Self {
        let colors = theme::palette(cx);
        let named = |key, usual| theme::named_color(cx, key, colors.picker).unwrap_or(usual);
        let back = named("notifications.background", colors.picker);
        let header = named(
            "notificationCenterHeader.background",
            theme::tint(cx, "", 0x303031, 0xe7e7e7),
        );
        Self {
            back,
            text: named("notifications.foreground", colors.text),
            line: named("notifications.border", header),
            header,
            header_text: named("notificationCenterHeader.foreground", colors.text),
            link: named("notificationLink.foreground", colors.link),
            ring: colors.accent,
        }
    }
}

fn sign(level: Level, cx: &App) -> gpui::Svg {
    let (glyph, key, dark, light) = match level {
        Level::Error => (icons::ERROR, "Error", 0xf14c4c, 0xe51400),
        Level::Warning => (icons::WARNING, "Warning", 0xcca700, 0xbf8803),
        Level::Info => (icons::INFO, "Info", 0x3794ff, 0x1a85ff),
    };
    let key = format!("notifications{key}Icon.foreground");
    icon(glyph, 18., theme::tint(cx, &key, dark, light))
}

/// How many lines a text takes at this width.
fn lines(text: &str, width: f32, w: &Window, cx: &App) -> usize {
    let run = TextRun {
        len: text.len(),
        font: gpui::font(cx.theme().font_family.clone()),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = SharedString::from(text.to_owned());
    let system = w.text_system();
    let shaped = system.shape_text(text, px(13.), &[run], Some(px(width)), None);
    shaped.map_or(1, |lines| {
        let lines = lines.iter().map(|line| line.wrap_boundaries().len() + 1);
        lines.sum()
    })
}

fn ring(color: u32) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(color))
}

/// Text with a certain name for its element, next to others of its kind.
fn button(id: u64, ix: usize, label: String, cx: &App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let usual = |key, color: u32| rgba(theme::ink(cx, key, color << 8 | 0xff, color << 8 | 0xff));
    let hover = rgba(theme::ink(
        cx,
        "button.secondaryHoverBackground",
        0x323637ff,
        0xffffffff,
    ));
    row()
        .id(("notice-button", id * 32 + ix as u64))
        .relative()
        .min_w_0()
        .h(px(26.))
        .px(px(10.))
        .text_size(px(12.))
        .justify_center()
        .rounded(px(2.))
        .cursor_pointer()
        .map(|s| match ix {
            0 => s.filled(colors).hover(|s| s.bg(rgb(colors.button_hover))),
            _ => s
                .bg(usual("button.secondaryBackground", colors.hover))
                .text_color(usual("button.secondaryForeground", colors.text))
                .lined(theme::ink(cx, "button.secondaryBorder", 0, 0))
                .hover(move |s| s.bg(hover)),
        })
        .named(Role::Button, label.clone())
        .child(div().truncate().child(label))
}

/// Moves along until it is known how much is done.
pub(super) fn progress_bar(id: u64, percent: Option<f64>, cx: &App) -> gpui::AnyElement {
    let color = theme::tint(cx, "progressBar.background", 0x0078d4, 0x005fb8);
    let bar = div()
        .absolute()
        .bottom_0()
        .left_0()
        .h(px(2.))
        .bg(rgb(color));
    match percent {
        Some(percent) => bar.w(relative(percent as f32 / 100.)).into_any_element(),
        None if cx.reduce_motion() => bar.w_full().opacity(0.5).into_any_element(),
        None => bar
            .with_animation(
                ("notice-progress", id),
                Animation::new(Duration::from_secs(4)).repeat(),
                |bar, at| {
                    // It gets longer up to the middle of its way.
                    let width = 0.02 + 0.04 * (1. - (at * 2. - 1.).abs());
                    bar.w(relative(width)).left(relative(at * (1. - width)))
                },
            )
            .into_any_element(),
    }
}

impl Workbench {
    pub(super) fn notices_view(
        &self,
        status_height: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let list = &self.notices.list;
        let size = w.viewport_size();
        let width = WIDE.min(f32::from(size.width) - 2. * EDGE - 2.);
        let room = f32::from(size.height) - status_height - UNDER_TITLE - 2. * EDGE;
        let content = if list.center() {
            self.notice_center(width, HIGH.min(room), w, cx)
        } else if list.has_toasts() {
            self.toasts(width, room, w, cx)
        } else {
            return None;
        };
        let [top, left] = self.notice_corner();
        let area = div().absolute().w(px(width));
        let area = match left {
            true => area.left(px(EDGE)),
            false => area.right(px(EDGE)),
        };
        let area = match top {
            true => area.top(px(UNDER_TITLE)),
            false => area.bottom(px(status_height + EDGE)),
        };
        Some(area.child(content))
    }

    fn toasts(&self, width: f32, room: f32, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = Colors::of(cx);
        let border = theme::line(cx, "notificationToast.border");
        let toasts: Vec<_> = self.notices.list.toasts().collect();
        let heights = toasts.iter().map(|notice| {
            let high = self.notice_height(notice, width, w, cx);
            high + 8.
        });
        let count = model::fitting(heights, room);
        let toasts = toasts.into_iter().take(count).map(|notice| {
            let id = notice.id;
            self.notice(notice, width, &colors, w, cx)
                .role(Role::Alert)
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .raised(theme::palette(cx))
                .occlude()
                .children(webview_cutout(cx))
                .on_hover(cx.listener(move |app, over: &bool, _, cx| {
                    let hovered = &mut app.notices.hovered;
                    if *over {
                        *hovered = Some(id);
                    } else if *hovered == Some(id) {
                        *hovered = None;
                    }
                    cx.notify();
                }))
        });
        let toasts: Vec<_> = toasts.collect();
        col()
            .id("toasts")
            .named(Role::Group, "Notifications")
            .gap(px(8.))
            .track_focus(&self.notices.focus)
            .children(toasts)
    }

    fn notice_center(
        &self,
        width: f32,
        height: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = Colors::of(cx);
        let items = self.notices.list.items();
        let border = theme::line(cx, "notificationCenter.border");
        let title = match items {
            [] => say("NO NEW NOTIFICATIONS"),
            _ => say("NOTIFICATIONS"),
        };
        type Press = fn(&mut Workbench, &mut Window, &mut Context<Workbench>);
        let tool = |id: &'static str, icon_name, title, press: Press, cx: &mut Context<Self>| {
            let (name, glyph): (&str, char) = icon_name;
            let glyph = self.product_icons.get(name, icons::drawn(glyph));
            tool_button(id, title, cx)
                .child(icon(glyph, 16., colors.header_text))
                .on_click(cx.listener(move |app, _, w, cx| press(app, w, cx)))
                .by_key(self, cx)
        };
        let [top, _] = self.notice_corner();
        let down = match top {
            true => ("chevron-up", '\u{eab7}'),
            false => ("chevron-down", '\u{eab4}'),
        };
        let can_clear = self.notices.list.can_clear();
        let header = row()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(8.))
            .pr(px(5.))
            .gap(px(2.))
            .bg(rgb(colors.header))
            .text_color(rgb(colors.header_text))
            .capture_any_mouse_down(|_, w, _| w.prevent_default())
            .child(div().flex_1().text_size(px(11.)).child(gpui::text!(title)))
            .child(
                self.tool_row(notices::CENTER, "Notification Center", cx, |cx| {
                    let clear = tool(
                        "notices-clear",
                        ("clear-all", '\u{eabf}'),
                        "Clear All Notifications",
                        |app, w, cx| app.notice_command(notices::CLEAR_ALL, w, cx),
                        cx,
                    );
                    let quiet = tool(
                        "notices-quiet",
                        ("bell-slash", '\u{ec08}'),
                        "Configure Do Not Disturb...",
                        |app, w, cx| app.quiet_menu(w, cx),
                        cx,
                    );
                    let place = tool(
                        "notices-place",
                        ("arrow-swap", '\u{ebcb}'),
                        "Configure Notifications Position...",
                        |app, w, cx| app.notice_place_menu(w, cx),
                        cx,
                    );
                    let hide = tool(
                        "notices-hide",
                        down,
                        "Hide Notifications",
                        |app, w, cx| app.notice_command(notices::HIDE, w, cx),
                        cx,
                    );
                    row()
                        .gap(px(2.))
                        .child(clear.when(!can_clear, |s| s.opacity(0.4)))
                        .children([quiet, place, hide])
                }),
            );
        let last = items.len().saturating_sub(1);
        let rows: Vec<_> = (items.iter().enumerate())
            .map(|(ix, notice)| {
                self.notice(notice, width - 2., &colors, w, cx)
                    .aria_position_in_set(ix)
                    .when(ix < last, |s| s.border_b_1().border_color(rgb(colors.line)))
            })
            .collect();
        col()
            .id("notification-center")
            .named(Role::Group, "Notifications")
            .max_h(px(height))
            .overflow_hidden()
            .rounded(px(4.))
            .border_1()
            .border_color(border)
            .bg(rgb(colors.back))
            .raised(theme::palette(cx))
            .occlude()
            .children(webview_cutout(cx))
            .child(header)
            .child(
                col()
                    .id("notices")
                    .named(Role::List, "Notifications List")
                    .aria_size_of_set(items.len())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_focus(&self.notices.focus)
                    .track_scroll(&self.notices.scroll)
                    .children(rows),
            )
    }

    /// What remains for the text beside the icon and the buttons.
    fn text_width(&self, notice: &Notice, width: f32) -> f32 {
        // With a cut text there is one more, which does not change that.
        let controls = notice.controls(false);
        let tools = controls
            .iter()
            .filter(|control| !matches!(control, Control::Button(_) | Control::Link(_)));
        width - 12. - 28. - tools.count() as f32 * TOOL
    }

    /// Remembers whether the text needs more than one line.
    fn notice_height(&self, notice: &Notice, width: f32, w: &Window, cx: &App) -> f32 {
        let lines = lines(&notice.text.shown, self.text_width(notice, width), w, cx);
        let mut cut = self.notices.cut.borrow_mut();
        if lines > 1 {
            cut.insert(notice.id);
        } else {
            cut.remove(&notice.id);
        }
        let details = notice.source.is_some() || !notice.buttons.is_empty();
        let (lines, details) = match notice.expanded {
            true => (lines as f32, if details { 34. } else { 0. }),
            false => (1., 0.),
        };
        20. + lines * LINE + details
    }

    fn notice(
        &self,
        notice: &Notice,
        width: f32,
        colors: &Colors,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.notice_height(notice, width, w, cx);
        let id = notice.id;
        let focused = self.notices.list.at() == Some(id) && self.notices.focus.is_focused(w);
        let control = self.notices.control().filter(|_| focused);
        let group = SharedString::from(format!("notice-{id}"));
        let level = notice.level.spoken();
        let mut spoken = format!("{level}: {}, notification", notice.text.shown);
        if let Some(source) = &notice.source {
            spoken.push_str(&format!(", source: {}", source.label));
        }
        let main = row()
            .items_start()
            .child(row().h(px(LINE)).px(px(5.)).child(sign(notice.level, cx)))
            .child(self.notice_text(notice, control, colors, cx))
            .child(self.notice_tools(notice, control, focused, &group, colors, cx));
        col()
            .id(("notice", id))
            .group(group)
            .relative()
            .w_full()
            .flex_shrink_0()
            .py(px(10.))
            .px(px(5.))
            .bg(rgb(colors.back))
            .text_color(rgb(colors.text))
            .named(Role::ListItem, spoken)
            .follows(focused && control.is_none(), self)
            .child(main)
            .when(notice.expanded, |s| {
                s.children(self.notice_details(notice, control, colors, cx))
            })
            .when_some(notice.progress, |s, percent| {
                s.child(progress_bar(id, percent, cx))
            })
            .when(focused && control.is_none(), |s| {
                s.child(ring(colors.ring)).child(self.parts.links.mark())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, _| app.notices.list.focus(Some(id))),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| app.use_control(id, Control::Close, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| app.copy_menu(id, w, cx)),
            )
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    app.expand_notice(id, None, cx);
                }
            }))
    }

    fn notice_text(
        &self,
        notice: &Notice,
        control: Option<Control>,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = notice.id;
        let chosen = |ix| control == Some(Control::Link(ix));
        let style = |ix| HighlightStyle {
            color: Some(rgb(colors.link).into()),
            background_color: chosen(ix).then(|| rgb(theme::palette(cx).selected).into()),
            underline: chosen(ix).then(|| gpui::UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        let shown = &notice.text.shown;
        let ranges: Vec<_> = (notice.text.links.iter())
            .map(|(range, _)| range.clone())
            .collect();
        let marks: Vec<_> = (ranges.iter().enumerate())
            .map(|(ix, range)| (range.clone(), style(ix)))
            .collect();
        // They are parts of one text, so a screen reader gets elements of its own.
        let links: Vec<_> = (ranges.iter().enumerate())
            .map(|(ix, range)| {
                div()
                    .id(("notice-link", id * 32 + ix as u64))
                    .named(Role::Link, shown[range.clone()].to_owned())
                    .follows(chosen(ix), self)
                    .absolute()
                    .size_0()
            })
            .collect();
        let text = StyledText::new(shown.clone()).with_highlights(marks);
        let text = match ranges.is_empty() {
            true => text.into_any_element(),
            false => {
                let app = cx.entity().downgrade();
                InteractiveText::new(("notice-text", id), text)
                    .on_click(ranges, move |at, w, cx| {
                        let link = Control::Link(at);
                        let _ = app.update(cx, |app, cx| app.use_control(id, link, w, cx));
                    })
                    .into_any_element()
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .line_height(px(LINE))
            .when(!notice.expanded, |s| s.truncate())
            .child(text)
            .children(links)
    }

    fn notice_tools(
        &self,
        notice: &Notice,
        control: Option<Control>,
        focused: bool,
        group: &SharedString,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = notice.id;
        let [top, _] = self.notice_corner();
        // An arrow points to where the message grows.
        let up = notice.expanded == top;
        let arrow = match up {
            true => ("chevron-up", '\u{eab7}'),
            false => ("chevron-down", '\u{eab4}'),
        };
        let controls = notice.controls(self.notices.is_cut(id)).into_iter();
        let tools = controls.enumerate().filter_map(|(ix, tool)| {
            let (name, glyph, title) = match tool {
                Control::Link(_) | Control::Button(_) => return None,
                Control::More => ("gear", '\u{eaf8}', "More Actions..."),
                Control::Toggle if notice.expanded => (arrow.0, arrow.1, "Collapse Notification"),
                Control::Toggle => (arrow.0, arrow.1, "Expand Notification"),
                Control::Close => ("close", '\u{ea76}', "Clear Notification"),
            };
            let glyph = self.product_icons.get(name, icons::drawn(glyph));
            let button = tool_button(("notice-tool", id * 32 + ix as u64), title, cx)
                .size(px(TOOL))
                .relative()
                .child(icon(glyph, 16., colors.text))
                .follows(control == Some(tool), self)
                .when(control == Some(tool), |s| {
                    s.child(ring(colors.ring)).child(self.parts.links.mark())
                })
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.use_control(id, tool, w, cx);
                }));
            Some(button)
        });
        let tools: Vec<_> = tools.collect();
        row()
            .flex_shrink_0()
            .h(px(LINE))
            // The editor keeps the keyboard.
            .capture_any_mouse_down(|_, w, _| w.prevent_default())
            .when(!focused && !notice.expanded, |s| {
                s.invisible().group_hover(group.clone(), |s| s.visible())
            })
            .children(tools)
    }

    /// Who sent it, and what the user can answer.
    fn notice_details(
        &self,
        notice: &Notice,
        control: Option<Control>,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if notice.source.is_none() && notice.buttons.is_empty() {
            return None;
        }
        let id = notice.id;
        let buttons: Vec<_> = (notice.buttons.iter().enumerate())
            .map(|(ix, own)| {
                button(id, ix, own.label.clone(), cx)
                    .follows(control == Some(Control::Button(ix)), self)
                    .when(control == Some(Control::Button(ix)), |s| {
                        // Beside the button, which may have the same color.
                        s.child(ring(colors.ring).inset(px(-4.)))
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.press_notice(id, ix, w, cx)))
            })
            .collect();
        let source = notice.source.as_ref();
        let source = source.map(|source| {
            let text = format!("Source: {}", source.label);
            phrase(&text).into_owned()
        });
        Some(
            row()
                .pl(px(5.))
                .pt(px(8.))
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .children(source),
                )
                .child(
                    row()
                        .gap(px(10.))
                        .min_w_0()
                        .capture_any_mouse_down(|_, w, _| w.prevent_default())
                        .children(buttons),
                ),
        )
    }

    /// The bell in the title bar.
    pub(super) fn title_bell(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let bell = self.notices.list.bell(self.notices.is_muted());
        let glyph = self.product_icons.get(bell.icon, icons::drawn(bell.glyph));
        tool_button("title-notifications", bell.tip, cx)
            .child(icon(glyph, 16., theme::palette(cx).title_text))
            .on_click(cx.listener(|app, _, w, cx| app.notice_command(notices::TOGGLE, w, cx)))
            .by_key(self, cx)
    }
}
