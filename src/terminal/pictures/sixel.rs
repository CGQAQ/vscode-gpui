//! Pictures that are six dots high per line of letters, from the terminals of
//! Digital.
use image::{Rgba, RgbaImage};

/// No side of a picture is longer.
pub(super) const SIDE: u32 = 4096;
const PIXELS: usize = 16_000_000;

/// The first colors of a VT340, in percent.
const FIRST: [[u8; 3]; 16] = [
    [0, 0, 0],
    [20, 20, 80],
    [80, 13, 13],
    [20, 80, 20],
    [80, 20, 80],
    [20, 80, 80],
    [80, 80, 20],
    [53, 53, 53],
    [26, 26, 26],
    [33, 33, 60],
    [60, 26, 26],
    [33, 60, 33],
    [60, 33, 60],
    [33, 60, 60],
    [60, 60, 33],
    [80, 80, 80],
];

fn percent([r, g, b]: [u8; 3]) -> Rgba<u8> {
    let part = |value: u8| ((u32::from(value.min(100)) * 255 + 50) / 100) as u8;
    Rgba([part(r), part(g), part(b), 255])
}

/// Digital counts hues from blue.
fn hue(h: u32, l: u32, s: u32) -> Rgba<u8> {
    let (l, s) = (l.min(100) as f32 / 100., s.min(100) as f32 / 100.);
    let h = ((h + 240) % 360) as f32 / 60.;
    let chroma = (1. - (2. * l - 1.).abs()) * s;
    let x = chroma * (1. - (h % 2. - 1.).abs());
    let (r, g, b) = match h as u8 {
        0 => (chroma, x, 0.),
        1 => (x, chroma, 0.),
        2 => (0., chroma, x),
        3 => (0., x, chroma),
        4 => (x, 0., chroma),
        _ => (chroma, 0., x),
    };
    let part = |value: f32| ((value + l - chroma / 2.) * 255.).round() as u8;
    Rgba([part(r), part(g), part(b), 255])
}

/// Dots that grow with what is drawn.
struct Canvas {
    rows: Vec<Vec<u8>>,
    wide: usize,
    dots: usize,
}

impl Canvas {
    /// Six dots from top to bottom, some of them in a color.
    fn draw(&mut self, x: usize, y: usize, count: usize, bits: u8, color: u8) {
        let end = (x + count).min(SIDE as usize);
        for bit in (0..6).filter(|bit| bits & 1 << bit != 0) {
            let y = y + bit;
            if y >= SIDE as usize || x >= end {
                continue;
            }
            if self.rows.len() <= y {
                self.rows.resize(y + 1, vec![]);
            }
            let row = &mut self.rows[y];
            if row.len() < end {
                if self.dots + end - row.len() > PIXELS {
                    return;
                }
                self.dots += end - row.len();
                // Zero is a dot that nobody drew.
                row.resize(end, 0);
            }
            row[x..end].fill(color);
            self.wide = self.wide.max(end);
        }
    }
}

/// Read a picture, which begins with its numbers and `q`.
pub(super) fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let start = bytes.iter().position(|byte| *byte == b'q')? + 1;
    let mut colors = [percent([0, 0, 0]); 256];
    for (color, first) in colors.iter_mut().zip(FIRST) {
        *color = percent(first);
    }
    let mut canvas = Canvas {
        rows: vec![],
        wide: 0,
        dots: 0,
    };
    let mut asked = (0, 0);
    let (mut x, mut y, mut color, mut repeat) = (0, 0, 0, 1);
    let mut rest = &bytes[start..];
    while let [byte, more @ ..] = rest {
        rest = more;
        match byte {
            b'"' => {
                let size;
                (size, rest) = numbers(rest);
                if let [_, _, wide, high, ..] = size[..] {
                    asked = (wide.min(SIDE), high.min(SIDE));
                }
            }
            b'#' => {
                let values;
                (values, rest) = numbers(rest);
                color = values.first().map_or(0, |number| number % 256) as usize;
                match values[..] {
                    [_, 1, h, l, s] => colors[color] = hue(h, l, s),
                    [_, 2, r, g, b] => {
                        colors[color] = percent([r, g, b].map(|part| part.min(100) as u8));
                    }
                    _ => {}
                }
            }
            b'!' => {
                let count;
                (count, rest) = numbers(rest);
                repeat = count
                    .first()
                    .map_or(1, |count| (*count).clamp(1, SIDE) as usize);
            }
            b'$' => x = 0,
            b'-' => (x, y) = (0, y + 6),
            0x3f..=0x7e => {
                // The first color has the last place, because zero is empty.
                let number = if color == 0 { 255 } else { color as u8 };
                canvas.draw(x, y, repeat, byte - 0x3f, number);
                (x, repeat) = (x + repeat, 1);
            }
            _ => {}
        }
        if y >= SIDE as usize {
            break;
        }
    }
    let wide = asked.0.max(canvas.wide as u32);
    let high = asked.1.max(canvas.rows.len() as u32);
    if wide == 0 || high == 0 || wide as usize * high as usize > PIXELS {
        return None;
    }
    colors[255] = colors[0];
    let mut image = RgbaImage::new(wide, high);
    for (y, row) in canvas.rows.iter().enumerate() {
        for (x, color) in row.iter().enumerate().filter(|(_, color)| **color != 0) {
            image.put_pixel(x as u32, y as u32, colors[usize::from(*color)]);
        }
    }
    Some(image)
}

/// The numbers at the beginning, and what follows them.
fn numbers(bytes: &[u8]) -> (Vec<u32>, &[u8]) {
    let part = |byte: &u8| byte.is_ascii_digit() || *byte == b';';
    let end = bytes
        .iter()
        .position(|byte| !part(byte))
        .unwrap_or(bytes.len());
    let text = std::str::from_utf8(&bytes[..end]).unwrap_or_default();
    let numbers = text.split(';').take(8);
    let numbers = numbers.map(|number| number.parse().unwrap_or(0));
    (numbers.collect(), &bytes[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);
    const NONE: Rgba<u8> = Rgba([0, 0, 0, 0]);

    #[test]
    fn dots_have_their_places_and_colors() {
        // Two red columns of six dots, then the upper three of a blue one,
        // and a line with one dot.
        let image = decode(b"q#1;2;100;0;0!2~$#2;2;0;0;100!2?F-#1@").unwrap();
        assert_eq!(image.dimensions(), (3, 7));
        assert_eq!(*image.get_pixel(1, 5), RED);
        assert_eq!(*image.get_pixel(2, 2), BLUE);
        assert_eq!(*image.get_pixel(2, 3), NONE);
        assert_eq!(*image.get_pixel(0, 6), RED);
        assert_eq!(*image.get_pixel(1, 6), NONE);
    }

    #[test]
    fn colors_can_be_hues_and_the_first_ones_are_known() {
        let image = decode(b"0;1;0q#5;1;120;50;100~#6;1;0;50;100~#0~#2~").unwrap();
        assert_eq!(*image.get_pixel(0, 0), RED);
        assert_eq!(*image.get_pixel(1, 0), BLUE);
        assert_eq!(*image.get_pixel(2, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(3, 0), Rgba([204, 33, 33, 255]));
    }

    #[test]
    fn a_picture_can_have_a_size_but_not_any() {
        assert_eq!(decode(b"q\"1;1;8;12~").unwrap().dimensions(), (8, 12));
        assert!(decode(b"q").is_none());
        assert!(decode(b"no picture").is_none());
        let wide = decode(b"q!99999999~").unwrap();
        assert_eq!(wide.dimensions(), (SIDE, 6));
        assert!(decode(b"q\"1;1;99999;99999~").is_none());
        let long = [b"q".as_slice(), &b"~-".repeat(2000)].concat();
        assert!(decode(&long).unwrap().height() <= SIDE);
    }
}
