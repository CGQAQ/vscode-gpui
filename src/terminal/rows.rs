//! Draws the rows of a terminal. Every letter stays in its cell, whatever the
//! width of its font.
use super::{buffer::Line, contrast, cursor::Shape, glyphs, *};
use gpui::{Hsla, SharedString, TextAlign, TextRun, UnderlineStyle, fill, outline, point};

/// What is drawn besides the text and its colors.
pub(super) struct Paint {
    pub colors: Colors,
    pub focused: bool,
    pub cursor: Option<(Position, Shape)>,
    pub link: Option<Range<Position>>,
    /// Text that programs made links.
    pub anchors: Vec<Range<Position>>,
    pub picked: buffer::Picked,
    pub pictures: pictures::Gallery,
}

/// Letters without a gap, so that a font can join them.
struct Word {
    col: u16,
    letters: u16,
    text: String,
    runs: Vec<TextRun>,
    wide: bool,
}

#[derive(Default)]
struct Row {
    fills: Vec<(Range<u16>, u32)>,
    words: Vec<Word>,
    /// Parts of pictures, each beginning with the tile of its first cell.
    pictures: Vec<(Range<u16>, pictures::Tile)>,
    drawn: Vec<(Range<u16>, char, Hsla)>,
    underlines: Vec<(Range<u16>, Hsla)>,
    dashes: Vec<(Range<u16>, Hsla)>,
    /// The cell after its last letter.
    end: u16,
}

pub(super) struct Rows {
    look: Look,
    rows: Vec<Row>,
    /// Its cells, shape and color.
    cursor: Option<(Position, u16, Shape, u32)>,
    pictures: pictures::Gallery,
}

impl Terminal {
    /// One row can have text that the program hasn't printed yet.
    pub(super) fn rows(
        &self,
        screen: &Screen,
        paint: &Paint,
        guessed: Option<&(u16, Screen)>,
    ) -> Rows {
        let cursor = paint.cursor.and_then(|(at, shape)| {
            let wide = screen.cell(at.0, at.1).is_some_and(vt100::Cell::is_wide);
            let drawn = !matches!(shape, Shape::Block | Shape::Hidden);
            drawn.then_some((at, 1 + u16::from(wide), shape, paint.colors.cursor.1))
        });
        Rows {
            look: self.look.clone(),
            rows: (0..screen.size().0)
                .map(|row| {
                    let guessed = guessed.filter(|(at, _)| *at == row);
                    let screen = guessed.map_or(screen, |(_, screen)| screen);
                    self.row(screen, row, paint)
                })
                .collect(),
            cursor,
            pictures: paint.pictures.clone(),
        }
    }

    /// Rows that can be out of view.
    pub(super) fn lines(&self, buffer: &mut Buffer, lines: Range<Line>, paint: &Paint) -> Rows {
        let read = |line| buffer.row(line, |screen, row| self.row(screen, row, paint));
        Rows {
            look: self.look.clone(),
            rows: lines.map(read).collect(),
            cursor: None,
            pictures: paint.pictures.clone(),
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
            let tile = pictures::Tile::of(cell);
            if let Some(tile) = tile
                && block != Some((row, col))
            {
                goes_on = false;
                match out.pictures.last_mut() {
                    Some((range, first)) if range.end == col && first.leads_to(tile, range) => {
                        range.end = col + 1;
                    }
                    _ => out.pictures.push((col..col + 1, tile)),
                }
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
            let on = |span: &Range<Position>| span.contains(&(row, col));
            let underline = cell.underline() || paint.link.as_ref().is_some_and(on);
            let dashes = !underline && paint.anchors.iter().any(on);
            let text = cell.contents();
            let blank = matches!(text, "" | " ") || tile.is_some();
            if blank && !underline && !dashes {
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
            let lines = match (underline, dashes) {
                (true, _) => Some(&mut out.underlines),
                (_, true) => Some(&mut out.dashes),
                _ => None,
            };
            if let Some(lines) = lines {
                match lines.last_mut() {
                    Some((range, last)) if range.end == col && *last == color => range.end = end,
                    _ => lines.push((col..end, color)),
                }
            }
            if blank {
                goes_on = false;
                continue;
            }
            out.end = end;
            let mut letters = text.chars();
            if self.look.draws
                && let (Some(ch), None) = (letters.next(), letters.next())
                && glyphs::draws(ch)
            {
                out.drawn.push((col..end, ch, color));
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
                    wide,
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

/// Whether a letter becomes smaller when it is too big for its cell. Emoji and
/// icons of fonts are meant to be big.
fn shrinks(text: &str) -> bool {
    text.chars().next().is_some_and(|ch| {
        ch > '\u{ff}'
            && !matches!(ch,
                '\u{2600}'..='\u{27bf}' | '\u{e000}'..='\u{f8ff}' | '\u{fe00}'..='\u{fe0f}'
                | '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f300}'..='\u{1f5ff}' | '\u{1f600}'..='\u{1f64f}'
                | '\u{1f680}'..='\u{1f6ff}' | '\u{1f900}'..='\u{1f9ff}')
    })
}

impl Rows {
    /// Tell that the last row goes on.
    pub fn more(&mut self, cols: u16, color: u32) {
        let Some(row) = self.rows.last_mut().filter(|row| row.end + 1 < cols) else {
            return;
        };
        let text = "…".to_owned();
        let run = TextRun {
            len: text.len(),
            font: self.look.font.clone(),
            color: rgb(color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        row.words.push(Word {
            col: row.end + 1,
            letters: 1,
            text,
            runs: vec![run],
            wide: false,
        });
    }

    /// Letters that would cover the next cells, each with its place and how
    /// much smaller it gets. Nothing if all of them fit.
    fn shrink(&self, word: &Word, line: &gpui::ShapedLine) -> Option<Vec<(Range<usize>, f32)>> {
        let cell = f32::from(self.look.cell.width);
        if !self.look.shrinks || word.wide || line.width <= px((cell * 1.5).ceil()) {
            return None;
        }
        let mut starts: Vec<_> = word.text.char_indices().map(|(at, _)| at).collect();
        // A cell can have a letter with accents of their own.
        if starts.len() != usize::from(word.letters) {
            if word.letters > 1 {
                return None;
            }
            starts.truncate(1);
        }
        let ends = starts.iter().skip(1).copied().chain([word.text.len()]);
        let places: Vec<_> = starts.iter().copied().zip(ends).collect();
        let scale = |(start, end): (usize, usize)| {
            let width = f32::from(line.x_for_index(end) - line.x_for_index(start));
            let big = width > (cell * 1.5).ceil() && shrinks(&word.text[start..end]);
            (start..end, if big { cell / width } else { 1. })
        };
        let letters: Vec<_> = places.into_iter().map(scale).collect();
        letters
            .iter()
            .any(|(_, scale)| *scale < 1.)
            .then_some(letters)
    }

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
        for (ix, row) in self.rows.iter().enumerate() {
            for (cols, tile) in &row.pictures {
                if let Some(shown) = self.pictures.get(&tile.number) {
                    let seen = area(ix, cols.clone());
                    let (across, down) = (f32::from(tile.col), f32::from(tile.row));
                    let hidden = point(cell.width * across, cell.height * down);
                    let (wide, high) = shown.cells;
                    let whole = Size::new(cell.width * wide, cell.height * high);
                    let whole = Bounds::new(seen.origin - hidden, whole);
                    let (corners, image) = (Default::default(), shown.image.clone());
                    let _ = window.paint_image(seen, whole, corners, image, 0, false);
                }
            }
            for (cols, ch, color) in &row.drawn {
                glyphs::paint(*ch, area(ix, cols.clone()), *color, window);
            }
            for word in &row.words {
                let width = cell.width * f32::from(word.letters);
                let text = SharedString::from(&word.text);
                let system = window.text_system().clone();
                let shape =
                    |cell| system.shape_line(text.clone(), self.look.size, &word.runs, cell);
                let mut line = shape(None);
                let at = corner(ix, word.col) + point((self.look.spacing / 2.).floor(), px(0.));
                if let Some(letters) = self.shrink(word, &line) {
                    self.paint_letters(word, letters, at, window, cx);
                    continue;
                }
                if word.letters > 1 && (line.width - width).abs() > px(0.5) {
                    line = shape(Some(cell.width));
                }
                let _ = line.paint(at, cell.height, TextAlign::Left, None, window, cx);
            }
            for (cols, color) in &row.underlines {
                let at = corner(ix, cols.start) + point(px(0.), self.look.underline);
                let style = UnderlineStyle {
                    thickness: px(1.),
                    color: Some(*color),
                    wavy: false,
                };
                window.paint_underline(at, corner(ix, cols.end).x - at.x, &style);
            }
            for (cols, color) in &row.dashes {
                let mut at = corner(ix, cols.start) + point(px(0.), self.look.underline);
                let end = corner(ix, cols.end).x;
                while at.x < end {
                    let dash = Size::new(px(3.).min(end - at.x), px(1.));
                    window.paint_quad(fill(Bounds::new(at, dash), *color));
                    at.x += px(5.);
                }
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

    /// Each letter in its own cell, some of them smaller.
    fn paint_letters(
        &self,
        word: &Word,
        letters: Vec<(Range<usize>, f32)>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let cell = self.look.cell;
        let run_at = |index: usize| {
            let mut end = 0;
            word.runs.iter().find(|run| {
                end += run.len;
                index < end
            })
        };
        for (ix, (place, scale)) in letters.into_iter().enumerate() {
            let Some(run) = run_at(place.start) else {
                continue;
            };
            let text = SharedString::from(&word.text[place]);
            let run = TextRun {
                len: text.len(),
                ..run.clone()
            };
            let system = window.text_system().clone();
            let line = system.shape_line(text, self.look.size * scale, &[run], None);
            // On the same line as the others.
            let down = (line.ascent - line.descent) * (1. / scale - 1.) / 2.;
            let at = at + point(cell.width * ix as f32, down);
            let _ = line.paint(at, cell.height, TextAlign::Left, None, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_letters_shrink_but_no_icons() {
        for text in ["Ⅷ", "漢", "→"] {
            assert!(shrinks(text), "{text}");
        }
        for text in ["", "W", "Æ", "☃", "\u{f015}", "😀", "🚀"] {
            assert!(!shrinks(text), "{text}");
        }
    }
}
