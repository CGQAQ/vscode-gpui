//! Small parts of the window with colors of their own.
use super::*;

/// A line of one pixel along the lower edge.
pub(super) fn line_below(color: gpui::Rgba) -> Div {
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .bg(color)
}

/// A button in the lower right corner of an editor, over its text.
pub(in crate::workbench) fn floating_button(
    id: &'static str,
    title: String,
    press: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    cx: &gpui::App,
) -> Div {
    let p = theme::palette(cx);
    let button = div()
        .id(id)
        .named(Role::Button, title.clone())
        .occlude()
        .cursor_pointer()
        .px(px(12.))
        .py(px(4.))
        .rounded(px(4.))
        .text_size(px(12.))
        .filled(p)
        .hover(move |s| s.bg(rgb(p.button_hover)))
        .child(title)
        .on_click(press);
    div()
        .absolute()
        .right(px(28.))
        .bottom(px(18.))
        .child(button)
}

/// A button that turns an option of a search on and off.
pub(super) fn option_button(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    on: bool,
    cx: &gpui::App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    tool_base(id, title, colors)
        .border_1()
        .border_color(gpui::transparent_black())
        .map(|s| match on {
            true => s.switched(colors),
            false => s.hover(|s| s.bg(gpui::rgba(colors.option_hover)).dashed(colors)),
        })
}

fn badge(value: u64) -> Div {
    row()
        .flex_shrink_0()
        .h(px(16.))
        .min_w(px(16.))
        .max_w(px(40.))
        .px(px(4.))
        .justify_center()
        .rounded_full()
        .text_size(px(10.))
        .child(div().truncate().child(badge_label(value)))
}

/// How many things a list or a view has.
pub(super) fn count_badge(value: u64, colors: theme::Palette) -> Div {
    badge(value).counted(colors)
}

/// The number at the icon of a side bar.
pub(super) fn bar_badge(value: u64, colors: theme::Palette) -> Div {
    badge(value).badged(colors)
}

/// The same place while an extension works in a view.
pub(super) fn bar_clock(clock: gpui::Svg, colors: theme::Palette) -> Div {
    row()
        .flex_shrink_0()
        .size(px(16.))
        .justify_center()
        .rounded_full()
        .badged(colors)
        .child(clock)
}

/// The number at the name of a view in the panel.
pub(super) fn panel_badge(value: u64, cx: &gpui::App) -> Div {
    let p = theme::palette(cx);
    let back = theme::color(cx, "panelTitleBadge.background", p.panel, p.badge);
    let text = theme::color(cx, "panelTitleBadge.foreground", back, p.badge_text);
    badge(value)
        .bg(rgb(back))
        .text_color(rgb(text))
        .lined(p.edge)
}

/// The header of a view that has others below or above it.
pub(super) fn header_colors(header: Div, side: Side, cx: &gpui::App) -> Div {
    let p = theme::palette(cx);
    let (part, surface) = match side {
        Side::Panel => ("panelSectionHeader", p.panel),
        _ => ("sideBarSectionHeader", p.sidebar),
    };
    let text = format!("{part}.foreground");
    header
        .bg(theme::line(cx, &format!("{part}.background")))
        .text_color(rgb(theme::color(cx, &text, surface, p.sidebar_text)))
}

/// The line between a view and the one before it, which is beside it in a wide
/// panel. Many themes have none.
pub(super) fn header_line(side: Side, across: bool, cx: &gpui::App) -> gpui::Rgba {
    let name = match (side, across) {
        (Side::Panel, true) => "panelSection.border",
        (Side::Panel, false) => "panelSectionHeader.border",
        _ => "sideBarSectionHeader.border",
    };
    theme::line(cx, name)
}

/// What a message shows in front of its text.
pub(super) fn severity(level: &str, cx: &gpui::App) -> gpui::Svg {
    let (glyph, name, usual) = match level {
        "error" => (icons::ERROR, "Error", 0xf48771),
        "warn" => (icons::WARNING, "Warning", 0xcca700),
        _ => (icons::INFO, "Info", 0x75beff),
    };
    let surface = theme::palette(cx).editor;
    let name = format!("problems{name}Icon.foreground");
    icon(glyph, 15., theme::color(cx, &name, surface, usual))
}

/// The title bar changes when another window has the keyboard.
pub(super) fn title_color(part: &str, window: &Window, cx: &gpui::App) -> u32 {
    let p = theme::palette(cx);
    let state = match window.is_window_active() {
        true => "active",
        false => "inactive",
    };
    let (surface, usual) = match part {
        "Background" => (p.chrome, p.title),
        _ => (p.title, p.title_text),
    };
    theme::color(cx, &format!("titleBar.{state}{part}"), surface, usual)
}

/// Items of the status bar below the pointer.
pub(super) fn status_hover(colors: theme::Palette, cx: &gpui::App) -> parts::Lit {
    lit(&theme::status::style(cx, colors, None, None), cx)
}

pub(super) fn lit(style: &theme::status::Style, cx: &gpui::App) -> parts::Lit {
    parts::Lit {
        back: style.hover,
        text: style.hover_foreground,
        down: theme::line(cx, "statusBarItem.activeBackground"),
    }
}

impl Workbench {
    pub(in crate::workbench) fn has_keyboard(&self, list: &FocusHandle) -> bool {
        self.focused.as_ref() == Some(list)
    }

    /// The colors of a list, whose selection stands out while it has the
    /// keyboard.
    pub(in crate::workbench) fn list_colors(
        &self,
        list: &FocusHandle,
        cx: &gpui::App,
    ) -> theme::Palette {
        let colors = theme::palette(cx);
        match self.has_keyboard(list) {
            true => colors.with_keyboard(),
            false => colors,
        }
    }
}
