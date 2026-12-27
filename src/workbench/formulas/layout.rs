//! Where the parts of a formula stand, after the rules of TeX.
use super::{
    shape::{Mark, Shape, Step},
    strokes,
    tree::{Line, Node, Rule, color},
};
use gpui::{Font, FontStyle, FontWeight, Hsla, SharedString, TextRun, Window, px};

/// The fonts for formulas, for the words in them and for code.
#[derive(Clone, PartialEq)]
pub(super) struct Fonts {
    pub math: Font,
    pub words: Font,
    pub plain: Font,
    pub code: Font,
}

/// How the part that comes next looks.
#[derive(Clone, Copy)]
struct Look {
    em: f32,
    style: u8,
    color: Hsla,
    /// The height of the brackets around it.
    around: Option<f32>,
}

impl Look {
    fn size(&self) -> f32 {
        self.em * [1., 1., 0.7, 0.5][self.style.min(3) as usize]
    }

    fn with(self, style: u8) -> Self {
        Self { style, ..self }
    }

    fn small(self) -> Self {
        self.with(if self.style < 2 { 2 } else { 3 })
    }
}

/// A formula with the numbers of its lines, which stand at the edge.
#[derive(Default)]
pub(super) struct Drawing {
    pub body: Shape,
    pub tags: Vec<(f32, Shape)>,
}

impl Drawing {
    /// How far everything goes above and below the line of text.
    pub fn extent(&self) -> (f32, f32) {
        let start = (self.body.up, self.body.down);
        self.tags.iter().fold(start, |(up, down), (y, tag)| {
            (up.max(tag.up - y), down.max(tag.down + y))
        })
    }

    pub fn tag_width(&self) -> f32 {
        self.tags
            .iter()
            .fold(0., |width, (_, tag)| tag.width.max(width))
    }
}

struct Desk<'a> {
    w: &'a Window,
    fonts: &'a Fonts,
    tags: Vec<(f32, Shape)>,
}

/// Lay out a formula in text of this size.
pub(super) fn draw(
    node: &Node,
    em: f32,
    display: bool,
    color: Hsla,
    fonts: &Fonts,
    w: &Window,
) -> Drawing {
    let mut desk = Desk {
        w,
        fonts,
        tags: vec![],
    };
    let look = Look {
        em,
        style: if display { 0 } else { 1 },
        color,
        around: None,
    };
    let body = desk.node(node, look);
    Drawing {
        body,
        tags: desk.tags,
    }
}

/// A guess for fonts that don't say how high a letter is.
fn guess(letter: char) -> (f32, f32) {
    match letter {
        '˙' | '¨' | 'ˆ' | '˜' | 'ˇ' | '˘' | '´' | 'ˋ' | '˚' => (0.7, -0.55),
        'g' | 'j' | 'p' | 'q' | 'y' | '𝑔' | '𝑗' | '𝑝' | '𝑞' | '𝑦' => (0.45, 0.2),
        'a' | 'c' | 'e' | 'm'..='o' | 'r' | 's' | 'u'..='x' | 'z' => (0.45, 0.),
        '𝑎' | '𝑐' | '𝑒' | '𝑚'..='𝑜' | '𝑟' | '𝑠' | '𝑢'..='𝑥' | '𝑧' => {
            (0.45, 0.)
        }
        '=' | '−' | '+' | '<' | '>' | '→' | '←' | '×' | '⋅' => (0.55, 0.05),
        '(' | ')' | '[' | ']' | '{' | '}' | '|' | '∫' => (0.75, 0.25),
        _ => (0.7, 0.02),
    }
}

/// The part of a size that a large sign has in a line of its own.
fn grown(sign: &str) -> f32 {
    match sign {
        "∫" | "∬" | "∭" | "∮" | "∯" | "∰" => 1.75,
        _ => 1.4,
    }
}

impl Desk<'_> {
    /// The middle of brackets, fractions and large signs above the text.
    fn axis(&self, size: f32) -> f32 {
        self.extent('−', &self.fonts.math, size)
            .map_or(0.27 * size, |(up, down)| (up - down) / 2.)
    }

    /// How far a letter goes up and down.
    fn extent(&self, letter: char, font: &Font, size: f32) -> Option<(f32, f32)> {
        let system = self.w.text_system();
        let id = system.resolve_font(font);
        let bounds = system.typographic_bounds(id, px(size), letter).ok()?;
        let (low, high) = (f32::from(bounds.origin.y), f32::from(bounds.size.height));
        // On Linux all of them have the height of a line.
        let is_real = high > 0. && !(cfg!(target_os = "linux") && low == 0. && high > 0.9 * size);
        is_real.then_some((low + high, -low))
    }

    fn glyphs(&self, text: &str, font: &Font, size: f32, color: Hsla) -> Shape {
        let text: SharedString = text.replace(['\r', '\n'], " ").into();
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let system = self.w.text_system();
        let line = system.shape_line(text.clone(), px(size), &[run], None);
        let mut shape = Shape::space(line.width.into());
        let mut extent: Option<(f32, f32)> = None;
        for letter in text.chars().filter(|letter| !letter.is_whitespace()) {
            let (up, down) = self.extent(letter, font, size).unwrap_or_else(|| {
                let (up, down) = guess(letter);
                (up * size, down * size)
            });
            let (high, low) = extent.unwrap_or((up, down));
            extent = Some((high.max(up), low.max(down)));
        }
        (shape.up, shape.down) = extent.unwrap_or_default();
        if let Some(last) = text.chars().last()
            && let id = system.resolve_font(font)
            && let Ok(bounds) = system.typographic_bounds(id, px(size), last)
            && let Ok(advance) = system.advance(id, px(size), last)
        {
            let end = bounds.origin.x + bounds.size.width - advance.width;
            shape.lean = f32::from(end).clamp(0., 0.4 * size);
        }
        shape.letter = text.chars().count() == 1;
        shape
            .marks
            .push((0., 0., color, Mark::Text(Box::new(line))));
        shape
    }

    /// A bracket that is at least so high. Small ones come from the font.
    fn bracket(&self, sign: &str, height: f32, look: Look) -> Shape {
        if sign.is_empty() {
            return Shape::space(0.12 * look.size());
        }
        let size = look.size();
        let axis = self.axis(size);
        let glyph = self.glyphs(sign, &self.fonts.math, size, look.color);
        if glyph.height() >= height * 0.92 {
            return glyph;
        }
        strokes::bracket(sign, height, axis, size, look.color).unwrap_or(glyph)
    }

    /// Everything in a row. A sign that grows takes the height around it.
    fn row<'n>(&mut self, items: impl IntoIterator<Item = &'n Node>, look: Look) -> Shape {
        let mut row = Shape::default();
        for item in items {
            let next = self.node(item, look);
            row.follow(next);
        }
        row
    }

    fn sign(&mut self, text: &str, look: Look) -> Shape {
        self.glyphs(text, &self.fonts.math, look.size(), look.color)
    }

    fn node(&mut self, node: &Node, look: Look) -> Shape {
        let size = look.size();
        match node {
            Node::Row { items } => self.row(items, look),
            Node::Sign {
                text, large: true, ..
            } => {
                let scale = if look.style == 0 { grown(text) } else { 1. };
                let sign = self.glyphs(text, &self.fonts.math, size * scale, look.color);
                let middle = (sign.up - sign.down) / 2.;
                sign.moved(middle - self.axis(size))
            }
            Node::Sign {
                text,
                size: Some(height),
                ..
            } => self.bracket(text, height * size, look),
            Node::Sign {
                text, grows: true, ..
            } => self.bracket(text, look.around.unwrap_or(size), look),
            Node::Sign { text, .. } => self.sign(text, look),
            Node::Text { text, font } => {
                let (words, plain) = (&self.fonts.words, &self.fonts.plain);
                let font = match font.as_deref() {
                    Some("bf") => Font {
                        weight: FontWeight::BOLD,
                        ..words.clone()
                    },
                    Some("it") => Font {
                        style: FontStyle::Italic,
                        ..words.clone()
                    },
                    Some("sf") => plain.clone(),
                    Some("tt") => self.fonts.code.clone(),
                    _ => words.clone(),
                };
                self.glyphs(text, &font, size, look.color)
            }
            Node::Space { width } => Shape::space(width * size),
            Node::Rule { width, height } => {
                let (width, height) = (width * size, height * size);
                let mut shape = Shape::space(width);
                shape.up = height;
                shape.bar((0., -height), (width, height), look.color);
                shape
            }
            Node::Frac { .. } => self.fraction(node, look),
            Node::Root { body, degree } => {
                let body = self.node(body, look);
                let bar = 0.05 * size;
                let room = if look.style == 0 { 0.16 } else { 0.09 } * size;
                let up = body.up.max(0.45 * size) + room + bar;
                let down = body.down.max(0.) + 0.04 * size;
                let mut root = strokes::root(body.width + 0.06 * size, up, down, size, look.color);
                let start = root.width - body.width - 0.03 * size;
                let width = root.width;
                root.add(start, 0., body);
                root.width = width;
                let Some(degree) = degree else {
                    return root;
                };
                let degree = self.node(degree, look.with(3));
                let mut shape = Shape::default();
                let left = (degree.width - 0.3 * size).max(0.);
                let rise = 0.55 * (up + down) - down;
                let rise = rise.max(0.3 * size) + degree.down.max(0.);
                shape.add(left, 0., root);
                shape.add(0.03 * size, -rise, degree);
                shape
            }
            Node::Script {
                base,
                sub,
                sup,
                stacked,
            } => {
                let base = self.node(base, look);
                let small = look.small();
                let mut part =
                    |part: &Option<Box<Node>>| part.as_ref().map(|part| self.node(part, small));
                let (sub, sup) = (part(sub), part(sup));
                match stacked {
                    true => limits(base, sub, sup, size),
                    false => scripts(base, sub, sup, look),
                }
            }
            Node::Accent {
                base,
                mark,
                grows,
                below,
            } => self.accent((base, mark), (*grows, *below), look),
            Node::Arrow { mark, above, below } => {
                let small = look.small();
                let above = self.node(above, small);
                let below = below.as_ref().map(|below| self.node(below, small));
                let widest = below.as_ref().map_or(0., |below| below.width);
                let width = (above.width.max(widest) + 0.8 * size).max(1.5 * size);
                let axis = self.axis(size);
                let mut shape = strokes::arrow(mark, width, -axis, size, look.color);
                let (up, down) = (shape.up - 0.06 * size, shape.down);
                shape.add(
                    (width - above.width) / 2.,
                    -(up + above.down.max(0.)),
                    above,
                );
                if let Some(below) = below {
                    let y = down + below.up;
                    shape.add((width - below.width) / 2., y, below);
                }
                shape
            }
            Node::Fence { left, right, body } => {
                let axis = self.axis(size);
                let needed = |shape: &Shape| {
                    let half = (shape.up - axis).max(shape.down + axis);
                    (2. * half * 0.95).max(2. * half - 0.35 * size)
                };
                let kept = self.tags.len();
                let mut inner = self.node(
                    body,
                    Look {
                        around: None,
                        ..look
                    },
                );
                let height = needed(&inner);
                if grows(body) {
                    self.tags.truncate(kept);
                    let look = Look {
                        around: Some(height),
                        ..look
                    };
                    inner = self.node(body, look);
                }
                let mut shape = self.bracket(left, height, look);
                shape.follow(inner);
                shape.follow(self.bracket(right, height, look));
                shape.letter = false;
                shape
            }
            Node::Class { body } => self.node(body, look),
            Node::Style { style, scale, body } => {
                let mut look = look.with(style.unwrap_or(look.style));
                look.em *= scale.unwrap_or(1.);
                self.node(body, look)
            }
            Node::Color { .. } => self.colored(node, look),
            Node::Box { kind, body } => {
                let body = self.node(body, look);
                boxed(kind, body, size, look.color)
            }
            Node::Raise { height, body } => {
                let body = self.node(body, look);
                body.moved(-height * size)
            }
            Node::Phantom {
                body,
                flat,
                narrow,
                shown,
                side,
            } => {
                let mut body = self.node(body, look);
                if !shown {
                    body.marks.clear();
                }
                if *flat {
                    (body.up, body.down) = (0., 0.);
                }
                if *narrow {
                    let left = match &**side {
                        "l" => -body.width,
                        "c" => -body.width / 2.,
                        _ => 0.,
                    };
                    for (x, ..) in &mut body.marks {
                        *x += left;
                    }
                    body.width = 0.;
                }
                body
            }
            Node::Table {
                kind,
                align,
                rows,
                bars,
                lines,
                style,
            } => self.table(
                (kind, align),
                rows,
                (bars, lines),
                look.with(look.style.max(*style)),
            ),
            Node::Tagged { body, tag } => {
                let body = self.node(body, look);
                let tag = self.node(tag, look.with(1));
                self.tags.push((0., tag));
                body
            }
        }
    }

    fn fraction(&mut self, node: &Node, look: Look) -> Shape {
        let Node::Frac {
            top,
            bottom,
            style,
            bar,
            left,
            right,
        } = node
        else {
            return Shape::default();
        };
        // A small fraction doesn't grow, unless somebody says so.
        let own = look.with(*style);
        let size = own.size();
        let inner = match own.style {
            0 => own.with(1),
            _ => own.small(),
        };
        let (top, bottom) = (self.node(top, inner), self.node(bottom, inner));
        let axis = self.axis(size);
        let has_line = *bar != Some(0.);
        let bar = bar.unwrap_or(0.05) * size;
        let is_large = own.style == 0;
        let room = match (has_line, is_large) {
            (true, true) => 0.13,
            (true, false) => 0.07,
            (false, _) => 0.14,
        } * size;
        let rise = if is_large { 0.66 } else { 0.4 } * size;
        let drop = if is_large { 0.66 } else { 0.35 } * size;
        let rise = rise.max(axis + bar / 2. + room + top.down.max(0.));
        let drop = drop.max(bottom.up + room + bar / 2. - axis);
        let side = 0.1 * size;
        let wide = top.width.max(bottom.width);
        let width = wide + 2. * side;
        let mut shape = Shape::space(width);
        if has_line {
            shape.bar(
                (side / 2., -axis - bar / 2.),
                (width - side, bar),
                look.color,
            );
        }
        let (x, below) = ((width - top.width) / 2., (width - bottom.width) / 2.);
        shape.add(x, -rise, top);
        shape.add(below, drop, bottom);
        if left.is_empty() && right.is_empty() {
            return shape;
        }
        let height = 2. * (shape.up - axis).max(shape.down + axis);
        let mut all = self.bracket(left, height, own);
        all.follow(shape);
        all.follow(self.bracket(right, height, own));
        all
    }

    fn accent(
        &mut self,
        (base, mark): (&Node, &str),
        (grows, below): (bool, bool),
        look: Look,
    ) -> Shape {
        let size = look.size();
        let base = self.node(base, look);
        let (width, up, down) = (base.width, base.up.max(0.), base.down.max(0.));
        let (lean, letter) = (base.lean, base.letter);
        let mut shape = Shape::default();
        shape.add(0., 0., base);
        let bar = 0.05 * size;
        let color = look.color;
        let mut line = |y: f32| {
            let mut line = Shape::space(width);
            line.up = bar;
            line.bar((0., -bar), (width, bar), color);
            shape.add(0., y, line);
        };
        match (mark, below) {
            ("_", _) => {
                line(down + 0.16 * size);
                shape.down += 0.06 * size;
            }
            ("¯", false) if grows => {
                line(-up - 0.12 * size);
                shape.up += 0.06 * size;
            }
            _ if grows => {
                let side = if below { 1. } else { -1. };
                let edge = if below { down } else { -up } + side * 0.1 * size;
                let wide = width.max(0.5 * size);
                let part = strokes::along(mark, wide, side, size, color).unwrap_or_else(|| {
                    let arrow = strokes::arrow(mark, wide, 0., size * 0.8, color);
                    let y = if below { arrow.up } else { -arrow.down };
                    arrow.moved(y - side * 0.05 * size)
                });
                shape.add((width - wide) / 2., edge, part);
                shape.width = width;
            }
            _ => {
                let part = match mark {
                    "→" => {
                        let arrow = strokes::arrow("→", 0.5 * size, 0., size * 0.75, color);
                        arrow.moved(-0.12 * size)
                    }
                    _ => {
                        let mark = match mark {
                            "^" => "ˆ",
                            "~" => "˜",
                            "`" => "ˋ",
                            "⃛" => "˙˙˙",
                            "⃜" => "˙˙˙˙",
                            mark => mark,
                        };
                        let part = self.glyphs(mark, &self.fonts.math, size, color);
                        // Its lowest point is what stands above the letter.
                        let low = part.down;
                        part.moved(-low)
                    }
                };
                // The top of a leaning letter is further on the right.
                let middle = (width + if letter { lean.max(0.06 * size) } else { 0. }) / 2.;
                let x = middle - part.width / 2.;
                shape.add(x, -(up + 0.07 * size), part);
                shape.width = width;
            }
        }
        (shape.lean, shape.letter) = (lean, letter);
        shape
    }

    fn colored(&mut self, node: &Node, look: Look) -> Shape {
        let Node::Color {
            color: front,
            back,
            border,
            body,
        } = node
        else {
            return Shape::default();
        };
        let own = |text: &Option<String>| text.as_deref().and_then(color);
        let look = Look {
            color: own(front).unwrap_or(look.color),
            ..look
        };
        let body = self.node(body, look);
        if back.is_none() && border.is_none() {
            return body;
        }
        let pad = 0.25 * look.size();
        let (width, height) = (body.width + 2. * pad, body.height() + 2. * pad);
        let mut shape = Shape::space(width);
        (shape.up, shape.down) = (body.up + pad, body.down + pad);
        let top = -shape.up;
        if let Some(back) = own(back) {
            shape.bar((0., top), (width, height), back);
        }
        shape.add(pad, 0., body);
        if let Some(border) = own(border) {
            frame(&mut shape, (width, height), 0.04 * look.size(), border);
        }
        shape
    }

    fn table(
        &mut self,
        (kind, align): (&str, &str),
        rows: &[Line],
        (bars, lines): (&[Rule], &[Rule]),
        look: Look,
    ) -> Shape {
        let size = look.size();
        let align: Vec<char> = align.chars().collect();
        let aligned = kind == "aligned";
        let is_small = kind == "small";
        // How high each row is at least, and the room between columns.
        let (up, down, between) = match kind {
            "cases" => (1.0, 0.44, 1.),
            "small" => (0.7, 0.2, 0.5),
            _ => (0.84, 0.36, 1.),
        };
        let more = if aligned || kind == "gathered" {
            0.3
        } else {
            0.
        } * size;
        let cells: Vec<Vec<Shape>> = rows
            .iter()
            .map(|row| row.cells.iter().map(|cell| self.node(cell, look)).collect())
            .collect();
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<f32> = (0..columns)
            .map(|ix| {
                let cells = cells.iter().filter_map(|row| row.get(ix));
                cells.fold(0., |width: f32, cell| width.max(cell.width))
            })
            .collect();
        // The edges have room only beside a line.
        let edge = if bars.is_empty() {
            0.
        } else {
            between * size / 2.
        };
        let room = |ix: usize| match ix {
            0 => edge,
            _ if aligned && ix % 2 == 1 => 0.,
            _ if aligned => 2. * size,
            _ => between * size,
        };
        let mut starts = vec![];
        let mut width = 0.;
        for (ix, wide) in widths.iter().enumerate() {
            width += room(ix);
            starts.push(width);
            width += wide;
        }
        width += edge;
        let mut baselines = vec![];
        let mut edges = vec![0.];
        let mut y = 0.;
        for (row, line) in cells.iter().zip(rows) {
            let high = row.iter().fold(up * size, |up, cell| up.max(cell.up));
            let low = row
                .iter()
                .fold(down * size, |down, cell| down.max(cell.down));
            // A row with a high part doesn't touch the one before it.
            let extra = if high > up * size && !is_small {
                0.1 * size
            } else {
                0.
            };
            y += extra + high;
            baselines.push(y);
            y += low + more + line.gap * size;
            edges.push(y);
        }
        let height = y - more;
        if let Some(last) = edges.last_mut() {
            *last = height;
        }
        let top = -(height / 2.) - self.axis(size);
        let mut shape = Shape::space(width);
        (shape.up, shape.down) = (-top, height + top);
        let mut line = |at: (f32, f32), long: f32, is_flat: bool, dashed: bool| {
            let bar = 0.04 * size;
            let step = if dashed { 0.3 * size } else { long };
            let mut from = 0.;
            while from < long {
                let part = (long - from).min(if dashed { step / 2. } else { step });
                let (at, extent) = match is_flat {
                    true => ((at.0 + from, at.1 - bar / 2.), (part, bar)),
                    false => ((at.0 - bar / 2., at.1 + from), (bar, part)),
                };
                shape.bar(at, extent, look.color);
                from += step.max(1.);
            }
        };
        for rule in lines {
            let y = edges.get(rule.at).copied().unwrap_or(height);
            line((0., top + y), width, true, rule.dashed);
        }
        for rule in bars {
            let x = match (starts.get(rule.at), rule.at) {
                (_, 0) => 0.,
                (Some(start), _) => start - between * size / 2.,
                (None, _) => width,
            };
            line((x, top), height, false, rule.dashed);
        }
        for (row, y) in cells.into_iter().zip(&baselines) {
            for (ix, cell) in row.into_iter().enumerate() {
                let side = match aligned {
                    true => align.get(ix % align.len().max(1)),
                    false => align.get(ix.min(align.len().saturating_sub(1))),
                };
                let free = widths[ix] - cell.width;
                let x = match side {
                    Some('l') => 0.,
                    Some('r') => free,
                    _ => free / 2.,
                };
                shape.add(starts[ix] + x, top + y, cell);
            }
        }
        shape.width = width;
        for (row, y) in rows.iter().zip(&baselines) {
            if let Some(tag) = &row.tag {
                let look = Look { style: 1, ..look };
                let tag = self.node(tag, look);
                self.tags.push((top + y, tag));
            }
        }
        shape
    }
}

/// Whether a sign between these brackets grows with them.
fn grows(body: &Node) -> bool {
    match body {
        Node::Row { items } => items.iter().any(grows),
        Node::Sign { grows, .. } => *grows,
        Node::Style { body, .. } | Node::Color { body, .. } => grows(body),
        _ => false,
    }
}

/// Small parts above and below.
fn limits(base: Shape, sub: Option<Shape>, sup: Option<Shape>, size: f32) -> Shape {
    let widths = [&sub, &sup].into_iter().flatten().map(|part| part.width);
    let width = widths.fold(base.width, f32::max);
    let (up, down) = (base.up, base.down);
    // The end of an integral is on the right of its start.
    let lean = base.lean / 2.;
    let mut shape = Shape::default();
    shape.add((width - base.width) / 2., 0., base);
    if let Some(sup) = sup {
        let y = -(up + 0.17 * size + sup.down.max(0.));
        shape.add((width - sup.width) / 2. + lean, y, sup);
    }
    if let Some(sub) = sub {
        let y = down.max(0.) + (0.17 * size).max(0.5 * size - sub.up) + sub.up;
        shape.add((width - sub.width) / 2. - lean, y, sub);
    }
    shape.width = width;
    shape
}

/// Small parts on the right.
fn scripts(base: Shape, sub: Option<Shape>, sup: Option<Shape>, look: Look) -> Shape {
    let size = look.size();
    let small = look.small().size();
    let (up, down, lean, width) = (base.up, base.down, base.lean, base.width);
    let letter = base.letter && up < size;
    let least = if look.style == 0 { 0.41 } else { 0.36 } * size;
    let mut rise = if letter { 0. } else { up - 0.39 * small };
    let mut drop = if letter { 0. } else { down + 0.05 * small };
    if let Some(sup) = &sup {
        rise = rise.max(least).max(sup.down + 0.11 * size);
    }
    if let Some(sub) = &sub {
        let least = if sup.is_some() { 0.25 } else { 0.15 };
        drop = drop.max(least * size).max(sub.up - 0.34 * size);
    }
    if let (Some(sup), Some(sub)) = (&sup, &sub) {
        // They have some room between them.
        let between = rise - sup.down - (sub.up - drop);
        drop += (0.16 * size - between).max(0.);
    }
    let mut shape = Shape::default();
    shape.add(0., 0., base);
    let end = 0.05 * size;
    let mut last = width;
    if let Some(sup) = sup {
        last = last.max(width + lean + sup.width);
        shape.add(width + lean, -rise, sup);
    }
    if let Some(sub) = sub {
        last = last.max(width + sub.width);
        shape.add(width, drop, sub);
    }
    shape.width = last + end;
    shape
}

fn frame(shape: &mut Shape, (width, height): (f32, f32), bar: f32, color: Hsla) {
    let top = -shape.up;
    shape.bar((0., top), (width, bar), color);
    shape.bar((0., top + height - bar), (width, bar), color);
    shape.bar((0., top), (bar, height), color);
    shape.bar((width - bar, top), (bar, height), color);
}

fn boxed(kind: &str, body: Shape, size: f32, color: Hsla) -> Shape {
    let (width, up, down) = (body.width, body.up, body.down);
    let bar = 0.05 * size;
    if kind == "frame" {
        let pad = 0.3 * size;
        let extent = (width + 2. * pad, up + down + 2. * pad);
        let mut shape = Shape::space(extent.0);
        (shape.up, shape.down) = (up + pad, down + pad);
        shape.add(pad, 0., body);
        frame(&mut shape, extent, bar, color);
        return shape;
    }
    let mut shape = Shape::default();
    shape.add(0., 0., body);
    let mut line = |from: (f32, f32), to: (f32, f32)| {
        let steps = vec![Step::To(from.0, from.1), Step::Line(to.0, to.1)];
        shape.path(steps, Some(bar), color);
    };
    if matches!(kind, "cancel" | "xcancel") {
        line((0., down), (width, -up));
    }
    if matches!(kind, "bcancel" | "xcancel") {
        line((0., -up), (width, down));
    }
    if kind == "sout" {
        let y = -0.22 * size;
        line((0., y), (width, y));
    }
    shape
}
