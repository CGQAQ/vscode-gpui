//! Where the list of results shows letters, so that marks there have hovers.
use super::*;
use crate::workbench::hovers::surface::{Scrolled, Surface};
use gpui::{Bounds, Pixels, Point, TextLayout, point, px};
use std::{cell::RefCell, rc::Rc};

/// The rows with marks that are on the screen.
pub(in crate::workbench) type Strips = Rc<RefCell<Vec<Strip>>>;

/// The text of a row.
pub(in crate::workbench) struct Strip {
    pub area: Bounds<Pixels>,
    pub pieces: Vec<(usize, TextLayout)>,
    /// The letters of the whole text that it has, and where they begin in it.
    pub shown: (Range<usize>, usize),
}

impl Strip {
    /// The byte of the whole text at one of the row.
    fn outer(&self, at: usize) -> Option<usize> {
        let (range, start) = &self.shown;
        let at = range.start + at.checked_sub(*start)?;
        (at < range.end).then_some(at)
    }

    fn inner(&self, at: usize) -> Option<usize> {
        let (range, start) = &self.shown;
        (range.start..=range.end)
            .contains(&at)
            .then(|| at - range.start + start)
    }
}

/// The results of a Search Editor in place of an editor.
pub(in crate::workbench) struct Rows<'a> {
    pub strips: &'a RefCell<Vec<Strip>>,
    pub area: Bounds<Pixels>,
    pub scrolled: Pixels,
}

impl Surface for Rows<'_> {
    fn letter(&self, text: &Rope, at: Point<Pixels>) -> Option<Range<usize>> {
        let strips = self.strips.borrow();
        let strip = strips.iter().find(|strip| strip.area.contains(&at))?;
        let (start, layout) = strip.pieces.iter().find(|(_, layout)| {
            let bounds = layout.bounds();
            bounds.left() <= at.x && at.x < bounds.right()
        })?;
        let middle = point(at.x, strip.area.center().y);
        let start = strip.outer(start + layout.index_for_position(middle).ok()?)?;
        let letter = text.slice(start..text.len()).chars().next()?;
        Some(start..start + letter.len_utf8())
    }

    fn place(&self, _: &Rope, offset: usize) -> Option<Point<Pixels>> {
        let strips = self.strips.borrow();
        strips.iter().find_map(|strip| {
            let at = strip.inner(offset)?;
            let mut pieces = strip.pieces.iter().rev();
            let (start, layout) = pieces.find(|(start, _)| *start <= at)?;
            let place = layout.position_for_index((at - start).min(layout.len()))?;
            Some(point(place.x, strip.area.top()))
        })
    }

    fn area(&self) -> Bounds<Pixels> {
        self.area
    }

    fn line_height(&self) -> Pixels {
        px(search_editor::LINE)
    }

    fn scrolled(&self) -> Scrolled {
        (0, point(px(0.), self.scrolled))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_can_have_a_part_of_a_line() {
        let strip = Strip {
            area: Default::default(),
            pieces: vec![],
            shown: (105..110, 3),
        };
        assert_eq!(
            [2, 3, 7, 8].map(|at| strip.outer(at)),
            [None, Some(105), Some(109), None]
        );
        assert_eq!(
            [104, 105, 110, 111].map(|at| strip.inner(at)),
            [None, Some(3), Some(8), None]
        );
    }
}
