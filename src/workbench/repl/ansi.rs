//! Colors and other styles that a program writes into its output, as
//! `debugANSIHandling.ts` of VS Code reads them.
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// More of a line isn't drawn.
const LONGEST: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Ink {
    /// One of the 16 colors that a theme has for terminals.
    Named(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub(in crate::workbench) enum Effect {
    Bold,
    Dim,
    Italic,
    Underline,
    DoubleUnderline,
    Blink,
    RapidBlink,
    Hidden,
    StrikeThrough,
    Overline,
    Superscript,
    Subscript,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Style {
    pub text: Option<Ink>,
    pub ground: Option<Ink>,
    pub line: Option<Ink>,
    effects: u16,
    /// Another font than the usual one, from 1 to 10.
    pub font: u8,
}

impl Style {
    pub fn has(&self, effect: Effect) -> bool {
        self.effects & 1 << effect as u8 != 0
    }

    /// Turn an effect on, and those off that can't be there at the same time.
    fn set(&mut self, effect: Effect, others: &[Effect]) {
        self.clear(others);
        self.effects |= 1 << effect as u8;
    }

    fn clear(&mut self, effects: &[Effect]) {
        for effect in effects {
            self.effects &= !(1 << *effect as u8);
        }
    }

    fn place(&mut self, kind: u32) -> Option<&mut Option<Ink>> {
        match kind {
            38 => Some(&mut self.text),
            48 => Some(&mut self.ground),
            58 => Some(&mut self.line),
            _ => None,
        }
    }

    /// A color with a number of its own or with its three parts.
    fn color(&mut self, codes: &[u32]) {
        let ink = match codes[1..] {
            [5, color, ..] => match u8::try_from(color) {
                Ok(color) => numbered(color),
                Err(_) => return,
            },
            [2, red, green, blue, ..] => {
                let parts = [red, green, blue].map(u8::try_from);
                let [Ok(red), Ok(green), Ok(blue)] = parts else {
                    return;
                };
                Ink::Rgb(red, green, blue)
            }
            _ => return,
        };
        if let Some(place) = self.place(codes[0]) {
            *place = Some(ink);
        }
    }

    fn apply(&mut self, code: u32, is_inverted: &mut bool) {
        use Effect::{
            Blink, Bold, Dim, DoubleUnderline, Hidden, Italic, Overline, RapidBlink, StrikeThrough,
            Subscript, Superscript, Underline,
        };
        match code {
            // The color of lines stays, as in VS Code.
            0 => {
                let line = self.line;
                *self = Self {
                    line,
                    ..Self::default()
                };
            }
            1 => self.set(Bold, &[]),
            2 => self.set(Dim, &[]),
            3 => self.set(Italic, &[]),
            4 => self.set(Underline, &[DoubleUnderline]),
            5 => self.set(Blink, &[]),
            6 => self.set(RapidBlink, &[]),
            7 | 27 => {
                if *is_inverted != (code == 7) {
                    *is_inverted = code == 7;
                    std::mem::swap(&mut self.text, &mut self.ground);
                }
            }
            8 => self.set(Hidden, &[]),
            9 => self.set(StrikeThrough, &[]),
            10..=20 => self.font = (code - 10) as u8,
            21 => self.set(DoubleUnderline, &[Underline]),
            22 => self.clear(&[Bold, Dim]),
            23 => {
                self.clear(&[Italic]);
                if self.font == 10 {
                    self.font = 0;
                }
            }
            24 => self.clear(&[Underline, DoubleUnderline]),
            25 => self.clear(&[Blink, RapidBlink]),
            28 => self.clear(&[Hidden]),
            29 => self.clear(&[StrikeThrough]),
            30..=37 => self.text = Some(Ink::Named((code - 30) as u8)),
            39 => self.text = None,
            40..=47 => self.ground = Some(Ink::Named((code - 40) as u8)),
            49 => self.ground = None,
            53 => self.set(Overline, &[]),
            55 => self.clear(&[Overline]),
            59 => self.line = None,
            73 => self.set(Superscript, &[Subscript]),
            74 => self.set(Subscript, &[Superscript]),
            75 => self.clear(&[Superscript, Subscript]),
            90..=97 => self.text = Some(Ink::Named((code - 82) as u8)),
            100..=107 => self.ground = Some(Ink::Named((code - 92) as u8)),
            _ => {}
        }
    }
}

/// The first 16 colors are those of the theme, the others are a cube and grays.
fn numbered(color: u8) -> Ink {
    let part = |value: u8, most: u8| {
        ((u32::from(value) * 255 + u32::from(most) / 2) / u32::from(most)) as u8
    };
    match color {
        0..=15 => Ink::Named(color),
        16..=231 => {
            let color = color - 16;
            Ink::Rgb(
                part(color / 36, 5),
                part(color / 6 % 6, 5),
                part(color % 6, 5),
            )
        }
        _ => {
            let level = part(color - 232, 23);
            Ink::Rgb(level, level, level)
        }
    }
}

/// Sequences with styles. VS Code hides all others.
static STYLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[34][0-8]|9[0-7]|10[0-7]|[0-9]|2[1-5,7-9]|[34]9|5[8,9]|1[0-9])(?:;[349][0-7]|10[0-7]|[013]|[245]|[34]9)?(?:;[012]?[0-9]?[0-9])*;?m$")
        .expect("a pattern of this file")
});

pub(in crate::workbench) type Runs = Vec<(Range<usize>, Style)>;

/// The style at one place of a text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Pen {
    style: Style,
    is_inverted: bool,
}

/// The text without its sequences, and the parts of it with a style. The pen
/// goes on where the text before this one ended.
pub(in crate::workbench) fn read(text: &str, pen: &mut Pen) -> (String, Runs) {
    let mut plain = String::with_capacity(text.len());
    let mut runs = Runs::new();
    let mut has_ends = true;
    let mut rest = text;
    while !rest.is_empty() {
        if has_ends && let Some(sequence) = rest.strip_prefix("\x1b[") {
            let ends =
                |c: char| matches!(c, 'A'..='D' | 'H'..='K' | 'f' | 'h' | 'm' | 'p' | 's' | 'u');
            if let Some(end) = sequence.find(ends) {
                let (codes, after) = sequence.split_at(end + 1);
                rest = after;
                if STYLES.is_match(codes) {
                    let codes = codes[..end].split(';').filter(|code| !code.is_empty());
                    let codes: Vec<u32> = codes.filter_map(|code| code.parse().ok()).collect();
                    match codes.first() {
                        Some(38 | 48 | 58) => pen.style.color(&codes),
                        _ => codes
                            .iter()
                            .for_each(|code| pen.style.apply(*code, &mut pen.is_inverted)),
                    }
                }
                continue;
            }
            has_ends = false;
        }
        let next = rest.bytes().skip(1).position(|byte| byte == 0x1b);
        let (part, after) = rest.split_at(next.map_or(rest.len(), |at| at + 1));
        rest = after;
        let start = plain.len();
        plain.push_str(part);
        let end = plain.len();
        match runs.last_mut() {
            Some((range, last)) if range.end == start && *last == pen.style => range.end = end,
            _ if pen.style != Style::default() => runs.push((start..end, pen.style)),
            _ => {}
        }
    }
    (plain, runs)
}

/// What there is room for, if that is not all of it. A long line ends with dots.
pub(in crate::workbench) fn shorten(text: &str, runs: &Runs) -> Option<(String, Runs)> {
    shorten_to(text, runs, LONGEST)
}

pub(in crate::workbench) fn shorten_to(
    text: &str,
    runs: &Runs,
    longest: usize,
) -> Option<(String, Runs)> {
    // Each line can go to its end, or to the place of the first letter that is too much.
    let end_of = |line: &str| {
        // Letters outside of the usual ones count twice in VS Code.
        let mut room = longest;
        let ends = line
            .trim_end_matches(['\r', '\n'])
            .char_indices()
            .find(|(_, c)| {
                let left = room.checked_sub(c.len_utf16());
                room = left.unwrap_or(room);
                left.is_none()
            });
        ends.map(|(at, _)| at)
    };
    if text.len() <= longest || text.lines().all(|line| end_of(line).is_none()) {
        return None;
    }
    let (mut short, mut parts) = (String::new(), Runs::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let cut = end_of(line);
        let kept = start..start + cut.unwrap_or(line.len());
        // The dots look like the letters that they stand for.
        let reach = kept.end + usize::from(cut.is_some());
        let base = short.len();
        short.push_str(&text[kept.clone()]);
        if cut.is_some() {
            short.push('…');
        }
        let dots = short.len();
        for (range, style) in runs {
            let (from, to) = (range.start.max(kept.start), range.end.min(reach));
            if from < to {
                let to = if to > kept.end {
                    dots
                } else {
                    base + to - kept.start
                };
                parts.push((base + from - kept.start..to, *style));
            }
        }
        if cut.is_some() && line.ends_with('\n') {
            short.push('\n');
        }
        start += line.len();
    }
    Some((short, parts))
}
