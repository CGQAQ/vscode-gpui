//! Draws the rows of a terminal. Every letter stays in its cell, whatever the
//! width of its font.
use super::{contrast, cursor::Shape, *};
use gpui::{Hsla, SharedString, TextAlign, TextRun, UnderlineStyle, fill, outline, point};

/// What is drawn besides the text and its colors.
pub(super) struct Paint<'a> {
    pub colors: Colors,
    pub focused: bool,
    pub cursor: Option<(Position, Shape)>,
    pub link: Option<&'a std::ops::RangeInclusive<Position>>,
    pub picked: buffer::Picked,
}

/// Letters without a gap, so that a font can join them.
struct Word {
    col: u16,
    letters: u16,
    text: String,
    runs: Vec<TextRun>,
}

#[derive(Default)]
struct Row {
    fills: Vec<(Range<u16>, u32)>,
    words: Vec<Word>,
    underlines: Vec<(Range<u16>, Hsla)>,
}

pub(super) struct Rows {
    look: Look,
    rows: Vec<Row>,
    /// Its cells, shape and color.
    cursor: Option<(Position, u16, Shape, u32)>,
}

impl Terminal {
    pub(super) fn rows(&self, screen: &Screen, paint: &Paint) -> Rows {
        let cursor = paint.cursor.and_then(|(at, shape)| {
            let wide = screen.cell(at.0, at.1).is_some_and(vt100::Cell::is_wide);
            let drawn = !matches!(shape, Shape::Block | Shape::Hidden);
            drawn.then_some((at, 1 + u16::from(wide), shape, paint.colors.cursor.1))
        });
        Rows {
            look: self.look.clone(),
            rows: (0..screen.size().0)
                .map(|row| self.row(screen, row, paint))
                .collect(),
            cursor,
        }
    }

    fn row(&self, screen: &Screen, row: u16, paint: &Paint) -> Row {
        let colors = &paint.colors;
        let block = paint.cursor.filter(|(_, shape)| *shape == Shape::Block);
        let block = block.map(|(at, _)| at);
        let mut out = Row::default();
        let mut goes_on = false;
        // Neighbors have the same colors most of the time.
        let mut known = ((0, 0, false), 0);
        for col in 0..screen.size().1 {
            let Some(cell) = screen.cell(row, col) else {
                break;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let mut fg = colors.resolve(cell.fgcolor(), colors.fg, self.bright_bold && cell.bold());
            let mut bg = colors.resolve(cell.bgcolor(), colors.bg, false);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            let under_cursor = block == Some((row, col));
            if under_cursor {
                (fg, bg) = colors.cursor;
            } else if paint.picked.contains(row, col) {
                (fg, bg) = colors.selection(fg, bg, paint.focused);
            } else if let Some(current) = self
                .find
                .as_ref()
                .and_then(|f| f.highlight(screen, row, col))
            {
                (fg, bg) = colors.highlight(fg, bg, current);
            }
            let wide = cell.is_wide();
            let end = col + 1 + u16::from(wide);
            if bg != colors.bg {
                match out.fills.last_mut() {
                    Some((range, color)) if range.end == col && *color == bg => range.end = end,
                    _ => out.fills.push((col..end, bg)),
                }
            }
            let linked = paint.link.is_some_and(|span| span.contains(&(row, col)));
            let underline = cell.underline() || linked;
            let text = cell.contents();
            let blank = matches!(text, "" | " ");
            if blank && !underline {
                goes_on = false;
                continue;
            }
            let shape = text.chars().next().is_some_and(contrast::is_shape);
            if self.look.contrast > 1. && !under_cursor && !shape {
                let pair = (fg, bg, cell.dim());
                if known.0 != pair || known.1 == 0 {
                    let least = self.look.contrast / if cell.dim() { 2. } else { 1. };
                    // The first byte is free, and tells that this is known.
                    known = (pair, contrast::readable(fg, bg, least) | 0xff00_0000);
                }
                fg = known.1 & 0xff_ffff;
            }
            let mut color = Hsla::from(rgb(fg));
            if cell.dim() {
                color.fade_out(0.45);
            }
            if underline {
                match out.underlines.last_mut() {
                    Some((range, last)) if range.end == col && *last == color => range.end = end,
                    _ => out.underlines.push((col..end, color)),
                }
            }
            if blank {
                goes_on = false;
                continue;
            }
            let mut font = self.look.font.clone();
            if cell.bold() {
                font.weight = self.look.bold;
            }
            if cell.italic() {
                font.style = FontStyle::Italic;
            }
            let run = TextRun {
                len: text.len(),
                font,
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            if !goes_on || wide {
                out.words.push(Word {
                    col,
                    letters: 0,
                    text: String::new(),
                    runs: vec![],
                });
            }
            // Letters with space between them can't be joined.
            goes_on = !wide && self.look.spacing == px(0.);
            if let Some(word) = out.words.last_mut() {
                word.add(text, run);
            }
        }
        out
    }
}

impl Word {
    fn add(&mut self, text: &str, run: TextRun) {
        self.text.push_str(text);
        self.letters += 1;
        match self.runs.last_mut() {
            Some(last) if last.color == run.color && last.font == run.font => last.len += run.len,
            _ => self.runs.push(run),
        }
    }
}

impl Rows {
    pub fn paint(self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let cell = self.look.cell;
        let corner = |row: usize, col: u16| {
            origin + point(cell.width * f32::from(col), cell.height * row as f32)
        };
        let area = |row, cols: Range<u16>| {
            Bounds::from_corners(corner(row, cols.start), corner(row + 1, cols.end))
        };
        for (ix, row) in self.rows.iter().enumerate() {
            for (cols, color) in &row.fills {
                window.paint_quad(fill(area(ix, cols.clone()), rgb(*color)));
            }
        }
        for (ix, row) in self.rows.into_iter().enumerate() {
            for word in row.words {
                let width = cell.width * f32::from(word.letters);
                let text = SharedString::from(word.text);
                let system = window.text_system().clone();
                let shape =
                    |cell| system.shape_line(text.clone(), self.look.size, &word.runs, cell);
                let mut line = shape(None);
                if word.letters > 1 && (line.width - width).abs() > px(0.5) {
                    line = shape(Some(cell.width));
                }
                let at = corner(ix, word.col) + point((self.look.spacing / 2.).floor(), px(0.));
                let _ = line.paint(at, cell.height, TextAlign::Left, None, window, cx);
            }
            for (cols, color) in row.underlines {
                let at = corner(ix, cols.start) + point(px(0.), self.look.underline);
                let style = UnderlineStyle {
                    thickness: px(1.),
                    color: Some(color),
                    wavy: false,
                };
                window.paint_underline(at, corner(ix, cols.end).x - at.x, &style);
            }
        }
        if let Some(((row, col), cells, shape, color)) = self.cursor {
            let mut area = area(usize::from(row), col..col + cells);
            let color = rgb(color);
            match shape {
                Shape::Outline => {
                    return window.paint_quad(outline(area, color, Default::default()));
                }
                Shape::Line => area.size.width = px(self.look.cursor.width),
                _ => {
                    area.origin.y += area.size.height - px(1.);
                    area.size.height = px(1.);
                }
            }
            window.paint_quad(fill(area, color));
        }
    }
}
