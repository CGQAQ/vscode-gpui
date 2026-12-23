//! The font of a terminal and everything else about how it looks.
use super::cursor::Style;
use gpui::{App, Font, FontWeight, Pixels, Size, px};
use serde_json::Value;

/// Its font and the size of one cell.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub(super) font: Font,
    pub(super) bold: FontWeight,
    pub(super) size: Pixels,
    pub(super) cell: Size<Pixels>,
    /// Added to the width of every letter.
    pub(super) spacing: Pixels,
    /// From the top of a row to the line under its text.
    pub(super) underline: Pixels,
    pub(super) contrast: f64,
    pub(super) cursor: Style,
    /// Lines, blocks and arrows are drawn instead of taken from the font.
    pub(super) draws: bool,
    /// Letters that are too wide for their cell get smaller.
    pub(super) shrinks: bool,
}

impl Look {
    /// A row is as high as the font, times a number of at least 1. The rest is
    /// read by the last part of the names of the settings.
    pub fn new(
        font: Font,
        bold: FontWeight,
        size: f32,
        times: f32,
        get: impl Fn(&str) -> Value,
        cx: &App,
    ) -> Self {
        let system = cx.text_system();
        let (id, size) = (system.resolve_font(&font), px(size));
        let (above, below) = (system.ascent(id, size), system.descent(id, size).abs());
        let height = px((f32::from(above + below).ceil() * times).floor().max(1.));
        let spacing = spacing(&get("letterSpacing"));
        Self {
            cell: gpui::size(
                (system.layout_width(id, size, '0') + spacing).max(px(1.)),
                height,
            ),
            underline: (height + above - below) / 2. + below * 0.618,
            font,
            bold,
            size,
            spacing,
            contrast: contrast(&get("minimumContrastRatio")),
            draws: get("customGlyphs") != false,
            shrinks: get("rescaleOverlappingGlyphs") != false,
            cursor: Style::read(get),
        }
    }

    /// A terminal with this many rows, with the space around them.
    pub fn height(&self, rows: usize) -> f32 {
        f32::from(self.cell.height) * rows as f32 + 10.
    }
}

fn spacing(value: &Value) -> Pixels {
    px(value.as_f64().unwrap_or(0.).floor().clamp(-5., 100.) as f32)
}

fn contrast(value: &Value) -> f64 {
    value.as_f64().unwrap_or(4.5).clamp(1., 21.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_stay_within_their_limits() {
        for (value, result) in [
            (json!(null), 0.),
            (json!(1.9), 1.),
            (json!(-0.5), -1.),
            (json!(-9), -5.),
            (json!("3"), 0.),
        ] {
            assert_eq!(spacing(&value), px(result));
        }
        for (value, result) in [
            (json!(null), 4.5),
            (json!(0), 1.),
            (json!(7), 7.),
            (json!(99), 21.),
        ] {
            assert_eq!(contrast(&value), result);
        }
    }
}
