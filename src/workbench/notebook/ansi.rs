//! Escape sequences in printed text. Colors and styles are drawn, and other
//! sequences are left out.
use gpui::{
    FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, UnderlineStyle, px, rgb,
};
use std::ops::Range;
use vt100::Color;

const ESCAPE: char = '\u{1b}';

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Style {
    text: Option<Color>,
    back: Option<Color>,
    line: Option<Color>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    inverse: bool,
}

/// The default colors of a text and what is behind it.
#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub text: u32,
    pub back: u32,
    pub theme: crate::theme::terminal::Colors,
}

impl Style {
    pub(super) fn resolve(&self, colors: &Colors) -> HighlightStyle {
        let color = |color: Option<Color>| {
            color.map(|color| rgb(colors.theme.resolve(color, colors.text, false)).into())
        };
        let (mut text, mut back): (Option<Hsla>, _) = (color(self.text), color(self.back));
        if self.inverse {
            let front = text.unwrap_or(rgb(colors.text).into());
            text = Some(back.unwrap_or(rgb(colors.back).into()));
            back = Some(front);
        }
        HighlightStyle {
            color: text,
            background_color: back,
            font_weight: self.bold.then_some(FontWeight::BOLD),
            font_style: self.italic.then_some(FontStyle::Italic),
            underline: self.underline.then(|| UnderlineStyle {
                thickness: px(1.),
                color: color(self.line),
                wavy: false,
            }),
            strikethrough: self.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            fade_out: self.dim.then_some(0.4),
        }
    }

    /// Follow the numbers of one sequence.
    fn change(&mut self, codes: &str) {
        let mut codes = codes
            .split([';', ':'])
            .map(|code| code.parse().unwrap_or(0));
        while let Some(code) = codes.next() {
            match code {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 | 21 => self.underline = true,
                7 => self.inverse = true,
                9 => self.strike = true,
                22 => (self.bold, self.dim) = (false, false),
                23 => self.italic = false,
                24 => self.underline = false,
                27 => self.inverse = false,
                29 => self.strike = false,
                30..=37 => self.text = Some(Color::Idx(code as u8 - 30)),
                90..=97 => self.text = Some(Color::Idx(code as u8 - 82)),
                39 => self.text = None,
                40..=47 => self.back = Some(Color::Idx(code as u8 - 40)),
                100..=107 => self.back = Some(Color::Idx(code as u8 - 92)),
                49 => self.back = None,
                59 => self.line = None,
                38 | 48 | 58 => {
                    let Some(color) = picked(&mut codes) else {
                        return;
                    };
                    match code {
                        38 => self.text = Some(color),
                        48 => self.back = Some(color),
                        _ => self.line = Some(color),
                    }
                }
                _ => {}
            }
        }
    }
}

/// A color by its number or by its parts.
fn picked(codes: &mut impl Iterator<Item = u32>) -> Option<Color> {
    let mut part = || codes.next().and_then(|code| u8::try_from(code).ok());
    match part()? {
        2 => Some(Color::Rgb(part()?, part()?, part()?)),
        5 => match part()? {
            n @ 0..=15 => Some(Color::Idx(n)),
            // Unlike in a terminal, the steps of these colors are even.
            n @ 16..=231 => {
                let n = n - 16;
                Some(Color::Rgb(n / 36 * 51, n / 6 % 6 * 51, n % 6 * 51))
            }
            n => {
                let gray = (f32::from(n - 232) / 23. * 255.).round() as u8;
                Some(Color::Rgb(gray, gray, gray))
            }
        },
        _ => None,
    }
}

/// The text without its escape sequences, and where it has which style.
pub(super) fn parse(source: &str) -> (String, Vec<(Range<usize>, Style)>) {
    let mut text = String::with_capacity(source.len());
    let mut styles: Vec<(Range<usize>, Style)> = Vec::new();
    let mut style = Style::default();
    let mut rest = source;
    while !rest.is_empty() {
        let end = rest.find(ESCAPE).unwrap_or(rest.len());
        let start = text.len();
        text.extend(
            rest[..end]
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t')),
        );
        if style != Style::default() && text.len() > start {
            match styles.last_mut() {
                Some((range, last)) if range.end == start && *last == style => {
                    range.end = text.len()
                }
                _ => styles.push((start..text.len(), style)),
            }
        }
        rest = rest[end..].strip_prefix(ESCAPE).unwrap_or("");
        if let Some(after) = rest.strip_prefix('[') {
            let codes = after
                .find(|c: char| !matches!(c, '0'..='9' | ';' | ':' | '?' | '<' | '=' | '>' | ' '));
            let Some(end) = codes else { break };
            let last = after[end..].chars().next().unwrap_or_default();
            if last == 'm' {
                style.change(&after[..end]);
            }
            // Text goes on at once after a sequence that is not one.
            let skip = if last.is_ascii_alphabetic() {
                last.len_utf8()
            } else {
                0
            };
            rest = &after[end + skip..];
        }
    }
    (text, styles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(source: &str) -> Vec<(String, Style)> {
        let (text, styles) = parse(source);
        let styles = styles.into_iter();
        styles
            .map(|(range, style)| (text[range].to_owned(), style))
            .collect()
    }

    #[test]
    fn colors_and_styles_apply_until_they_are_reset() {
        let red = Style {
            text: Some(Color::Idx(1)),
            ..Style::default()
        };
        assert_eq!(
            styled("a\u{1b}[31mb\u{1b}[1mc\u{1b}[22;39md\u{1b}[7me\u{1b}[0mf"),
            [
                ("b".into(), red),
                ("c".into(), Style { bold: true, ..red }),
                (
                    "e".into(),
                    Style {
                        inverse: true,
                        ..Style::default()
                    }
                ),
            ]
        );
        assert_eq!(parse("a\u{1b}[31mb\u{1b}[mc").0, "abc");
        // A change without effect does not split a run.
        assert_eq!(styled("\u{1b}[31mab\u{1b}[31mc"), [("abc".into(), red)]);
        assert_eq!(styled("\u{1b}[94mx")[0].1.text, Some(Color::Idx(12)));
        assert_eq!(styled("\u{1b}[103mx")[0].1.back, Some(Color::Idx(11)));
    }

    #[test]
    fn colors_can_be_numbers_or_parts() {
        let text = |source: &str| styled(source)[0].1.text;
        assert_eq!(text("\u{1b}[38;5;9mx"), Some(Color::Idx(9)));
        assert_eq!(text("\u{1b}[38;5;28mx"), Some(Color::Rgb(0, 102, 0)));
        assert_eq!(text("\u{1b}[38;5;255mx"), Some(Color::Rgb(255, 255, 255)));
        assert_eq!(text("\u{1b}[38;2;1;2;3mx"), Some(Color::Rgb(1, 2, 3)));
        // The rest of a sequence that makes no sense is left out.
        assert!(styled("\u{1b}[38;2;1;900;3;1mx").is_empty());
        assert!(styled("\u{1b}[38mx").is_empty());
    }

    #[test]
    fn other_sequences_and_controls_disappear() {
        assert_eq!(parse("a\u{1b}[2Kb\u{1b}[?25lc\u{1b}[1;2Hd").0, "abcd");
        assert_eq!(
            parse("tab\tand\u{7}bell\nline\u{0}").0,
            "tab\tandbell\nline"
        );
        assert_eq!(parse("cut\u{1b}[31").0, "cut");
        assert_eq!(parse("\u{1b}[31é\u{1b}x\u{1b}").0, "éx");
        assert_eq!(parse("").0, "");
    }
}
