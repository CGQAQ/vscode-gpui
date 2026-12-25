//! High contrast themes have lines where others have a background.
use super::Palette;
use gpui::{App, BoxShadow, Div, InteractiveElement as _, Styled, div, point, px, rgb, rgba};

pub trait Marks: Styled {
    /// A line along the inner edge. It moves nothing.
    fn lined(self, color: u32) -> Self {
        if color & 0xff == 0 {
            return self;
        }
        self.shadow(vec![BoxShadow {
            color: rgba(color).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: true,
        }])
    }

    fn outlined(self, colors: Palette) -> Self {
        self.lined(colors.outline)
    }

    /// A button for the main action.
    fn filled(self, colors: Palette) -> Self {
        self.bg(rgb(colors.button))
            .text_color(rgb(colors.button_text))
            .lined(colors.button_line)
    }

    /// Where something is typed.
    fn field(self, colors: Palette) -> Self {
        self.bg(rgb(colors.input))
            .text_color(rgb(colors.input_text))
    }

    /// A key of a shortcut.
    fn key_cap(self, cx: &App) -> Self {
        let p = super::palette(cx);
        let text = super::color(cx, "keybindingLabel.foreground", p.editor, p.text);
        self.bg(super::line(cx, "keybindingLabel.background"))
            .text_color(rgb(text))
            .border_1()
            .border_color(super::line(cx, "keybindingLabel.border"))
    }

    /// A box that opens a list.
    fn dropdown(self, cx: &App) -> Self {
        let p = super::palette(cx);
        let back = super::color(cx, "dropdown.background", p.editor, p.input);
        let text = super::color(cx, "dropdown.foreground", back, p.text);
        self.bg(rgb(back))
            .text_color(rgb(text))
            .border_1()
            .border_color(super::line(cx, "dropdown.border"))
    }

    fn check_box(self, cx: &App) -> Self {
        let p = super::palette(cx);
        let back = super::color(cx, "checkbox.background", p.editor, p.input);
        let text = super::color(cx, "checkbox.foreground", back, p.text);
        self.bg(rgb(back))
            .text_color(rgb(text))
            .border_1()
            .border_color(super::line(cx, "checkbox.border"))
    }

    /// A button of a toolbar that is on.
    fn toggled(self, cx: &App) -> Self {
        let p = super::palette(cx);
        self.bg(super::line(cx, "actionBar.toggledBackground"))
            .outlined(p)
    }

    /// A number in a list.
    fn counted(self, colors: Palette) -> Self {
        self.bg(rgb(colors.count))
            .text_color(rgb(colors.count_text))
            .lined(colors.edge)
    }

    /// The badge of an icon in a bar.
    fn badged(self, colors: Palette) -> Self {
        self.bg(rgb(colors.badge))
            .text_color(rgb(colors.badge_text))
            .lined(colors.edge)
    }

    /// A row that is selected, or a button that is on.
    fn chosen(self, colors: Palette) -> Self {
        self.bg(rgb(colors.selected))
            .inked(colors.selected_text)
            .outlined(colors)
    }

    /// An option inside a box that is on. It has a border already.
    fn switched(self, colors: Palette) -> Self {
        self.bg(rgb(colors.option))
            .text_color(rgb(colors.option_text))
            .border_color(rgba(colors.option_line))
    }

    /// The color of text, if there is another one.
    fn inked(self, color: Option<u32>) -> Self {
        match color {
            Some(color) => self.text_color(rgb(color)),
            None => self,
        }
    }

    /// What floats above other parts.
    fn raised(self, colors: Palette) -> Self {
        if colors.shadow & 0xff == 0 {
            return self;
        }
        self.shadow(vec![BoxShadow {
            color: rgba(colors.shadow).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(8.),
            spread_radius: px(2.),
            inset: false,
        }])
    }

    /// Only for the style under the pointer, where a border moves nothing.
    fn hovered(self, colors: Palette) -> Self {
        self.bg(rgb(colors.hover))
            .inked(colors.hover_text)
            .dashed(colors)
    }

    /// The same for a small button.
    fn touched(self, colors: Palette) -> Self {
        self.bg(rgba(colors.tool)).dashed(colors)
    }

    fn dashed(self, colors: Palette) -> Self {
        if colors.outline == 0 {
            return self;
        }
        let line = rgba(colors.outline);
        self.border_1().border_dashed().border_color(line)
    }
}

impl<T: Styled> Marks for T {}

impl Palette {
    /// These colors for a list that has the keyboard.
    pub fn with_keyboard(self) -> Self {
        Self {
            selected: self.picked,
            selected_text: self.picked_text,
            ..self
        }
    }

    /// The text of a row, which has a color of its own where it is selected.
    pub fn row_text(&self, selected: bool, usual: u32) -> u32 {
        self.selected_text.filter(|_| selected).unwrap_or(usual)
    }

    /// The icon of an option inside a box.
    pub fn option_icon(&self, on: bool) -> u32 {
        if on { self.option_text } else { self.icon }
    }
}

/// The line inside a tab or an icon that is shown, or below the pointer
/// while it is over the `group`.
pub fn frame(colors: Palette, inset: f32, shown: bool, group: &'static str) -> Option<Div> {
    match shown {
        true => outline(colors, inset),
        false => Some(
            dashes(colors, inset)?
                .invisible()
                .group_hover(group, |s| s.visible()),
        ),
    }
}

/// The line inside a tab that is chosen beside the one that is shown.
pub fn dashes(colors: Palette, inset: f32) -> Option<Div> {
    outline(colors, inset).map(|line| line.border_dashed())
}

fn outline(colors: Palette, inset: f32) -> Option<Div> {
    let line = div()
        .absolute()
        .inset(px(inset))
        .border_1()
        .border_color(rgba(colors.outline));
    (colors.outline != 0).then_some(line)
}
