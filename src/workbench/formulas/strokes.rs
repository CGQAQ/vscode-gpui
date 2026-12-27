//! Brackets, arrows and other signs that are as large as what they belong to.
//! A font has them in few sizes, so they are drawn here.
use super::shape::{
    Shape,
    Step::{self, Curve, Line, To},
};
use gpui::Hsla;

/// A bracket of this height, whose middle is `axis` above the line of text.
/// `em` is the size of the text.
pub(super) fn bracket(sign: &str, height: f32, axis: f32, em: f32, color: Hsla) -> Option<Shape> {
    let mut shape = Shape::default();
    let (top, bottom) = (-axis - height / 2., -axis + height / 2.);
    let middle = -axis;
    // Large ones are a little wider.
    let grown = (height / em - 1.).clamp(0., 3.) / 3.;
    let bar = 0.055 * em;
    let width;
    let mut line = |x: f32| shape.bar((x, top), (bar, height), color);
    match sign {
        "|" => {
            line(0.11 * em);
            width = 0.28 * em;
        }
        "‖" => {
            line(0.11 * em);
            line(0.29 * em);
            width = 0.46 * em;
        }
        "[" | "⌊" | "⌈" | "⌞" | "⌜" | "⟦" | "]" | "⌋" | "⌉" | "⌟" | "⌝" | "⟧" =>
        {
            let is_left = matches!(sign, "[" | "⌊" | "⌈" | "⌞" | "⌜" | "⟦");
            let foot = 0.22 * em;
            width = 0.4 * em;
            let x = if is_left {
                0.13 * em
            } else {
                width - 0.13 * em - bar
            };
            let corner = matches!(sign, "⌞" | "⌜" | "⌟" | "⌝");
            if !corner {
                line(x);
            }
            if matches!(sign, "⟦" | "⟧") {
                line(if is_left {
                    x + 0.11 * em
                } else {
                    x - 0.11 * em
                });
            }
            let start = if is_left { x } else { x + bar - foot };
            if !matches!(sign, "⌊" | "⌋" | "⌞" | "⌟") {
                shape.bar((start, top), (foot, bar), color);
            }
            if !matches!(sign, "⌈" | "⌉" | "⌜" | "⌝") {
                shape.bar((start, bottom - bar), (foot, bar), color);
            }
        }
        "(" | "⟮" | "⎰" | ")" | "⟯" | "⎱" => {
            width = (0.42 + 0.22 * grown) * em;
            let (near, far) = (0.1 * em, width - 0.06 * em);
            let (tip, thick) = (0.035 * em, (0.075 + 0.02 * grown) * em);
            // The middle of a curve is at a quarter of its ends and three of
            // the points that pull.
            let pull = |middle: f32, end: f32| (4. * middle - end) / 3.;
            let mirror = |x: f32| {
                if matches!(sign, "(" | "⟮" | "⎰") {
                    x
                } else {
                    width - x
                }
            };
            let outer = mirror(pull(near, far - tip));
            let inner = mirror(pull(near + thick, far));
            let (first, last) = (top + 0.3 * height, bottom - 0.3 * height);
            let steps = vec![
                To(mirror(far - tip), top),
                Curve([mirror(far - tip), bottom, outer, first, outer, last]),
                Line(mirror(far), bottom),
                Curve([mirror(far), top, inner, last, inner, first]),
            ];
            shape.path(steps, None, color);
        }
        "{" | "⦃" | "}" | "⦄" => {
            width = 0.52 * em;
            let round = (0.3 * em).min(height / 4.);
            let is_left = matches!(sign, "{" | "⦃");
            let mirror = |x: f32| if is_left { x } else { width - x };
            let (tip, stem, end) = (0.08 * em, 0.26 * em, 0.44 * em);
            let steps = vec![
                To(mirror(end), top),
                Curve([
                    mirror(stem),
                    top + round,
                    mirror(stem),
                    top,
                    mirror(stem),
                    top + round / 2.,
                ]),
                Line(mirror(stem), middle - round),
                Curve([
                    mirror(tip),
                    middle,
                    mirror(stem),
                    middle - round / 2.,
                    mirror(stem),
                    middle,
                ]),
                Curve([
                    mirror(stem),
                    middle + round,
                    mirror(stem),
                    middle,
                    mirror(stem),
                    middle + round / 2.,
                ]),
                Line(mirror(stem), bottom - round),
                Curve([
                    mirror(end),
                    bottom,
                    mirror(stem),
                    bottom - round / 2.,
                    mirror(stem),
                    bottom,
                ]),
            ];
            shape.path(steps, Some(0.065 * em), color);
        }
        "⟨" | "⟩" => {
            width = (0.38 + 0.14 * grown) * em;
            let (near, far) = (0.09 * em, width - 0.07 * em);
            let mirror = |x: f32| if sign == "⟨" { x } else { width - x };
            let steps = vec![
                To(mirror(far), top),
                Line(mirror(near), middle),
                Line(mirror(far), bottom),
            ];
            shape.path(steps, Some(bar), color);
        }
        "/" | "\\" => {
            width = (0.5 + 0.4 * grown) * em;
            let (near, far) = (0.05 * em, width - 0.05 * em);
            let (first, last) = if sign == "/" {
                (far, near)
            } else {
                (near, far)
            };
            shape.path(vec![To(first, top), Line(last, bottom)], Some(bar), color);
        }
        "↑" | "↓" | "↕" | "⇑" | "⇓" | "⇕" => {
            width = 0.6 * em;
            let (half, head) = (width / 2., 0.2 * em);
            let double = matches!(sign, "⇑" | "⇓" | "⇕");
            let (up, down) = (!matches!(sign, "↓" | "⇓"), !matches!(sign, "↑" | "⇑"));
            for x in if double {
                vec![half - 0.08 * em, half + 0.08 * em]
            } else {
                vec![half]
            } {
                let inset = if double { 0.08 * em } else { 0. };
                let from = top + if up { inset } else { 0. };
                let to = bottom - if down { inset } else { 0. };
                shape.path(vec![To(x, from), Line(x, to)], Some(bar), color);
            }
            for (shown, end, back) in [(up, top, head), (down, bottom, -head)] {
                if shown {
                    let steps = vec![
                        To(half - head, end + back),
                        Line(half, end),
                        Line(half + head, end + back),
                    ];
                    shape.path(steps, Some(bar), color);
                }
            }
        }
        _ => return None,
    }
    (shape.width, shape.up, shape.down) = (width, -top, bottom);
    Some(shape)
}

/// Half or all of the head of an arrow.
fn head(x: f32, y: f32, back: f32, (above, below): (bool, bool), em: f32) -> Vec<Step> {
    let (long, high) = (0.17 * em * back, 0.14 * em);
    let first = if above {
        To(x + long, y - high)
    } else {
        To(x, y)
    };
    let mut steps = vec![first, Line(x, y)];
    if below {
        steps.push(Line(x + long, y + high));
    }
    steps
}

/// An arrow or another line from left to right. Its middle is at `y`.
pub(super) fn arrow(sign: &str, width: f32, y: f32, em: f32, color: Hsla) -> Shape {
    let mut shape = Shape {
        width,
        up: 0.16 * em - y,
        down: 0.16 * em + y,
        ..Shape::default()
    };
    const BOTH: (bool, bool) = (true, true);
    const NONE: (bool, bool) = (false, false);
    let bar = 0.05 * em;
    let (above, below) = ((true, false), (false, true));
    // Each line with its place and its heads.
    let apart = 0.11 * em;
    let lines = match sign {
        "→" => vec![(0., NONE, BOTH)],
        "←" => vec![(0., BOTH, NONE)],
        "↔" => vec![(0., BOTH, BOTH)],
        "↦" | "↪" | "↠" => vec![(0., NONE, BOTH)],
        "↩" | "↞" => vec![(0., BOTH, NONE)],
        "⇀" => vec![(0., NONE, above)],
        "⇁" => vec![(0., NONE, below)],
        "↼" => vec![(0., above, NONE)],
        "↽" => vec![(0., below, NONE)],
        "⇌" => vec![(-apart, NONE, above), (apart, below, NONE)],
        "⇋" => vec![(-apart, above, NONE), (apart, NONE, below)],
        "⇄" => vec![(-apart * 1.3, NONE, BOTH), (apart * 1.3, BOTH, NONE)],
        _ => vec![(-0.07 * em, NONE, NONE), (0.07 * em, NONE, NONE)],
    };
    if lines.len() == 2 {
        (shape.up, shape.down) = (0.3 * em - y, 0.3 * em + y);
    }
    let double = matches!(sign, "⇒" | "⇐" | "⇔");
    let (first, last) = (0.03 * em, width - 0.03 * em);
    let inset = |shown: bool| if double && shown { 0.09 * em } else { 0. };
    let (starts, ends) = (inset(sign != "⇒"), inset(sign != "⇐"));
    for (at, left, right) in lines {
        let at = y + at;
        let steps = vec![To(first + starts, at), Line(last - ends, at)];
        shape.path(steps, Some(bar), color);
        for (x, back, sides) in [(first, 1., left), (last, -1., right)] {
            if sides != NONE {
                shape.path(head(x, at, back, sides, em), Some(bar), color);
            }
        }
    }
    let wide = |x: f32, back: f32| {
        let (long, high) = (0.2 * em * back, 0.2 * em);
        vec![To(x + long, y - high), Line(x, y), Line(x + long, y + high)]
    };
    let rises = 0.13 * em;
    match sign {
        "⇒" => shape.path(wide(last, -1.), Some(bar), color),
        "⇐" => shape.path(wide(first, 1.), Some(bar), color),
        "⇔" => {
            shape.path(wide(first, 1.), Some(bar), color);
            shape.path(wide(last, -1.), Some(bar), color);
        }
        "↦" => shape.path(
            vec![To(first, y - rises), Line(first, y + rises)],
            Some(bar),
            color,
        ),
        "↠" => shape.path(head(last - 0.12 * em, y, -1., BOTH, em), Some(bar), color),
        "↞" => shape.path(head(first + 0.12 * em, y, 1., BOTH, em), Some(bar), color),
        "↪" | "↩" => {
            let (x, side) = if sign == "↪" {
                (first, -1.)
            } else {
                (last, 1.)
            };
            let away = x + side * 0.13 * em;
            let steps = vec![
                To(x, y),
                Curve([x, y - 2. * rises, away, y, away, y - 2. * rises]),
            ];
            shape.path(steps, Some(bar), color);
            shape.up = 0.3 * em - y;
        }
        _ => {}
    }
    shape
}

/// A brace or something else along the edge of a part. Its open side is at 0
/// and it goes up from there, or down with a `side` of 1.
pub(super) fn along(sign: &str, width: f32, side: f32, em: f32, color: Hsla) -> Option<Shape> {
    let mut shape = Shape::default();
    let (middle, bar) = (width / 2., 0.05 * em);
    let high = match sign {
        "⏞" | "⏟" => {
            let round = (0.25 * em).min(width / 4.);
            let (stem, tip) = (0.13 * em * side, 0.26 * em * side);
            let steps = vec![
                To(0.02 * em, 0.),
                Curve([round, stem, 0.02 * em, stem, round / 2., stem]),
                Line(middle - round, stem),
                Curve([middle, tip, middle - round / 2., stem, middle, stem]),
                Curve([
                    middle + round,
                    stem,
                    middle,
                    stem,
                    middle + round / 2.,
                    stem,
                ]),
                Line(width - round, stem),
                Curve([
                    width - 0.02 * em,
                    0.,
                    width - round / 2.,
                    stem,
                    width - 0.02 * em,
                    stem,
                ]),
            ];
            shape.path(steps, Some(0.06 * em), color);
            0.28 * em
        }
        "⏠" | "⏡" => {
            let round = (0.2 * em).min(width / 3.);
            let stem = 0.13 * em * side;
            let steps = vec![
                To(0., 0.),
                Curve([round, stem, 0., stem * 0.6, round / 2., stem]),
                Line(width - round, stem),
                Curve([width, 0., width - round / 2., stem, width, stem * 0.6]),
            ];
            shape.path(steps, Some(bar), color);
            0.16 * em
        }
        "⎴" | "⎵" => {
            let edge = 0.16 * em * side;
            let steps = vec![
                To(0., 0.),
                Line(0., edge),
                Line(width, edge),
                Line(width, 0.),
            ];
            shape.path(steps, Some(bar), color);
            0.19 * em
        }
        "^" | "ˇ" => {
            let (edge, tip) = if sign == "^" {
                (0., -0.18 * em)
            } else {
                (-0.18 * em, 0.)
            };
            let steps = vec![To(0., edge), Line(middle, tip), Line(width, edge)];
            shape.path(steps, Some(bar), color);
            0.2 * em
        }
        "~" => {
            let (low, top) = if side > 0. {
                (0.16 * em, 0.)
            } else {
                (0., -0.16 * em)
            };
            let steps = vec![
                To(0., low),
                Curve([
                    width,
                    top,
                    width * 0.35,
                    top - 0.14 * em,
                    width * 0.65,
                    low + 0.14 * em,
                ]),
            ];
            shape.path(steps, Some(bar), color);
            0.2 * em
        }
        _ => return None,
    };
    shape.width = width;
    (shape.up, shape.down) = if side > 0. { (0., high) } else { (high, 0.) };
    Some(shape)
}

/// A root around a part of this size, with its line at the top.
pub(super) fn root(width: f32, up: f32, down: f32, em: f32, color: Hsla) -> Shape {
    let bar = 0.05 * em;
    let height = up + down;
    let start = 0.62 * em;
    let mut shape = Shape {
        width: start + width,
        up,
        down,
        ..Shape::default()
    };
    // The short start is as high as a letter.
    let tick = down - (height * 0.55).min(0.75 * em);
    let steps = vec![
        To(0.05 * em, tick + 0.09 * em),
        Line(0.17 * em, tick),
        Line(0.35 * em, down - 0.06 * em),
        Line(start, bar / 2. - up),
        Line(start + width, bar / 2. - up),
    ];
    shape.path(steps, Some(bar), color);
    let thick = vec![
        To(0.165 * em, tick + 0.01 * em),
        Line(0.345 * em, down - 0.06 * em),
    ];
    shape.path(thick, Some(0.09 * em), color);
    shape
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_stand_around_the_middle_of_the_text() {
        let color = gpui::black();
        for sign in "()[]{}⟨⟩|‖⌊⌋⌈⌉⟦⟧/\\↑↓↕⇑⇓⇕⟮⟯⎰⎱⌜⌝⌞⌟⦃⦄".chars()
        {
            let shape = bracket(&sign.to_string(), 40., 3., 10., color).unwrap();
            assert_eq!((shape.up, shape.down), (23., 17.), "{sign}");
            assert!(shape.width > 2. && shape.width < 11., "{sign}");
            assert!(!shape.marks.is_empty());
        }
        assert!(bracket("x", 40., 3., 10., color).is_none());
    }

    #[test]
    fn lines_are_as_long_as_what_they_belong_to() {
        let color = gpui::black();
        for sign in "→←↔⇒⇐⇔↦↪↩=↠↞⇀⇁↼↽⇌⇋⇄".chars() {
            let shape = arrow(&sign.to_string(), 50., -3., 10., color);
            assert_eq!(shape.width, 50.);
            assert!(shape.up > 4. && shape.down > -2., "{sign}");
        }
        for (sign, side) in [
            ("⏞", -1.),
            ("⏟", 1.),
            ("⎴", -1.),
            ("⎵", 1.),
            ("⏠", -1.),
            ("⏡", 1.),
        ] {
            let shape = along(sign, 30., side, 10., color).unwrap();
            assert_eq!(shape.up > 0., side < 0.);
        }
        assert!(along("x", 30., 1., 10., color).is_none());
    }
}
