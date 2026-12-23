//! The color that somebody picks, and the ways to write it.
use crate::host::colors::{Channels, Format};

/// How high the mark of a strip is, by which it can move less far.
pub const SLIDER: f32 = 4.;

/// A color with the hue that it had before it got gray or black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    /// Whole degrees from 0 to 360.
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
    pub alpha: f64,
    pub rgb: [u8; 3],
}

/// Three decimals of a part of the whole.
fn part(value: f64) -> f64 {
    (value.clamp(0., 1.) * 1000.).round() / 1000.
}

impl Color {
    pub const BLACK: Self = Self {
        hue: 0.,
        saturation: 0.,
        value: 0.,
        alpha: 1.,
        rgb: [0; 3],
    };

    pub fn new(hue: f64, saturation: f64, value: f64, alpha: f64) -> Self {
        let hue = hue.clamp(0., 360.).trunc();
        let (saturation, value) = (part(saturation), part(value));
        let strong = value * saturation;
        let weak = strong * (1. - ((hue / 60.) % 2. - 1.).abs());
        let (red, green, blue) = match hue as u32 / 60 {
            0 => (strong, weak, 0.),
            1 => (weak, strong, 0.),
            2 => (0., strong, weak),
            3 => (0., weak, strong),
            4 => (weak, 0., strong),
            _ => (strong, 0., weak),
        };
        let byte = |channel: f64| ((channel + value - strong) * 255.).round() as u8;
        Self {
            hue,
            saturation,
            value,
            alpha: part(alpha),
            rgb: [byte(red), byte(green), byte(blue)],
        }
    }

    pub fn channels(self) -> Channels {
        let [red, green, blue] = self.rgb.map(|byte| f64::from(byte) / 255.);
        let alpha = self.alpha;
        Channels {
            red,
            green,
            blue,
            alpha,
        }
    }

    /// The color as a number, with the opacity at the end.
    pub fn ink(self) -> u32 {
        let [red, green, blue] = self.rgb;
        let alpha = (self.alpha * 255.).round() as u8;
        u32::from_be_bytes([red, green, blue, alpha])
    }

    /// Whether black letters are easier to read on it than white ones.
    pub fn is_light(self) -> bool {
        is_light(self.rgb)
    }
}

pub fn is_light([red, green, blue]: [u8; 3]) -> bool {
    u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114 >= 128_000
}

impl From<Channels> for Color {
    fn from(color: Channels) -> Self {
        let rgb = [color.red, color.green, color.blue].map(|c| (c * 255.).round() as u8);
        let [red, green, blue] = rgb.map(|byte| f64::from(byte) / 255.);
        let most = red.max(green).max(blue);
        let range = most - red.min(green).min(blue);
        let turn = if range == 0. {
            0.
        } else if most == red {
            ((green - blue) / range).rem_euclid(6.)
        } else if most == green {
            (blue - red) / range + 2.
        } else {
            (red - green) / range + 4.
        };
        Self {
            hue: (turn * 60.).round(),
            saturation: part(if most == 0. { 0. } else { range / most }),
            value: part(most),
            alpha: part(color.alpha),
            rgb,
        }
    }
}

/// What the mouse changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slide {
    /// From gray to the full color, and from black to it.
    Shade,
    Opacity,
    Hue,
}

/// What to do when the formats of a color are known.
#[derive(Debug, Default, PartialEq)]
pub enum Next {
    #[default]
    Nothing,
    /// The color is another one by now.
    Ask,
    Write,
}

#[derive(Debug)]
pub struct Model {
    /// The color when the picker opened.
    pub original: Color,
    pub color: Color,
    formats: Vec<Format>,
    chosen: usize,
    /// The formats were asked for and are not there yet.
    asked: bool,
    known: bool,
    /// The color changed after the question.
    changed: bool,
    writes: bool,
    pub slide: Option<Slide>,
}

impl Model {
    pub fn new(color: Color) -> Self {
        Self {
            original: color,
            color,
            formats: vec![],
            chosen: 0,
            asked: false,
            known: false,
            changed: false,
            writes: false,
            slide: None,
        }
    }

    /// Whether to ask for the formats now. Only one question is on its way.
    pub fn asks(&mut self) -> bool {
        let now = !self.asked;
        self.changed = !now;
        self.asked = true;
        now
    }

    /// Writes the color as soon as its formats are known.
    pub fn write(&mut self) -> bool {
        self.writes = true;
        self.asks()
    }

    /// Whether something still happens, so that the picker must stay.
    pub fn is_busy(&self) -> bool {
        self.slide.is_some() || self.known && self.writes
    }

    pub fn is_known(&self) -> bool {
        self.known
    }

    /// Takes the formats of the color. `text` is how it is written now.
    pub fn answer(&mut self, formats: Vec<Format>, text: &str) -> Next {
        self.asked = false;
        self.formats = formats;
        if self.chosen >= self.formats.len() {
            self.chosen = 0;
        }
        if !std::mem::replace(&mut self.known, true) {
            self.chosen = guess(&self.formats, text).unwrap_or(0);
        }
        if std::mem::take(&mut self.changed) {
            Next::Ask
        } else if std::mem::take(&mut self.writes) {
            Next::Write
        } else {
            Next::Nothing
        }
    }

    pub fn format(&self) -> Option<&Format> {
        self.formats.get(self.chosen)
    }

    pub fn label(&self) -> &str {
        self.format().map_or("", |format| &format.label)
    }

    pub fn next_format(&mut self) {
        self.chosen = (self.chosen + 1) % self.formats.len().max(1);
    }

    /// Changes the color to what is at a place of the box or of a strip.
    /// Tells whether it is another one.
    pub fn slide(&mut self, slide: Slide, at: (f32, f32), size: (f32, f32)) -> bool {
        let part = |at: f32, size: f32| f64::from((at / size).clamp(0., 1.));
        let old = self.color;
        let down = |length: f32| 1. - part(at.1, length);
        let Color {
            hue,
            saturation,
            value,
            alpha,
            ..
        } = old;
        self.color = match slide {
            Slide::Shade => Color::new(hue, part(at.0, size.0), down(size.1), alpha),
            Slide::Opacity => Color::new(hue, saturation, value, down(size.1 - SLIDER)),
            Slide::Hue => {
                let hue = (1. - down(size.1 - SLIDER)) * 360.;
                let hue = if hue == 360. { 0. } else { hue };
                Color::new(hue, saturation, value, alpha)
            }
        };
        self.color != old
    }

    /// How far down the mark of a strip is, as a part of the way.
    pub fn mark(&self, slide: Slide) -> f32 {
        let part = match slide {
            Slide::Hue => self.color.hue / 360.,
            _ => 1. - self.color.alpha,
        };
        part as f32
    }
}

/// The format that a color is written in.
fn guess(formats: &[Format], text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    let same = formats.iter().position(|format| format.label == text);
    same.or_else(|| {
        let start = text.split('(').next().unwrap_or_default();
        formats
            .iter()
            .position(|format| format.label.to_lowercase().starts_with(start))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(rgba: u32) -> Color {
        let [red, green, blue, alpha] = rgba.to_be_bytes().map(|byte| f64::from(byte) / 255.);
        Channels {
            red,
            green,
            blue,
            alpha,
        }
        .into()
    }

    fn formats(labels: &[&str]) -> Vec<Format> {
        let format = |label: &&str| Format {
            label: label.to_string(),
            edit: None,
            more: vec![],
        };
        labels.iter().map(format).collect()
    }

    #[test]
    fn colors_have_the_same_numbers_as_in_the_text() {
        let shown = |rgba| {
            let color = color(rgba);
            (color.hue, color.saturation, color.value, color.alpha)
        };
        assert_eq!(shown(0xff6633ff), (15., 0.8, 1., 1.));
        assert_eq!(shown(0x33bbff80), (200., 0.8, 1., 0.502));
        assert_eq!(shown(0xff0066ff), (336., 1., 1., 1.));
        assert_eq!(shown(0x808080ff), (0., 0., 0.502, 1.));
        assert_eq!(shown(0x000000ff), (0., 0., 0., 1.));
        for rgba in [
            0xff6633ffu32,
            0x33bbff80,
            0x12ab9cff,
            0x0000ff00,
            0xc0ffeeff,
        ] {
            let known = color(rgba);
            assert_eq!(known.ink(), rgba);
            // The picker counts in whole degrees, which is close enough.
            let again = Color::new(known.hue, known.saturation, known.value, known.alpha);
            for (a, b) in known.rgb.into_iter().zip(again.rgb) {
                assert!(a.abs_diff(b) <= 2, "{rgba:x}: {known:?} {again:?}");
            }
        }
        assert_eq!(Color::new(360., 1., 1., 1.).rgb, [255, 0, 0]);
        assert!(color(0xffff00ff).is_light() && !color(0x0000ffff).is_light());
    }

    #[test]
    fn a_format_starts_like_the_text() {
        let known = formats(&["rgb(255, 0, 0)", "hsl(0, 100%, 50%)", "#ff0000"]);
        assert_eq!(guess(&known, "RGB(255, 0, 0)"), Some(0));
        assert_eq!(guess(&known, "hsl(0 100% 50%)"), Some(1));
        assert_eq!(guess(&known, "#F00"), None);
        assert_eq!(guess(&known, "#FF0000"), Some(2));
        assert_eq!(guess(&known, "#ff0"), Some(2));
        assert_eq!(guess(&known, "red"), None);
    }

    #[test]
    fn the_mouse_changes_one_side_of_a_color() {
        let mut model = Model::new(color(0xff6633ff));
        let strip = (25., 104.);
        assert!(model.slide(Slide::Shade, (220., 0.), (220., 150.)));
        assert_eq!(model.color.rgb, [255, 64, 0]);
        // Gray has no hue of its own, so the old one stays.
        assert!(model.slide(Slide::Shade, (-9., 75.), (220., 150.)));
        assert_eq!((model.color.rgb, model.color.hue), ([128; 3], 15.));
        assert!(model.slide(Slide::Hue, (3., 50.), strip));
        assert_eq!((model.color.hue, model.mark(Slide::Hue)), (180., 0.5));
        assert!(model.slide(Slide::Opacity, (3., 25.), strip));
        assert_eq!(
            (model.color.alpha, model.mark(Slide::Opacity)),
            (0.75, 0.25)
        );
        assert!(!model.slide(Slide::Opacity, (9., 25.), strip));
        // Red is at both ends.
        assert!(model.slide(Slide::Hue, (3., 400.), strip));
        assert_eq!(model.mark(Slide::Hue), 0.);
        assert_eq!(model.original, color(0xff6633ff));
    }

    #[test]
    fn only_the_last_color_is_written() {
        let mut model = Model::new(Color::BLACK);
        assert!(model.asks());
        assert!(!model.is_known());
        let labels = formats(&["rgb(0, 0, 0)", "#000000"]);
        assert_eq!(model.answer(labels.clone(), "#000000"), Next::Nothing);
        assert_eq!(model.label(), "#000000");
        assert!(model.asks());
        // The color changes twice more before the answer.
        assert!(!model.asks());
        assert!(!model.write());
        assert!(model.is_busy());
        assert_eq!(model.answer(labels.clone(), ""), Next::Ask);
        assert!(model.asks());
        assert_eq!(model.answer(labels, ""), Next::Write);
        assert!(!model.is_busy());
        model.next_format();
        assert_eq!(model.label(), "rgb(0, 0, 0)");
        model.next_format();
        assert!(model.write());
        // A provider can have fewer formats for another color.
        assert_eq!(model.answer(formats(&["black"]), ""), Next::Write);
        assert_eq!(model.label(), "black");
        model.answer(vec![], "");
        model.next_format();
        assert_eq!(model.label(), "");
    }
}
