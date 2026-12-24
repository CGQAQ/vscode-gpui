//! Where the text of a comparison is in the window. Each row of the list notes
//! the text of its panes when it is placed, and the mouse finds it there.
use super::{
    LINE, Layout, State,
    inline::Lost,
    model::{Side, Source},
};
use gpui::{Bounds, Pixels, Point, TextLayout, point, px, size};
use std::ops::Range;

/// The text of a pane in one row.
pub(super) struct Strip {
    pub side: Side,
    pub line: usize,
    /// The part of the displayed line that is in this row.
    pub part: Range<usize>,
    /// What else that line has from the other text.
    pub lost: Lost,
    /// Blanks before the later parts of a wrapped line.
    pub indent: usize,
    /// Where the text is visible, and where it begins.
    pub area: Bounds<Pixels>,
    pub left: Pixels,
    pub pieces: Vec<(usize, TextLayout)>,
}

/// The place under the mouse, in bytes of its line.
#[derive(Debug)]
pub(super) struct Hit {
    pub side: Side,
    pub line: usize,
    pub letter: Option<Range<usize>>,
    /// The nearest place for a cursor.
    pub cursor: usize,
}

impl Strip {
    /// The horizontal place of a byte of the displayed line.
    fn x(&self, display: usize) -> Option<Pixels> {
        self.at(self.lost.joined(display))
    }

    /// The same for the line with its lost texts.
    fn at(&self, joined: usize) -> Option<Pixels> {
        let at = joined.checked_sub(self.part.start)? + self.indent;
        let (start, layout) = self.pieces.iter().rev().find(|(start, _)| *start <= at)?;
        Some(layout.position_for_index((at - start).min(layout.len()))?.x)
    }

    /// The byte of the displayed line at a horizontal place.
    fn display(&self, x: Pixels) -> Option<usize> {
        let y = self.area.top() + self.area.size.height / 2.;
        let (start, layout) = (self.pieces.iter()).find(|(_, layout)| {
            let bounds = layout.bounds();
            bounds.left() <= x && x < bounds.right()
        })?;
        let index = layout.index_for_position(point(x, y)).ok()?;
        let at = (start + index).checked_sub(self.indent)?;
        Some(self.lost.split(self.part.start + at))
    }

    fn letter(&self, source: &Source, x: Pixels) -> Option<Range<usize>> {
        source.letter(self.line, self.display(x)?)
    }

    /// The place for a cursor that is nearest to this one, in bytes of the
    /// line.
    pub fn cursor(&self, source: &Source, x: Pixels) -> usize {
        let line = self.line;
        let Some(letter) = self.letter(source, x) else {
            let display = match x < self.left {
                true => self.part.start,
                false => self.part.end,
            };
            let letter = source.letter(line, self.lost.split(display));
            return letter.map_or(source.shown_len(line), |letter| letter.start);
        };
        let [start, end] = [letter.start, letter.end].map(|byte| source.display_offset(line, byte));
        // A lost text can be between a letter and the next one.
        let right = self.lost.joined(start) + end - start;
        let is_second = match (self.x(start), self.at(right)) {
            (Some(start), Some(end)) if start < end => x > (start + end) / 2.,
            _ => false,
        };
        if is_second { letter.end } else { letter.start }
    }

    fn holds(&self, display: usize, is_last: bool) -> bool {
        let at = self.lost.joined(display);
        self.part.contains(&at) || is_last && at == self.part.end
    }
}

impl State {
    pub(super) fn source(&self, side: Side) -> &Source {
        match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        }
    }

    pub(super) fn hit(&self, at: Point<Pixels>) -> Option<Hit> {
        let strips = self.strips.borrow();
        let strip = strips.iter().find(|strip| strip.area.contains(&at))?;
        let source = self.source(strip.side);
        Some(Hit {
            side: strip.side,
            line: strip.line,
            letter: strip.letter(source, at.x),
            cursor: strip.cursor(source, at.x),
        })
    }

    /// The upper left corner of a letter, by the bytes of its line.
    pub(super) fn place(&self, side: Side, line: usize, byte: usize) -> Option<Point<Pixels>> {
        let strips = self.strips.borrow();
        let source = self.source(side);
        let display = (line < source.len()).then(|| source.display_offset(line, byte))?;
        let mut mine = (strips.iter()).filter(|strip| strip.side == side && strip.line == line);
        let strip = mine
            .clone()
            .find(|strip| strip.holds(display, false))
            .or_else(|| mine.find(|strip| strip.holds(display, true)))?;
        let x = strip.x(display).unwrap_or(strip.left);
        Some(point(x, strip.area.top()))
    }

    /// The side at a place of a comparison with two columns.
    pub(super) fn half(&self, at: Point<Pixels>) -> Option<Side> {
        let middle = self.origin.get().x + self.middle();
        let side = if at.x < middle { Side::Old } else { Side::New };
        (self.layout() == Layout::Split).then_some(side)
    }

    /// The part of the window that shows a side.
    pub(super) fn area(&self, side: Side) -> Bounds<Pixels> {
        let mut area = Bounds::new(self.origin.get(), size(self.width.get(), self.height.get()));
        if self.layout() == Layout::Split {
            let middle = self.middle();
            if side == Side::Old {
                area.size.width = middle;
            } else {
                area.origin.x += middle + px(1.);
                area.size.width -= middle + px(1.);
            }
        }
        area
    }
}

impl Source {
    /// The letter that has this byte of the displayed line.
    fn letter(&self, line: usize, display: usize) -> Option<Range<usize>> {
        if line >= self.len() {
            return None;
        }
        let text = &self.line(line).0[..self.shown_len(line)];
        let mut at = 0;
        text.char_indices().find_map(|(start, c)| {
            at += if c == '\t' { 4 } else { c.len_utf8() };
            (display < at).then(|| start..start + c.len_utf8())
        })
    }
}

/// The row that a pane is in, whatever its text needs.
pub(super) fn area(pane: Bounds<Pixels>) -> Bounds<Pixels> {
    // Text without letters has no height of its own.
    let height = px(LINE);
    let top = pane.top() + (pane.size.height - height) / 2.;
    Bounds::new(point(pane.left(), top), size(pane.size.width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_found_through_tabs_and_wide_characters() {
        let source = Source::new("\ta🦀b\r\n\n".into());
        let letter = |display| source.letter(0, display);
        assert_eq!(letter(0), Some(0..1));
        assert_eq!(letter(3), Some(0..1));
        assert_eq!(letter(4), Some(1..2));
        assert_eq!(letter(7), Some(2..6));
        assert_eq!(letter(9), Some(6..7));
        // The note about a missing line end is not text.
        assert_eq!(letter(10), None);
        assert_eq!(source.letter(1, 0), None);
        assert_eq!(source.letter(2, 0), None);
    }
}
