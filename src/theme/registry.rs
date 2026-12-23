//! The usual value of every color of Code OSS. Many follow from another one,
//! so that a theme with a few colors still fits together.
use super::ColorTheme;
use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Copy, Debug)]
struct Hsla {
    hue: f64,
    saturation: f64,
    light: f64,
}

/// Code OSS rounds after every step. The same steps here give the same colors.
#[derive(Clone, Copy, Debug)]
pub struct Color {
    red: u8,
    green: u8,
    blue: u8,
    alpha: f64,
    /// Kept after a step in this space, because the way back loses something.
    exact: Option<Hsla>,
}

fn rounded(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    // JavaScript rounds a half up.
    (value * scale + 0.5).floor() / scale
}

fn part(value: f64) -> f64 {
    rounded(value.clamp(0., 1.), 3)
}

impl Color {
    fn new(red: f64, green: f64, blue: f64, alpha: f64) -> Self {
        let channel = |value: f64| value.clamp(0., 255.) as u8;
        Self {
            red: channel(red),
            green: channel(green),
            blue: channel(blue),
            alpha: part(alpha),
            exact: None,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        let [red, green, blue, alpha] = super::rgba(value)?.to_be_bytes().map(f64::from);
        Some(Self::new(red, green, blue, alpha / 255.))
    }

    pub fn rgba(self) -> u32 {
        let alpha = (self.alpha * 255. + 0.5).floor() as u8;
        u32::from_be_bytes([self.red, self.green, self.blue, alpha])
    }

    fn channels(self) -> [f64; 3] {
        [self.red, self.green, self.blue].map(f64::from)
    }

    fn faded(self, alpha: f64) -> Self {
        Self {
            alpha: part(alpha),
            exact: None,
            ..self
        }
    }

    fn blend(self, other: Self, share: f64) -> [f64; 3] {
        let (a, b) = (self.channels(), other.channels());
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
    }

    fn mix(self, other: Self, share: f64) -> Self {
        let share = share.clamp(0., 1.);
        let [red, green, blue] = self.blend(other, share);
        let alpha = self.alpha + (other.alpha - self.alpha) * share;
        Self::new(red, green, blue, alpha)
    }

    fn over(self, surface: Self) -> Self {
        if self.alpha == 1. || surface.alpha != 1. {
            return self;
        }
        let (a, b) = (self.channels(), surface.channels());
        let [red, green, blue] = std::array::from_fn(|i| b[i] - self.alpha * (b[i] - a[i]));
        Self::new(red, green, blue, 1.)
    }

    fn hsla(self) -> Hsla {
        if let Some(exact) = self.exact {
            return exact;
        }
        let [red, green, blue] = self.channels().map(|value| value / 255.);
        let (max, min) = (red.max(green).max(blue), red.min(green).min(blue));
        let (light, chroma) = ((min + max) / 2., max - min);
        let (mut hue, mut saturation) = (0., 0.);
        if chroma > 0. {
            let width = if light <= 0.5 { light } else { 1. - light } * 2.;
            saturation = (chroma / width).min(1.);
            hue = if max == red {
                (green - blue) / chroma + if green < blue { 6. } else { 0. }
            } else if max == green {
                (blue - red) / chroma + 2.
            } else {
                (red - green) / chroma + 4.
            };
            hue = rounded(hue * 60., 0);
        }
        Hsla {
            hue: hue.clamp(0., 360.).trunc(),
            saturation: part(saturation),
            light: part(light),
        }
    }

    fn lighter(self, share: f64) -> Self {
        let mut exact = self.hsla();
        exact.light = part(exact.light + exact.light * share);
        let Hsla {
            hue,
            saturation,
            light,
        } = exact;
        let high = if light < 0.5 {
            light * (1. + saturation)
        } else {
            light + saturation - light * saturation
        };
        let low = 2. * light - high;
        let channel = |shift: f64| {
            let mut turn = hue / 360. + shift;
            if turn < 0. {
                turn += 1.;
            }
            if turn > 1. {
                turn -= 1.;
            }
            let value = if saturation == 0. {
                light
            } else if turn < 1. / 6. {
                low + (high - low) * 6. * turn
            } else if turn < 0.5 {
                high
            } else if turn < 2. / 3. {
                low + (high - low) * (2. / 3. - turn) * 6.
            } else {
                low
            };
            rounded(value * 255., 0)
        };
        Self {
            exact: Some(exact),
            ..Self::new(channel(1. / 3.), channel(0.), channel(-1. / 3.), self.alpha)
        }
    }

    fn luminance(self) -> f64 {
        let [red, green, blue] = self.channels().map(|value| {
            let value = value / 255.;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        rounded(0.2126 * red + 0.7152 * green + 0.0722 * blue, 4)
    }

    /// A shade between this color and the surface below it.
    fn subtle(self, surface: Self, share: f64, alpha: f64) -> Self {
        let (own, other) = (self.luminance(), surface.luminance());
        let shade = if own < other {
            self.lighter(share * (other - own) / other)
        } else if own > other {
            self.lighter(-share * (own - other) / own)
        } else {
            self
        };
        shade.faded(shade.alpha * alpha)
    }
}

type Table = BTreeMap<String, Vec<Value>>;
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../host/src/theme-colors.json"))
        .expect("bundled colors are valid")
});

impl ColorTheme {
    /// Every color of the window as this theme shows it.
    pub fn resolved(&self) -> BTreeMap<String, Option<u32>> {
        let mut colors: BTreeMap<_, _> = self
            .colors
            .keys()
            .chain(TABLE.keys())
            .map(|id| (id.clone(), None))
            .collect();
        for (id, color) in &mut colors {
            *color = self.named(id, 0).map(Color::rgba);
        }
        colors
    }

    fn named(&self, id: &str, depth: usize) -> Option<Color> {
        if let Some(color) = self.colors.get(id).and_then(|value| Color::parse(value)) {
            return Some(color);
        }
        self.usual(id, depth)
    }

    fn usual(&self, id: &str, depth: usize) -> Option<Color> {
        let kinds = TABLE.get(id)?;
        let index = match self.kind.as_str() {
            "light" => 1,
            "hcDark" => 2,
            "hcLight" => 3,
            _ => 0,
        };
        let value = kinds.get(index).or(kinds.first())?;
        // The names of a contributed theme can't make a circle. Its own can.
        (depth < 32).then(|| self.value(value, depth + 1))?
    }

    fn value(&self, value: &Value, depth: usize) -> Option<Color> {
        if let Some(text) = value.as_str() {
            return match text.starts_with('#') {
                true => Color::parse(text),
                false => self.named(text, depth),
            };
        }
        let list = value.as_array()?;
        let color = |index: usize| self.value(list.get(index)?, depth);
        let number = |index: usize| list.get(index).and_then(Value::as_f64);
        match list.first()?.as_str()? {
            "darken" => Some(color(1)?.lighter(-number(2)?)),
            "lighten" => Some(color(1)?.lighter(number(2)?)),
            "transparent" => {
                let color = color(1)?;
                Some(color.faded(color.alpha * number(2)?))
            }
            "opacity" => Some(color(1)?.faded(number(2)?)),
            "opaque" => {
                let color = color(1)?;
                Some(self.value(&list[2], depth).map_or(color, |s| color.over(s)))
            }
            "first" => (1..list.len()).find_map(color),
            "subtle" => {
                let own = color(1)?;
                let (share, alpha) = (number(3)?, number(4)?);
                Some(match color(2) {
                    Some(surface) => own.subtle(surface, share, alpha),
                    None => own.faded(own.alpha * share * alpha),
                })
            }
            "if" => {
                let defined = self.colors.contains_key(list.get(1)?.as_str()?);
                color(if defined { 2 } else { 3 })
            }
            "mix" => {
                let none = Color::new(0., 0., 0., 0.);
                let (a, b) = (color(1).unwrap_or(none), color(2).unwrap_or(none));
                Some(a.mix(b, number(3)?))
            }
            // The theme's own value, whatever the settings say.
            "theme" => {
                let id = list.get(1)?.as_str()?;
                match self.replaced.get(id) {
                    Some(own) => own
                        .as_deref()
                        .and_then(Color::parse)
                        .or_else(|| self.usual(id, depth)),
                    None => self.named(id, depth),
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    #[test]
    fn every_bundled_theme_has_the_colors_that_code_oss_computes() {
        let checks: BTreeMap<String, String> =
            serde_json::from_str(include_str!("checks.json")).unwrap();
        let themes = super::super::builtins();
        assert_eq!((themes.len(), checks.len()), (19, 19));
        for theme in themes {
            let mut text = String::new();
            let colors = theme.resolved();
            for id in TABLE.keys() {
                write!(text, "{id}=").unwrap();
                if let Some(color) = colors[id] {
                    write!(text, "#{color:08x}").unwrap();
                }
                text.push('\n');
            }
            let hash = text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(format!("{hash:016x}"), checks[&theme.id], "{}", theme.id);
        }
    }

    #[test]
    fn derived_colors_follow_a_changed_one() {
        let mut theme = super::super::find("Dark+").unwrap();
        theme.colors.insert("foreground".into(), "#ff0000".into());
        let colors = theme.resolved();
        assert_eq!(colors["descriptionForeground"], Some(0xff0000b3));
        assert_eq!(colors["contrastBorder"], None);
        theme.kind = "hcDark".into();
        assert_eq!(theme.resolved()["panel.border"], Some(0x6fc3dfff));
        // A name that isn't registered stays as the theme has it.
        theme.colors.insert("my.color".into(), "#123".into());
        assert_eq!(theme.resolved()["my.color"], Some(0x112233ff));
    }
}
