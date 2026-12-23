//! Letters that are drawings: lines and corners of tables, blocks, dots and
//! the arrows of prompts. Drawn here instead of with a font, they reach the
//! edges of their cell, so that neighbors join without a gap.
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};

/// How a line goes from the middle of a cell to one of its edges.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Arm {
    None,
    Light,
    Heavy,
    Double,
}

/// To the left, up, right and down, for U+2500 to U+257F: a digit for each, as
/// in `Arm`. The ones without any are drawn in another way.
#[rustfmt::skip]
const ARMS: [u16; 128] = [
    0x1010, 0x2020, 0x0101, 0x0202, 0, 0, 0, 0, 0, 0, 0, 0, 0x0011, 0x0021, 0x0012, 0x0022,
    0x1001, 0x2001, 0x1002, 0x2002, 0x0110, 0x0120, 0x0210, 0x0220, 0x1100, 0x2100, 0x1200, 0x2200, 0x0111, 0x0121, 0x0211, 0x0112,
    0x0212, 0x0221, 0x0122, 0x0222, 0x1101, 0x2101, 0x1201, 0x1102, 0x1202, 0x2201, 0x2102, 0x2202, 0x1011, 0x2011, 0x1021, 0x2021,
    0x1012, 0x2012, 0x1022, 0x2022, 0x1110, 0x2110, 0x1120, 0x2120, 0x1210, 0x2210, 0x1220, 0x2220, 0x1111, 0x2111, 0x1121, 0x2121,
    0x1211, 0x1112, 0x1212, 0x2211, 0x1221, 0x2112, 0x1122, 0x2221, 0x2122, 0x2212, 0x1222, 0x2222, 0, 0, 0, 0,
    0x3030, 0x0303, 0x0031, 0x0013, 0x0033, 0x3001, 0x1003, 0x3003, 0x0130, 0x0310, 0x0330, 0x3100, 0x1300, 0x3300, 0x0131, 0x0313,
    0x0333, 0x3101, 0x1303, 0x3303, 0x3031, 0x1013, 0x3033, 0x3130, 0x1310, 0x3330, 0x3131, 0x1313, 0x3333, 0, 0, 0,
    0, 0, 0, 0, 0x1000, 0x0100, 0x0010, 0x0001, 0x2000, 0x0200, 0x0020, 0x0002, 0x1020, 0x0102, 0x2010, 0x0201,
];

fn arms(ch: char) -> Option<[Arm; 4]> {
    let code = *ARMS.get((ch as usize).checked_sub(0x2500)?)?;
    let arm = |shift: u32| match (code >> shift) & 15 {
        1 => Arm::Light,
        2 => Arm::Heavy,
        3 => Arm::Double,
        _ => Arm::None,
    };
    (code > 0).then(|| [arm(12), arm(8), arm(4), arm(0)])
}

/// How thick lines are, in pixels of the screen.
#[derive(Clone, Copy)]
struct Pen {
    light: i32,
    heavy: i32,
}

/// Left, top, right and bottom, in pixels of the screen.
type Area = [i32; 4];

/// How far an arm goes on past the middle, to the edges of the lines that
/// cross it, counted in halves of a light line.
fn past(arm: Arm, opposite: Arm, sides: [Arm; 2], pen: Pen) -> i32 {
    if sides.contains(&Arm::Heavy) {
        pen.heavy
    } else if sides[0] != sides[1] || arm == opposite {
        if sides.contains(&Arm::Double) {
            pen.light * 3
        } else {
            pen.light
        }
    } else if sides[0] == Arm::None {
        pen.light
    } else {
        -pen.light
    }
}

/// The strips of a crossing in a cell of this size.
fn crossing(arms: [Arm; 4], [width, height]: [i32; 2], pen: Pen) -> Vec<Area> {
    let mut out = vec![];
    for (ix, arm) in arms.into_iter().enumerate() {
        let sides = [arms[(ix + 1) % 4], arms[(ix + 3) % 4]];
        // Left and up come from the edge where the numbers begin.
        let (sideways, first) = (ix % 2 == 0, ix < 2);
        let (long, wide) = if sideways {
            (width, height)
        } else {
            (height, width)
        };
        // Twice the middle, so that nothing is lost by halves.
        let edge = |middle: i32, halves: i32, far: bool| {
            let start = (middle - pen.light) / 2;
            let grow = (halves - pen.light) / 2;
            if far {
                start + pen.light + grow
            } else {
                start - grow
            }
        };
        let mut strip = |from: i32, to: i32, halves: i32| {
            let end = edge(long, halves, first);
            let along = if first { [0, end] } else { [end, long] };
            if along[0] < along[1] {
                out.push(match sideways {
                    true => [along[0], from, along[1], to],
                    false => [from, along[0], to, along[1]],
                });
            }
        };
        let reach = past(arm, arms[(ix + 2) % 4], sides, pen);
        let start = edge(wide, pen.light, false);
        match arm {
            Arm::None => {}
            Arm::Light => strip(start, start + pen.light, reach),
            Arm::Heavy => {
                let start = edge(wide, pen.heavy, false);
                strip(start, start + pen.heavy, reach);
            }
            Arm::Double => {
                // Each of the two lines turns into the one on its side.
                let before = if sideways { arms[1] } else { arms[0] };
                let after = if sideways { arms[3] } else { arms[2] };
                let inner = |side| {
                    if side == Arm::Double {
                        -pen.light
                    } else {
                        reach
                    }
                };
                strip(start - pen.light, start, inner(before));
                strip(start + pen.light, start + 2 * pen.light, inner(after));
            }
        }
    }
    out
}

/// Parts of a cell that are filled, from 0 to 1, and how much color they have.
fn blocks(ch: char) -> Option<(Vec<[f32; 4]>, f32)> {
    let code = ch as u32;
    let eighths = |n: u32| n as f32 / 8.;
    let whole = [0., 0., 1., 1.];
    let one = |area| Some((vec![area], 1.));
    match code {
        0x2580 => one([0., 0., 1., 0.5]),
        0x2581..=0x2588 => one([0., 1. - eighths(code - 0x2580), 1., 1.]),
        0x2589..=0x258f => one([0., 0., eighths(0x2590 - code), 1.]),
        0x2590 => one([0.5, 0., 1., 1.]),
        0x2591..=0x2593 => Some((vec![whole], (code - 0x2590) as f32 / 4.)),
        0x2594 => one([0., 0., 1., 0.125]),
        0x2595 => one([0.875, 0., 1., 1.]),
        0x2596..=0x259f => {
            // The quarters: above left and right, below left and right.
            let set = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(code - 0x2596) as usize];
            Some((grid(set, 2), 1.))
        }
        0x1fb00..=0x1fb3b => {
            // All sets of six parts, without those that are a block above.
            let mut set = code - 0x1fb00 + 1;
            set += u32::from(set >= 0b010101);
            set += u32::from(set >= 0b101010);
            Some((grid(set, 3), 1.))
        }
        0x1fb70..=0x1fb75 => {
            let left = eighths(code - 0x1fb6f);
            one([left, 0., left + 0.125, 1.])
        }
        0x1fb76..=0x1fb7b => {
            let top = eighths(code - 0x1fb75);
            one([0., top, 1., top + 0.125])
        }
        0x1fb82..=0x1fb86 => one([
            0.,
            0.,
            1.,
            eighths([2, 3, 5, 6, 7][code as usize - 0x1fb82]),
        ]),
        0x1fb87..=0x1fb8b => {
            let left = 1. - eighths([2, 3, 5, 6, 7][code as usize - 0x1fb87]);
            one([left, 0., 1., 1.])
        }
        _ => None,
    }
}

/// The parts of a cell with two columns, by the bits of a number.
fn grid(set: u32, rows: u32) -> Vec<[f32; 4]> {
    let on = (0..rows * 2).filter(|bit| set >> bit & 1 == 1);
    on.map(|bit| {
        let (x, y) = ((bit % 2) as f32 / 2., (bit / 2) as f32);
        let rows = rows as f32;
        [x, y / rows, x + 0.5, (y + 1.) / rows]
    })
    .collect()
}

/// The number of dashes, if they are heavy, and if they go from side to side.
fn dashes(ch: char) -> Option<(usize, bool, bool)> {
    let code = ch as usize;
    let (count, code) = match code {
        0x2504..=0x2507 => (3, code - 0x2504),
        0x2508..=0x250b => (4, code - 0x2508),
        0x254c..=0x254f => (2, code - 0x254c),
        _ => return None,
    };
    Some((count, code % 2 == 1, code < 2))
}

/// Corners of a shape, from 0 to 1. A line if it is not filled.
fn arrow(ch: char) -> Option<(&'static [(f32, f32)], bool)> {
    const RIGHT: &[(f32, f32)] = &[(0., 0.), (1., 0.5), (0., 1.)];
    const LEFT: &[(f32, f32)] = &[(1., 0.), (0., 0.5), (1., 1.)];
    const RISING: &[(f32, f32)] = &[(0., 1.), (1., 0.)];
    const FALLING: &[(f32, f32)] = &[(0., 0.), (1., 1.)];
    Some(match ch {
        '\u{e0b0}' => (RIGHT, true),
        '\u{e0b1}' => (RIGHT, false),
        '\u{e0b2}' => (LEFT, true),
        '\u{e0b3}' => (LEFT, false),
        '\u{e0b8}' => (&[(0., 0.), (1., 1.), (0., 1.)], true),
        '\u{e0ba}' => (&[(1., 0.), (1., 1.), (0., 1.)], true),
        '\u{e0bc}' => (&[(0., 0.), (1., 0.), (0., 1.)], true),
        '\u{e0be}' => (&[(0., 0.), (1., 0.), (1., 1.)], true),
        '\u{e0b9}' | '\u{e0bf}' | '\u{2572}' => (FALLING, false),
        '\u{e0bb}' | '\u{e0bd}' | '\u{2571}' => (RISING, false),
        _ => return None,
    })
}

/// Whether this is drawn here.
pub(super) fn draws(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{259f}' | '\u{2800}'..='\u{28ff}' | '\u{e0b0}'..='\u{e0bf}')
        || blocks(ch).is_some()
}

struct Brush<'a> {
    cell: Bounds<Pixels>,
    color: Hsla,
    window: &'a mut Window,
}

impl Brush<'_> {
    /// A part of the cell, from 0 to 1.
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.cell.origin + point(self.cell.size.width * x, self.cell.size.height * y)
    }

    /// Pixels of the screen, from the first one of the cell.
    fn strip(&mut self, [left, top, right, bottom]: Area) {
        let scale = self.window.scale_factor();
        let snap = |value: Pixels| (f32::from(value) * scale).round();
        let corner = [snap(self.cell.left()), snap(self.cell.top())];
        let at = |x: i32, y: i32| {
            let pixel = |from: f32, to: i32| px((from + to as f32) / scale);
            point(pixel(corner[0], x), pixel(corner[1], y))
        };
        let area = Bounds::from_corners(at(left, top), at(right, bottom));
        self.window.paint_quad(fill(area, self.color));
    }

    fn size(&self) -> [i32; 2] {
        let scale = self.window.scale_factor();
        let snap = |value: Pixels| (f32::from(value) * scale).round() as i32;
        let cell = &self.cell;
        [
            snap(cell.right()) - snap(cell.left()),
            snap(cell.bottom()) - snap(cell.top()),
        ]
    }

    fn pen(&self) -> Pen {
        let pixels = |width: f32| ((self.window.scale_factor() * width).round() as i32).max(1);
        Pen {
            light: pixels(1.),
            heavy: pixels(3.),
        }
    }

    fn path(&mut self, path: PathBuilder) {
        if let Ok(path) = path.build() {
            self.window.paint_path(path, self.color);
        }
    }

    fn dashes(&mut self, count: usize, heavy: bool, sideways: bool) {
        let (size, pen) = (self.size(), self.pen());
        let thick = if heavy { pen.heavy } else { pen.light };
        let (long, wide) = if sideways {
            (size[0], size[1])
        } else {
            (size[1], size[0])
        };
        let start = (wide - thick) / 2;
        for ix in 0..count {
            let edge = |part: f32| ((ix as f32 + part) / count as f32 * long as f32).round() as i32;
            let (from, to) = (edge(0.2), edge(0.8));
            self.strip(match sideways {
                true => [from, start, to, start + thick],
                false => [start, from, start + thick, to],
            });
        }
    }

    /// A round corner, from the middle of one edge to that of another.
    fn corner(&mut self, right: bool, down: bool) {
        let scale = self.window.scale_factor();
        let ([width, height], pen) = (self.size(), self.pen());
        // The middle of the straight lines that it goes on in.
        let middle = |size: i32, start: Pixels| {
            let start = (f32::from(start) * scale).round();
            let from = (size - pen.light) / 2;
            px((start + from as f32 + pen.light as f32 / 2.) / scale)
        };
        let center = point(
            middle(width, self.cell.left()),
            middle(height, self.cell.top()),
        );
        let cell = &self.cell;
        let x = if right { cell.right() } else { cell.left() };
        let y = if down { cell.bottom() } else { cell.top() };
        let radius = cell.size.width.min(cell.size.height) / 2.;
        let bend = center.y + if down { radius } else { -radius };
        let mut path = PathBuilder::stroke(px(pen.light as f32 / scale));
        path.move_to(point(center.x, y));
        path.line_to(point(center.x, bend));
        path.curve_to(point(x, center.y), center);
        self.path(path);
    }

    fn shape(&mut self, corners: &[(f32, f32)], filled: bool) {
        let mut path = if filled {
            PathBuilder::fill()
        } else {
            PathBuilder::stroke(px(1.))
        };
        for (ix, (x, y)) in corners.iter().enumerate() {
            let at = self.at(*x, *y);
            if ix == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if filled {
            path.close();
        }
        self.path(path);
    }

    /// Half a circle, with its flat side at the left or the right.
    fn half_circle(&mut self, right: bool, filled: bool) {
        // How far the handles of a curve are that looks like a quarter.
        const BEND: f32 = 0.5523;
        let (flat, round) = if right { (1., 0.) } else { (0., 1.) };
        let handle = flat + (round - flat) * BEND;
        let mut path = if filled {
            PathBuilder::fill()
        } else {
            PathBuilder::stroke(px(1.))
        };
        path.move_to(self.at(flat, 0.));
        let (above, below) = (0.5 - BEND / 2., 0.5 + BEND / 2.);
        path.cubic_bezier_to(
            self.at(round, 0.5),
            self.at(handle, 0.),
            self.at(round, above),
        );
        path.cubic_bezier_to(
            self.at(flat, 1.),
            self.at(round, below),
            self.at(handle, 1.),
        );
        if filled {
            path.close();
        }
        self.path(path);
    }

    /// Dots in two columns and four rows.
    fn dots(&mut self, set: u32) {
        let space = self.cell.size;
        let dot = (space.width / 4.).min(space.height / 8.).max(px(1.));
        for (bit, (col, row)) in [
            (0, 0),
            (0, 1),
            (0, 2),
            (1, 0),
            (1, 1),
            (1, 2),
            (0, 3),
            (1, 3),
        ]
        .into_iter()
        .enumerate()
        {
            if set >> bit & 1 == 1 {
                let middle = self.at(0.25 + col as f32 / 2., (2 * row + 1) as f32 / 8.);
                let area = Bounds::centered_at(middle, size(dot, dot));
                let round = fill(area, self.color).corner_radii(dot / 2.);
                self.window.paint_quad(round);
            }
        }
    }
}

pub(super) fn paint(ch: char, cell: Bounds<Pixels>, mut color: Hsla, window: &mut Window) {
    let filled = blocks(ch);
    if let Some((_, part)) = &filled {
        color.a *= part;
    }
    let mut brush = Brush {
        cell,
        color,
        window,
    };
    if let Some((areas, _)) = filled {
        let [width, height] = brush.size();
        let scale = |part: f32, size: i32| (part * size as f32).round() as i32;
        for [left, top, right, bottom] in areas {
            brush.strip([
                scale(left, width),
                scale(top, height),
                scale(right, width),
                scale(bottom, height),
            ]);
        }
    } else if let Some(arms) = arms(ch) {
        for area in crossing(arms, brush.size(), brush.pen()) {
            brush.strip(area);
        }
    } else if let Some((count, heavy, sideways)) = dashes(ch) {
        brush.dashes(count, heavy, sideways);
    } else if let Some((corners, filled)) = arrow(ch) {
        brush.shape(corners, filled);
    } else {
        match ch {
            '\u{256d}' => brush.corner(true, true),
            '\u{256e}' => brush.corner(false, true),
            '\u{256f}' => brush.corner(false, false),
            '\u{2570}' => brush.corner(true, false),
            '\u{2573}' => {
                brush.shape(&[(0., 0.), (1., 1.)], false);
                brush.shape(&[(0., 1.), (1., 0.)], false);
            }
            '\u{e0b4}' | '\u{e0b5}' => brush.half_circle(false, ch == '\u{e0b4}'),
            '\u{e0b6}' | '\u{e0b7}' => brush.half_circle(true, ch == '\u{e0b6}'),
            _ => brush.dots(ch as u32 & 0xff),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEN: Pen = Pen { light: 1, heavy: 3 };

    /// The pixels of a letter in a cell of 9 by 11.
    fn picture(ch: char) -> Vec<String> {
        let mut rows = vec![vec!['.'; 9]; 11];
        for [left, top, right, bottom] in crossing(arms(ch).unwrap(), [9, 11], PEN) {
            for row in &mut rows[top as usize..bottom as usize] {
                row[left as usize..right as usize].fill('#');
            }
        }
        let rows = rows.into_iter();
        rows.map(String::from_iter).collect()
    }

    #[test]
    fn lines_reach_the_edges_and_meet_in_the_middle() {
        assert_eq!(picture('┌')[4..7], [".........", "....#####", "....#...."]);
        assert_eq!(picture('┼')[4..7], ["....#....", "#########", "....#...."]);
        assert_eq!(picture('┤')[4..7], ["....#....", "#####....", "....#...."]);
        assert_eq!(
            picture('┏')[3..8],
            [
                ".........",
                "...######",
                "...######",
                "...######",
                "...###..."
            ]
        );
        assert_eq!(picture('┃')[0], "...###...");
        assert_eq!(picture('╼')[4..7], ["....#####", "#########", "....#####"]);
    }

    #[test]
    fn double_lines_turn_without_crossing() {
        let corner = picture('╔');
        assert_eq!(
            corner[3..9],
            [
                ".........",
                "...######",
                "...#.....",
                "...#.####",
                "...#.#...",
                "...#.#..."
            ]
        );
        let cross = picture('╬');
        assert_eq!(
            cross[3..8],
            [
                "...#.#...",
                "####.####",
                ".........",
                "####.####",
                "...#.#..."
            ]
        );
        assert_eq!(
            picture('╠')[3..8],
            [
                "...#.#...",
                "...#.####",
                "...#.....",
                "...#.####",
                "...#.#..."
            ]
        );
        // One line that ends at two.
        assert_eq!(picture('╢')[4..7], ["...#.#...", "####.#...", "...#.#..."]);
        assert_eq!(picture('╪')[3..8].join("\n").matches('#').count(), 21);
    }

    #[test]
    fn every_letter_of_the_ranges_has_one_way_to_be_drawn() {
        for code in 0x2500..=0x257f {
            let ch = char::from_u32(code).unwrap();
            let round = ('\u{256d}'..='\u{2570}').contains(&ch) || ch == '\u{2573}';
            let ways = [
                arms(ch).is_some(),
                dashes(ch).is_some(),
                arrow(ch).is_some(),
                round,
            ];
            assert_eq!(ways.iter().filter(|way| **way).count(), 1, "{ch}");
        }
        for code in (0x2580..=0x259f).chain(0x1fb00..=0x1fb3b) {
            let (areas, _) = blocks(char::from_u32(code).unwrap()).unwrap();
            for [left, top, right, bottom] in areas {
                assert!(0. <= left && left < right && right <= 1., "{code:x}");
                assert!(0. <= top && top < bottom && bottom <= 1., "{code:x}");
            }
        }
        assert!(!draws('a') && !draws('\u{e0a0}') && !draws('\u{1fb3c}'));
        assert!(draws('\u{28ff}') && draws('\u{e0b4}'));
    }

    #[test]
    fn blocks_cover_their_part() {
        let area = |ch| {
            let (areas, part) = blocks(ch).unwrap();
            let sum = areas.iter().map(|a| (a[2] - a[0]) * (a[3] - a[1]));
            (sum.sum::<f32>() * part * 100.).round() as i32
        };
        for (ch, part) in [
            ('▀', 50),
            ('▂', 25),
            ('█', 100),
            ('▎', 25),
            ('░', 25),
            ('▓', 75),
            ('▖', 25),
            ('▙', 75),
            ('▞', 50),
            ('\u{1fb00}', 17),
            ('\u{1fb14}', 50),
            ('\u{1fb3b}', 83),
            ('\u{1fb8b}', 88),
        ] {
            assert_eq!(area(ch), part, "{ch}");
        }
        assert_eq!(blocks('▝').unwrap().0, [[0.5, 0., 1., 0.5]]);
        assert_eq!(blocks('▍').unwrap().0, [[0., 0., 0.375, 1.]]);
    }
}
