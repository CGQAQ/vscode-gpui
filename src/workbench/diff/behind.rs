//! What is selected or found in the texts that are only to be read. It is
//! behind their lines, as in an editor.
use super::{colors::line_range, line::near, strips::Strip, *};
use crate::workbench::{
    coverage::{Part, Place, tint},
    view::selection_layer::{Colors, Look, Piece, paint_pieces},
};
use gpui::{App, Bounds, ContentMask, Window, canvas, point};
use gpui_kit::component::input::Rope;

/// The parts of the rows on the screen that a range covers. A line break in it
/// is as wide as `space`.
fn pieces(
    strips: &[&Strip],
    (text, source): (&Rope, &Source),
    range: &Range<usize>,
    space: Pixels,
) -> Vec<Piece> {
    let piece = |strip: &&Strip| {
        let line = line_range(text, strip.line)?;
        if range.start > line.end || range.end < line.start {
            return None;
        }
        let shown = |at: usize| {
            let at = at.clamp(line.start, line.end) - line.start;
            let at = source.display_offset(strip.line, at);
            strip.lost.joined(at)
        };
        let is_last = shown(line.end) <= strip.part.end;
        let breaks = is_last && range.end > line.end && space > px(0.);
        let start = shown(range.start).max(strip.part.start);
        let end = shown(range.end).min(strip.part.end);
        if start >= end && !breaks {
            return None;
        }
        let x = |at: usize| {
            let at = at - strip.part.start + strip.indent;
            strips::x_of(&strip.pieces, at).unwrap_or(strip.left)
        };
        let left = x(start.min(end));
        // A hint behind the last letter is not a part of it.
        let last = end - strip.part.start + strip.indent;
        let right = match strips::end_of(&strip.pieces, last) {
            Some(right) if start < end && !breaks => right,
            _ => x(end) + if breaks { space } else { px(0.) },
        };
        let corners = (
            point(left, strip.area.top()),
            point(right, strip.area.bottom()),
        );
        Some(Piece::new(Bounds::from_corners(corners.0, corners.1)))
    };
    strips.iter().filter_map(piece).collect()
}

impl Paint {
    /// Place this in front of the lines.
    pub(super) fn behind(self: &Rc<Self>) -> impl IntoElement + use<> {
        let paint = self.clone();
        canvas(
            |_, _, _| (),
            move |area, _, w, cx| {
                for side in Side::BOTH {
                    paint.paint_side(side, area, w, cx);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn paint_side(&self, side: Side, area: Bounds<Pixels>, w: &mut Window, cx: &App) {
        let marks = &self.marks[side.index()];
        let covered = self.covered.hits[side.index()].as_ref();
        let covered = covered.filter(|_| self.covered.inline);
        if marks.is_plain() && covered.is_none() {
            return;
        }
        let strips = self.state.strips.borrow();
        let strips = Vec::from_iter(strips.iter().filter(|strip| strip.side == side));
        let (Some(first), Some(last)) = (strips.first(), strips.last()) else {
            return;
        };
        let lines = [first, last].map(|strip| line_range(&marks.text, strip.line));
        let [Some(from), Some(to)] = lines else {
            return;
        };
        let shown = from.start..to.end;
        let focused = marks.focused && self.cursor.is_some();
        let (colors, rounded) = Colors::new(focused, marks.rounded, cx);
        let text = (&marks.text, self.state.source(side));
        let space = self.state.letters().width(' ', w);
        let view = Bounds::from_corners(
            point(first.area.left(), area.top()),
            point(first.area.right(), area.bottom()),
        );
        w.with_content_mask(Some(ContentMask { bounds: view }), |w| {
            for (range, ran) in covered.iter().flat_map(|hits| hits.near(&shown)) {
                let part = if *ran { Part::Covered } else { Part::Missing };
                let pieces = pieces(&strips, text, range, px(0.));
                let look = Look::Plain(tint(cx, part, Place::Text));
                paint_pieces(pieces, look, space, w);
            }
            let mut draw = |range: &Range<usize>, look: Look| {
                let pieces = pieces(&strips, text, range, space);
                paint_pieces(pieces, look, space, w);
            };
            let touches = |at: &Range<usize>| at.end >= shown.start && at.start <= shown.end;
            for (range, color) in marks.symbols.iter().filter(|(at, _)| touches(at)) {
                draw(range, Look::Plain(*color));
            }
            for range in near(&marks.same, &shown) {
                draw(range, colors.echo);
            }
            for range in near(&marks.found, &shown) {
                draw(
                    range,
                    match marks.current.as_ref() == Some(range) {
                        true => colors.current,
                        false => colors.found,
                    },
                );
            }
            if let Some(range) = &marks.hovered {
                draw(range, Look::Plain(colors.hover));
            }
            // Several cursors can select parts in any order.
            for range in marks.selected.iter().filter(|at| touches(at)) {
                draw(range, colors.selected(rounded));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    /// Lines without letters, which all begin at the left edge.
    fn strips(source: &Source, count: usize) -> Vec<Strip> {
        let strip = |line: usize| Strip {
            side: Side::Old,
            line,
            part: 0..source.display(line, false).len(),
            lost: Default::default(),
            indent: 0,
            area: Bounds::new(
                point(px(10.), px(20. * line as f32)),
                size(px(100.), px(20.)),
            ),
            left: px(10.),
            pieces: Vec::new(),
            notes: Vec::new(),
        };
        (0..count).map(strip).collect()
    }

    #[test]
    fn a_selection_covers_line_breaks_but_not_the_line_that_it_ends_at() {
        let source = Source::new("one\n\nthree\nfour".into());
        let text = Rope::from("one\n\nthree\nfour");
        let strips = strips(&source, 4);
        let strips = Vec::from_iter(&strips);
        let rows = |range| -> Vec<_> {
            let found = pieces(&strips, (&text, &source), &range, px(8.)).into_iter();
            let bounds = found.map(|piece| piece.bounds());
            bounds
                .map(|at| {
                    (
                        f32::from(at.top()) as usize / 20,
                        f32::from(at.size.width) as usize,
                    )
                })
                .collect()
        };
        assert_eq!(rows(1..5), [(0, 8), (1, 8)]);
        assert_eq!(rows(0..3), [(0, 0)]);
        assert_eq!(rows(5..11), [(2, 8)]);
        // Nothing breaks after the last line.
        assert_eq!(rows(11..15), [(3, 0)]);
        assert_eq!(rows(3..3), []);
    }
}
