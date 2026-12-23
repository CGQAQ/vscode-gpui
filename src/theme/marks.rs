//! High contrast themes have lines where others have a background.
use super::Palette;
use gpui::{BoxShadow, Div, InteractiveElement as _, Styled, div, point, px, rgb, rgba};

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

    fn badged(self, colors: Palette) -> Self {
        self.bg(rgb(colors.badge))
            .text_color(rgb(colors.badge_text))
            .lined(colors.edge)
    }

    /// A row that is selected, or a button that is on.
    fn chosen(self, colors: Palette) -> Self {
        self.bg(rgb(colors.selected)).outlined(colors)
    }

    /// Only for the style under the pointer, where a border moves nothing.
    fn hovered(self, colors: Palette) -> Self {
        let filled = self.bg(rgb(colors.hover));
        if colors.outline == 0 {
            return filled;
        }
        let line = rgba(colors.outline);
        filled.border_1().border_dashed().border_color(line)
    }
}

impl<T: Styled> Marks for T {}

/// The line inside a tab or an icon that is shown, or below the pointer
/// while it is over the `group`.
pub fn frame(colors: Palette, inset: f32, shown: bool, group: &'static str) -> Option<Div> {
    let line = div()
        .absolute()
        .inset(px(inset))
        .border_1()
        .border_color(rgba(colors.outline));
    (colors.outline != 0).then(|| match shown {
        true => line,
        false => (line.border_dashed().invisible()).group_hover(group, |s| s.visible()),
    })
}
