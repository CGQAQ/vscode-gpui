//! A size that someone chose, or one with room for the longest line. The rows
//! can be larger than their place then, and move behind it.
use super::*;
use gpui::{Along as _, Axis, size};
use gpui_kit::base::{Scrollbar, ScrollbarHandle};
use std::{cell::Cell, rc::Rc};

/// A digit too many must not take all memory.
const MOST: u16 = 1000;
/// The height of the bar below the rows.
const BAR: f32 = 10.;

#[derive(Default)]
pub(super) struct Fixed {
    cols: Option<u16>,
    rows: Option<u16>,
    /// How much is out of view at the left and at the top.
    hidden: Rc<Cell<Point<Pixels>>>,
    /// Where the cursor was when the view followed it.
    cursor: Position,
    /// Someone typed since the view moved to a side.
    typed: bool,
    /// The room there was the last time.
    pub(super) room: (u16, u16),
    /// An extension wants no more rows and columns than these.
    most: Option<(u16, u16)>,
}

/// What someone typed as a number of rows or columns. Nothing means as many
/// as there is room for.
pub fn count(text: &str) -> Result<Option<u16>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    let number = text.parse::<u64>().ok().filter(|_| digits);
    match number {
        Some(0) | None => Err("Enter a number or leave empty size automatically"),
        Some(number) => Ok(Some(number.clamp(2, MOST.into()) as u16)),
    }
}

/// How much to hide so that a part from `start` to `end` is in view.
fn reveal(hidden: f32, room: f32, start: f32, end: f32) -> f32 {
    if start < hidden {
        start
    } else if end > hidden + room {
        end - room
    } else {
        hidden
    }
}

/// How much is hidden after a wheel turned, and what it has left to turn.
fn slide(hidden: f32, most: f32, by: f32) -> (f32, f32) {
    let now = (hidden - by).clamp(0., most.max(0.));
    (now, by - (hidden - now))
}

impl Terminal {
    /// The rows can be larger than their place.
    fn is_fixed(&self) -> bool {
        self.fixed.cols.is_some() || self.fixed.rows.is_some()
    }

    pub fn fixed_size(&self) -> (Option<u16>, Option<u16>) {
        (self.fixed.cols, self.fixed.rows)
    }

    pub fn fix_columns(&mut self, cols: Option<u16>, cx: &mut Context<Self>) {
        self.fixed.cols = cols;
        self.fixed.hidden.set(Default::default());
        cx.notify();
    }

    pub fn fix_rows(&mut self, rows: Option<u16>, cx: &mut Context<Self>) {
        self.fixed.rows = rows;
        self.fixed.cursor = Default::default();
        cx.notify();
    }

    /// Make room for the longest line in view, or go back to the place.
    pub fn toggle_content_width(&mut self, cx: &mut Context<Self>) {
        if self.is_fixed() {
            self.fix_rows(None, cx);
            return self.fix_columns(None, cx);
        }
        let mut buffer = self.buffer();
        let cols = buffer.screen().size().1;
        let longest = buffer.longest().min(MOST.into()) as u16;
        drop(buffer);
        if longest > cols {
            self.fix_columns(Some(longest), cx);
        }
    }

    /// How many rows and columns there is room for.
    pub(super) fn room(&self) -> (u16, u16) {
        let fits = |axis| (self.place.size.along(axis) / self.look.cell.along(axis)) as u16;
        (fits(Axis::Vertical).max(2), fits(Axis::Horizontal).max(2))
    }

    pub fn limit_size(&mut self, most: Option<(u16, u16)>, cx: &mut Context<Self>) {
        self.fixed.most = most.map(|(rows, cols)| (rows.max(2), cols.max(2)));
        cx.notify();
    }

    pub(super) fn size(&self) -> PtySize {
        let (mut rows, mut cols) = self.room();
        if let Some(most) = self.fixed.most {
            (rows, cols) = (rows.min(most.0), cols.min(most.1));
        }
        PtySize {
            rows: self.fixed.rows.unwrap_or(rows),
            cols: self.fixed.cols.unwrap_or(cols),
            pixel_width: f32::from(self.look.cell.width).round() as u16,
            pixel_height: f32::from(self.look.cell.height) as u16,
        }
    }

    /// All rows, those out of view too.
    fn whole(&self) -> Size<Pixels> {
        let (now, cell) = (self.size(), self.look.cell);
        size(
            cell.width * f32::from(now.cols),
            cell.height * f32::from(now.rows),
        )
    }

    /// Where the first row begins, which can be before its place.
    pub(super) fn lay_out(&self) -> Bounds<Pixels> {
        if !self.is_fixed() {
            return self.place;
        }
        let (whole, room) = (self.whole(), self.place.size);
        let hidden = self.fixed.hidden.get();
        let hidden = gpui::point(
            hidden
                .x
                .clamp(px(0.), (whole.width - room.width).max(px(0.))),
            hidden
                .y
                .clamp(px(0.), (whole.height - room.height).max(px(0.))),
        );
        self.fixed.hidden.set(hidden);
        Bounds::new(self.place.origin - hidden, whole)
    }

    pub(super) fn typed_here(&mut self) {
        self.fixed.typed = true;
    }

    /// Keep the cursor in view when it moves. To a side only after someone
    /// typed, because output moves it back and forth.
    pub(super) fn follow_cursor(&mut self) {
        if !self.is_fixed() {
            return;
        }
        let buffer = self.buffer();
        let (at, scrolled) = (
            buffer.screen().cursor_position(),
            buffer.screen().scrollback() > 0,
        );
        drop(buffer);
        if scrolled || std::mem::replace(&mut self.fixed.cursor, at) == at {
            return;
        }
        let (cell, room) = (self.look.cell, self.place.size);
        let mut hidden = self.fixed.hidden.get();
        let show = |hidden: Pixels, room: Pixels, cell: Pixels, at: u16| {
            let start = f32::from(cell) * f32::from(at);
            let end = start + f32::from(cell);
            px(reveal(hidden.into(), room.into(), start, end))
        };
        hidden.y = show(hidden.y, room.height, cell.height, at.0);
        if self.fixed.typed {
            let near = cell.width * f32::from(at.1 + 1) <= room.width;
            hidden.x = match near {
                true => px(0.),
                false => show(hidden.x, room.width, cell.width, at.1),
            };
        }
        self.fixed.hidden.set(hidden);
    }

    /// Move the rows behind their place, before older ones come into view.
    /// Gives what is left of the way.
    pub(super) fn slide(&mut self, by: Point<Pixels>) -> Point<Pixels> {
        if !self.is_fixed() {
            return by;
        }
        let (whole, room) = (self.whole(), self.place.size);
        let mut hidden = self.fixed.hidden.get();
        let mut rest = by;
        if by.x != px(0.) {
            let most = whole.width - room.width;
            let (now, left) = slide(hidden.x.into(), most.into(), by.x.into());
            (hidden.x, rest.x) = (px(now), px(left));
            self.fixed.typed = false;
        }
        // Down goes to the newest output first.
        let scrolled = self.buffer().screen().scrollback() > 0;
        if by.y > px(0.) || by.y < px(0.) && !scrolled {
            let most = whole.height - room.height;
            let (now, left) = slide(hidden.y.into(), most.into(), by.y.into());
            (hidden.y, rest.y) = (px(now), px(left));
        }
        self.fixed.hidden.set(hidden);
        rest
    }

    fn is_wide(&self) -> bool {
        self.is_fixed() && self.whole().width > self.place.size.width
    }

    /// The bar must not cover the last row.
    pub(super) fn room_below(&self) -> f32 {
        if self.is_wide() { BAR + 2. } else { 5. }
    }

    /// Below the rows if some columns are out of view.
    pub(super) fn sideways_bar(&self, cx: &App) -> Option<gpui::Div> {
        self.is_wide().then(|| {
            let handle = Sideways {
                hidden: self.fixed.hidden.clone(),
                place: self.place,
                width: self.whole().width,
            };
            let bar = Scrollbar::horizontal(&handle).id("terminal-scroll-sideways");
            let place = div().absolute().left_0().bottom_0().h(px(BAR));
            place
                .right(px(ruler::WIDTH))
                .child(ruler::styled(bar, px(BAR), cx))
        })
    }
}

/// Moves the columns.
#[derive(Clone)]
struct Sideways {
    hidden: Rc<Cell<Point<Pixels>>>,
    place: Bounds<Pixels>,
    width: Pixels,
}

impl ScrollbarHandle for Sideways {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.place
    }

    fn offset(&self) -> Point<Pixels> {
        gpui::point(-self.hidden.get().x, px(0.))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let mut hidden = self.hidden.get();
        hidden.x = -offset.x;
        self.hidden.set(hidden);
    }

    fn content_size(&self) -> Size<Pixels> {
        size(self.width, self.place.size.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_numbers_or_nothing() {
        assert_eq!(count(" "), Ok(None));
        assert_eq!(count("132"), Ok(Some(132)));
        assert_eq!(count(" 1 "), Ok(Some(2)));
        assert_eq!(count("99999999999"), Ok(Some(1000)));
        for text in ["0", "-4", "+4", "8x", "99999999999999999999999"] {
            assert!(count(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_view_moves_no_more_than_needed() {
        assert_eq!(reveal(50., 100., 60., 70.), 50.);
        assert_eq!(reveal(50., 100., 20., 30.), 20.);
        assert_eq!(reveal(50., 100., 160., 170.), 70.);
    }

    #[test]
    fn a_wheel_turns_until_the_edge_and_keeps_the_rest() {
        assert_eq!(slide(30., 100., 20.), (10., 0.));
        assert_eq!(slide(30., 100., 50.), (0., 20.));
        assert_eq!(slide(90., 100., -30.), (100., -20.));
        assert_eq!(slide(0., -10., -30.), (0., -30.));
    }
}
