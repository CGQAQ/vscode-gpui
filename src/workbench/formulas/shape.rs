//! A drawn part of a formula: how much room it takes and what is in it. The
//! place (0, 0) is where its line of text starts, and y counts downwards.
use gpui::{
    App, Bounds, Hsla, PathBuilder, Pixels, Point, ShapedLine, TextAlign, Window, fill, point, px,
    size,
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    To(f32, f32),
    Line(f32, f32),
    /// The end and then the two points that pull at the curve.
    Curve([f32; 6]),
}

#[derive(Clone)]
pub(super) enum Mark {
    Text(Box<ShapedLine>),
    Bar {
        width: f32,
        height: f32,
    },
    /// A line of this width, or an area without one.
    Path {
        steps: Vec<Step>,
        width: Option<f32>,
    },
}

#[derive(Clone, Default)]
pub(super) struct Shape {
    pub width: f32,
    /// How far it goes above the line of text and below it. One of them is
    /// less than zero if all of it is on the other side.
    pub up: f32,
    pub down: f32,
    /// How far the end of a leaning letter goes beyond its width.
    pub lean: f32,
    /// Whether it is one letter, so that small text can stand close to it.
    pub letter: bool,
    pub marks: Vec<(f32, f32, Hsla, Mark)>,
}

impl Shape {
    pub fn space(width: f32) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    pub fn height(&self) -> f32 {
        self.up + self.down
    }

    /// Put another part at a place of this one.
    pub fn add(&mut self, x: f32, y: f32, other: Shape) {
        let is_first = self.marks.is_empty() && self.height() == 0.;
        if other.height() != 0. || !other.marks.is_empty() {
            let (up, down) = (other.up - y, other.down + y);
            self.up = if is_first { up } else { self.up.max(up) };
            self.down = if is_first { down } else { self.down.max(down) };
        }
        self.width = self.width.max(x + other.width);
        let marks = other.marks.into_iter();
        self.marks
            .extend(marks.map(|(left, top, color, mark)| (left + x, top + y, color, mark)));
    }

    /// Put another part behind this one.
    pub fn follow(&mut self, other: Shape) {
        let (lean, letter) = (other.lean, other.letter && self.marks.is_empty());
        let end = self.width;
        self.width += other.width;
        let width = self.width;
        self.add(end, 0., other);
        (self.width, self.lean, self.letter) = (width, lean, letter);
    }

    /// Move it up or down.
    pub fn moved(self, y: f32) -> Self {
        let mut shape = Self {
            lean: self.lean,
            ..Self::default()
        };
        shape.add(0., y, self);
        shape
    }

    pub fn bar(&mut self, (x, y): (f32, f32), (width, height): (f32, f32), color: Hsla) {
        self.marks.push((x, y, color, Mark::Bar { width, height }));
    }

    pub fn path(&mut self, steps: Vec<Step>, width: Option<f32>, color: Hsla) {
        self.marks
            .push((0., 0., color, Mark::Path { steps, width }));
    }

    /// Draw it with the start of its line of text at this place.
    pub fn paint(&self, at: Point<Pixels>, w: &mut Window, cx: &mut App) {
        let place = |x: f32, y: f32| at + point(px(x), px(y));
        let scale = w.scale_factor();
        // Thin lines look the same everywhere when they start at a pixel.
        let round = |value: Pixels| px((f32::from(value) * scale).round() / scale);
        for (x, y, color, mark) in &self.marks {
            match mark {
                Mark::Text(line) => {
                    let origin = place(*x, *y) - point(px(0.), line.ascent);
                    let height = line.ascent + line.descent;
                    let _ = line.paint(origin, height, TextAlign::Left, None, w, cx);
                }
                Mark::Bar { width, height } => {
                    let start = place(*x, *y);
                    let least = px(1. / scale);
                    let extent = size(round(px(*width)).max(least), round(px(*height)).max(least));
                    let area = Bounds::new(point(round(start.x), round(start.y)), extent);
                    w.paint_quad(fill(area, *color));
                }
                Mark::Path { steps, width } => {
                    let mut path = match width {
                        Some(width) => PathBuilder::stroke(px(width.max(1. / scale))),
                        None => PathBuilder::fill(),
                    };
                    let place = |left: f32, top: f32| place(x + left, y + top);
                    for step in steps {
                        match *step {
                            Step::To(x, y) => path.move_to(place(x, y)),
                            Step::Line(x, y) => path.line_to(place(x, y)),
                            Step::Curve([x, y, a, b, c, d]) => {
                                path.cubic_bezier_to(place(x, y), place(a, b), place(c, d))
                            }
                        }
                    }
                    if width.is_none() {
                        path.close();
                    }
                    if let Ok(path) = path.build() {
                        w.paint_path(path, *color);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(width: f32, up: f32, down: f32) -> Shape {
        let mut shape = Shape {
            width,
            up,
            down,
            ..Shape::default()
        };
        shape.bar((0., -up), (width, up + down), gpui::black());
        shape
    }

    #[test]
    fn parts_take_the_room_that_they_need() {
        let mut row = Shape::default();
        row.follow(part(4., 5., -2.));
        assert_eq!((row.width, row.up, row.down), (4., 5., -2.));
        row.follow(Shape::space(3.));
        assert_eq!((row.width, row.up, row.down), (7., 5., -2.));
        row.follow(part(2., 1., 3.));
        assert_eq!((row.width, row.up, row.down), (9., 5., 3.));
        assert_eq!(row.marks[1].0, 7.);
        let row = row.moved(2.);
        assert_eq!((row.width, row.up, row.down), (9., 3., 5.));
        assert_eq!(row.marks[0].1, -3.);
    }
}
