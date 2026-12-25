//! What lies over the text of a row and takes no room: frames, cursors, and
//! marks without characters. The text stays in one piece below them. In parts
//! its letters would move, as the width of each part is rounded.
use super::{extras::Frame, strips};
use gpui::{
    AnyElement, Bounds, Hsla, Pixels, TextLayout, canvas, fill, point, prelude::*, px, size,
};
use std::ops::Range;

/// A thin line in front of a letter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Bar {
    Mark(Hsla),
    Cursor(Hsla),
}

impl Bar {
    fn area(&self, x: Pixels, top: Pixels, tall: f32) -> Bounds<Pixels> {
        let (left, down, width) = match self {
            Self::Mark(_) => (-1., 2., 3.),
            Self::Cursor(_) => (0., 1., 2.),
        };
        let at = point(x + px(left), top + px(down));
        Bounds::new(at, size(px(width), px(tall - 2. * down)))
    }

    fn color(&self) -> Hsla {
        match self {
            Self::Mark(color) | Self::Cursor(color) => *color,
        }
    }
}

/// Paint them once the texts below have their places.
pub(super) fn layer(
    pieces: Vec<(usize, TextLayout)>,
    frames: Vec<(Range<usize>, Frame)>,
    bars: Vec<(usize, Bar)>,
    tall: f32,
) -> AnyElement {
    let paint = move |bounds: Bounds<Pixels>, (), w: &mut gpui::Window, _: &mut gpui::App| {
        // An empty line has no height of its own.
        let top = bounds.center().y - px(tall / 2.);
        let left = |at| strips::x_of(&pieces, at).unwrap_or(bounds.left());
        for (at, frame) in &frames {
            let right = strips::end_of(&pieces, at.end).unwrap_or(bounds.left());
            let start = point(left(at.start), top);
            let room = size(right - start.x, px(tall));
            w.paint_quad(frame.quad(Bounds::new(start, room)));
        }
        for (at, bar) in &bars {
            w.paint_quad(fill(bar.area(left(*at), top, tall), bar.color()));
        }
    };
    canvas(|_, _, _| (), paint)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_begins_at_its_letter_and_a_mark_is_between_two() {
        let black = gpui::black();
        let area = |bar: Bar| bar.area(px(10.), px(40.), 20.);
        let cursor = Bounds::new(point(px(10.), px(41.)), size(px(2.), px(18.)));
        assert_eq!(area(Bar::Cursor(black)), cursor);
        let mark = Bounds::new(point(px(9.), px(42.)), size(px(3.), px(16.)));
        assert_eq!(area(Bar::Mark(black)), mark);
    }
}
