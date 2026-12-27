//! Where the text of a comparison is in the window. Each row of the list notes
//! the text of its panes when it is placed, and the mouse finds it there.
use super::{
    Layout, State,
    inline::Lost,
    model::{Side, Source},
};
use crate::workbench::decorations::hints::Key;
use gpui::{Bounds, Pixels, Point, TextLayout, point, px, size};
use std::{ops::Range, sync::Arc};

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
    pub notes: Vec<Noted>,
}

/// A text or a picture between the pieces: the place of its letter, where it
/// is in the window, and which part of a hint it is.
pub(super) type Noted = (usize, Bounds<Pixels>, Option<Key>);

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
        x_of(&self.pieces, at)
    }

    /// The byte of the displayed line at a horizontal place.
    fn display(&self, x: Pixels) -> Option<usize> {
        let y = self.area.top() + self.area.size.height / 2.;
        let (start, layout) = (self.pieces.iter()).find(|(_, layout)| {
            let bounds = layout.bounds();
            bounds.left() <= x && x < bounds.right()
        })?;
        let is_last = self.pieces.last().is_some_and(|(last, _)| last == start);
        let index = match layout.index_for_position(point(x, y)) {
            Ok(index) => index,
            // Its width is rounded up, so the next one begins a bit later.
            Err(end) if !is_last => end,
            Err(_) => return None,
        };
        let at = (start + index).checked_sub(self.indent)?;
        Some(self.lost.split(self.part.start + at))
    }

    fn letter(&self, source: &Source, x: Pixels) -> Option<Range<usize>> {
        source.letter(self.line, self.display(x)?)
    }

    /// The letter that follows the text or picture there, in bytes of the line.
    fn note(&self, source: &Source, at: Point<Pixels>) -> Option<usize> {
        let mut notes = self.notes.iter();
        let (place, ..) = notes.find(|(_, area, _)| area.contains(&at))?;
        let place = self.part.start + place.saturating_sub(self.indent);
        let letter = source.letter(self.line, self.lost.split(place));
        Some(letter.map_or(source.shown_len(self.line), |letter| letter.start))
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

/// Where a letter begins, with the room of a note before it.
pub(super) fn x_of(pieces: &[(usize, TextLayout)], at: usize) -> Option<Pixels> {
    let (start, layout) = pieces.iter().rev().find(|(start, _)| *start <= at)?;
    Some(layout.position_for_index((at - start).min(layout.len()))?.x)
}

/// Where the letter before this place ends.
pub(super) fn end_of(pieces: &[(usize, TextLayout)], at: usize) -> Option<Pixels> {
    let (start, layout) = pieces.iter().rev().find(|(start, _)| *start < at)?;
    Some(layout.position_for_index((at - start).min(layout.len()))?.x)
}

impl State {
    pub(super) fn source(&self, side: Side) -> &Source {
        self.shared(side)
    }

    pub(super) fn shared(&self, side: Side) -> &Arc<Source> {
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

    /// The line and the byte of what extensions have put between the letters
    /// there.
    pub(super) fn note_at(&self, side: Side, at: Point<Pixels>) -> Option<(usize, usize)> {
        let strips = self.strips.borrow();
        let strip = strips.iter().find(|strip| strip.area.contains(&at))?;
        let byte = (strip.side == side).then(|| strip.note(self.source(side), at))?;
        Some((strip.line, byte?))
    }

    /// The part of a hint there.
    pub(super) fn hint_at(&self, side: Side, at: Point<Pixels>) -> Option<Key> {
        let strips = self.strips.borrow();
        let mut mine = strips.iter().filter(|strip| strip.side == side);
        let strip = mine.find(|strip| strip.area.contains(&at))?;
        let mut notes = strip.notes.iter();
        notes.find(|(_, area, _)| area.contains(&at))?.2
    }

    /// Where a line ends with everything in it, and its last row.
    pub(super) fn line_end(&self, side: Side, line: usize) -> Option<(Pixels, Bounds<Pixels>)> {
        let strips = self.strips.borrow();
        let source = self.source(side);
        let length = (line < source.len()).then(|| source.display_offset(line, usize::MAX))?;
        let mine = strips
            .iter()
            .filter(|strip| strip.side == side && strip.line == line);
        let mut last = mine.filter(|strip| strip.part.end >= strip.lost.joined(length));
        let strip = last.next()?;
        let pieces = strip
            .pieces
            .iter()
            .map(|(_, layout)| layout.bounds().right());
        let notes = strip.notes.iter().map(|(_, area, _)| area.right());
        Some((
            pieces.chain(notes).fold(strip.left, Pixels::max),
            strip.area,
        ))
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

/// The row that a pane is in, whatever its text needs.
pub(super) fn area(pane: Bounds<Pixels>, height: Pixels) -> Bounds<Pixels> {
    // Text without letters has no height of its own.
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

    #[test]
    fn the_mouse_finds_the_letter_after_a_text_that_was_put_there() {
        let source = Source::new("\tcall(a)\n".into());
        let place = |left: f32| Bounds::new(point(px(left), px(0.)), size(px(30.), px(20.)));
        let strip = |part: Range<usize>, indent, notes| Strip {
            side: Side::New,
            line: 0,
            part,
            lost: Lost::default(),
            indent,
            area: Bounds::new(point(px(0.), px(0.)), size(px(400.), px(20.))),
            left: px(0.),
            pieces: vec![],
            notes,
        };
        let at = |strip: &Strip, x: f32| strip.note(&source, point(px(x), px(5.)));
        // The tab is four columns wide, and the letter there is the bracket.
        let whole = strip(
            0..11,
            0,
            vec![
                (8, place(100.), None),
                (11, place(200.), None),
                (11, place(300.), Some((1, 0, 0))),
            ],
        );
        assert_eq!(at(&whole, 110.), Some(5));
        assert_eq!(at(&whole, 210.), Some(8));
        assert_eq!(at(&whole, 150.), None);
        assert_eq!(at(&whole, 310.), Some(8));
        // The second row of a wrapped line has blanks before it.
        let second = strip(8..11, 4, vec![(5, place(60.), None)]);
        assert_eq!(at(&second, 70.), Some(6));
    }

    #[test]
    fn tabs_end_at_the_same_columns_as_in_an_editor() {
        let source = Source::new("ab\tc\t\té\td\n".into());
        let shown = |line: &str| line.replace('.', " ");
        assert_eq!(source.display(0, false), shown("ab..c.......é...d"));
        source.set_tab(2);
        assert_eq!(source.display(0, false), shown("ab..c...é.d"));
        source.set_tab(8);
        assert_eq!(
            source.display(0, false),
            shown("ab......c...............é.......d")
        );
        for tab in [1, 2, 3, 4, 8, 12, 32] {
            source.set_tab(tab);
            let text = source.display(0, false);
            assert!(text.chars().count() <= source.columns(), "{tab}");
            assert_eq!(source.display_offset(0, usize::MAX), text.len());
            for (byte, letter) in source.line(0).0.char_indices() {
                let range = byte..byte + letter.len_utf8();
                let (from, to) = (
                    source.display_offset(0, byte),
                    source.display_offset(0, range.end),
                );
                assert_eq!(source.letter(0, from), Some(range.clone()), "{tab}");
                assert_eq!(source.letter(0, to - 1), Some(range), "{tab}");
            }
            assert_eq!(source.letter(0, text.len()), None);
        }
    }
}
