//! Where the list and the panel with details go. Both can reach over the
//! edges of the editor, but not of the window.

const VERTICAL: f32 = 22.;
const HORIZONTAL: f32 = 14.;
const BORDER: f32 = 1.;
const LEAST_WIDTH: f32 = 220.;
/// Rows of a list that nobody resized.
const ROWS: f32 = 12.;
const WIDTH: f32 = 430.;
pub const PANEL_WIDTH: f32 = 330.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// An edge of the list or the panel that follows the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub panel: bool,
    /// Which way makes it larger: 1 is right or down, -1 left or up.
    pub way: (f32, f32),
    pub from: (f32, f32),
    pub start: (f32, f32),
    pub least: (f32, f32),
    pub most: (f32, f32),
    pub size: (f32, f32),
    /// The list stays on this side of the cursor.
    pub above: bool,
}

impl Drag {
    pub fn follow(&mut self, to: (f32, f32)) {
        let along = |way: f32, by: f32, start: f32, least: f32, most: f32| {
            if way == 0. {
                start
            } else {
                (start + way * by).min(most).max(least)
            }
        };
        let (way, from, start) = (self.way, self.from, self.start);
        self.size = (
            along(way.0, to.0 - from.0, start.0, self.least.0, self.most.0),
            along(way.1, to.1 - from.1, start.1, self.least.1, self.most.1),
        );
    }

    /// The size to keep. A side that hardly moved stays as it was.
    pub fn end(&self, kept: Option<(f32, f32)>, normal: (f32, f32), row: f32) -> (f32, f32) {
        let kept = kept.unwrap_or(normal);
        let threshold = (row / 2.).round();
        let side = |now: f32, start: f32, kept: f32| {
            if (now - start).abs() > threshold {
                now
            } else {
                kept
            }
        };
        (
            side(self.size.0, self.start.0, kept.0),
            side(self.size.1, self.start.1, kept.1),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct List {
    pub window: (f32, f32),
    /// Left, top and bottom of the cursor.
    pub caret: (f32, f32, f32),
    pub rows: usize,
    pub row: f32,
    pub status: bool,
    /// Only a short text such as "No suggestions."
    pub message: bool,
    /// What somebody chose by dragging an edge.
    pub size: Option<(f32, f32)>,
    /// Used instead of the normal width without such a choice.
    pub width: Option<f32>,
    /// Stay above or below while somebody drags an edge.
    pub side: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub frame: Frame,
    /// In front of the line with the cursor instead of behind it.
    pub above: bool,
    pub least: (f32, f32),
    pub most: (f32, f32),
}

impl List {
    pub fn normal(row: f32, status: bool) -> (f32, f32) {
        (WIDTH, row * (ROWS + f32::from(u8::from(status))))
    }

    pub fn place(&self) -> Placed {
        let (window_width, window_height) = self.window;
        let (left, top, bottom) = self.caret;
        let normal = Self::normal(self.row, self.status);
        let status = if self.status { self.row } else { 0. };
        let widest = (window_width - 2. * (BORDER + HORIZONTAL)).max(1.);
        let least = (LEAST_WIDTH.min(widest), self.row + status);
        let (width, height, above, most) = if self.message {
            let height = self.row + 2. * BORDER;
            let above = bottom + height > window_height && top > window_height - bottom;
            (normal.0 / 2., height, above, height)
        } else {
            let (width, height) = self
                .size
                .unwrap_or((self.width.unwrap_or(normal.0), normal.1));
            let full = self.rows as f32 * self.row + status + 2. * BORDER;
            let below = (window_height - bottom - VERTICAL).min(full);
            let over = (top - VERTICAL).min(full);
            let most = (below.max(over) + 2. * BORDER).min(full);
            let height = height.max(self.row + status).min(most);
            let above = self.side.unwrap_or(height > below && over > below);
            let width = match self.size {
                Some(_) => width.max(LEAST_WIDTH),
                None => width,
            };
            let most = if above { over } else { below };
            (width, height.min(most), above, most)
        };
        let width = width.min(widest);
        Placed {
            frame: Frame {
                x: left.min(window_width - width).max(0.),
                y: if above { top - height } else { bottom },
                w: width,
                h: height,
            },
            above,
            least,
            most: (widest, most),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub frame: Frame,
    /// To the right of the list, so its right edge can move.
    pub east: bool,
    /// Its upper edge stays in place.
    pub top: bool,
    pub least: (f32, f32),
    pub most: (f32, f32),
}

/// `size` is what the panel would like, and `line` the height of its text.
pub fn place_panel(
    window: (f32, f32),
    list: Frame,
    size: (f32, f32),
    line: f32,
    below: bool,
) -> Panel {
    // How well it fits, its largest size with either edge in place, and
    // where it starts.
    struct Try {
        fit: f32,
        width: f32,
        down: f32,
        up: f32,
        x: f32,
        least: f32,
    }
    let (width, height) = size;
    let borders = 2. * BORDER;
    let down = window.1 - list.y - borders - VERTICAL;
    let up = list.bottom() - borders - VERTICAL;
    let beside = |space: f32, x: f32| Try {
        fit: space - width,
        width: space,
        down,
        up,
        x,
        least: LEAST_WIDTH.min(space),
    };
    let own = list.w - borders;
    let vertical = |space: f32| Try {
        fit: space - height,
        width: own,
        down: space,
        up: space,
        x: list.x,
        least: own,
    };
    let west = list.x - BORDER - HORIZONTAL;
    let tries = [
        beside(
            window.0 - (list.right() + BORDER + HORIZONTAL),
            list.right() - BORDER,
        ),
        beside(west, HORIZONTAL.max(list.x - width - BORDER)),
        vertical(if below {
            window.1 - list.bottom() - VERTICAL
        } else {
            list.y - VERTICAL
        }),
    ];
    let first = tries.iter().position(|place| place.fit >= 0.);
    let best = first.unwrap_or_else(|| {
        let better = |a: &usize, b: &usize| tries[*a].fit.total_cmp(&tries[*b].fit);
        // The earlier one of two that are as bad.
        (0..tries.len()).rev().max_by(better).unwrap_or(0)
    });
    let place = &tries[best];
    let mut height = height.min(place.down.max(place.up));
    let top = if below {
        height <= place.down
    } else {
        height > place.up
    };
    let most = if top { place.down } else { place.up };
    let least = (place.least.max(1.), 2. * line);
    let most = (place.width.max(least.0), most.max(least.1));
    height = height.clamp(least.1, most.1);
    let width = width.clamp(least.0, most.0);
    let y = match (best, below) {
        (2, true) => list.bottom() - BORDER,
        (2, false) => list.y - height + BORDER,
        _ if top || height <= list.h => list.y,
        _ => list.bottom() - height,
    };
    let x = if best == 1 {
        HORIZONTAL.max(list.x - width + BORDER)
    } else {
        place.x
    };
    Panel {
        frame: Frame {
            x,
            y,
            w: width,
            h: height,
        },
        east: best != 1,
        top,
        least,
        most,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f32, f32) = (1000., 700.);

    fn list() -> List {
        List {
            window: WINDOW,
            caret: (200., 100., 120.),
            rows: 50,
            row: 20.,
            status: false,
            message: false,
            size: None,
            width: None,
            side: None,
        }
    }

    #[test]
    fn an_edge_follows_the_pointer_and_small_moves_change_nothing() {
        let mut drag = Drag {
            panel: false,
            way: (1., -1.),
            from: (500., 100.),
            start: (430., 240.),
            least: (220., 20.),
            most: (900., 400.),
            size: (430., 240.),
            above: true,
        };
        drag.follow((560., 60.));
        assert_eq!(drag.size, (490., 280.));
        assert_eq!(drag.end(None, (430., 240.), 20.), (490., 280.));
        drag.follow((505., 0.));
        assert_eq!(drag.size, (435., 340.));
        // Only the height changes. The width stays what it was before.
        assert_eq!(
            drag.end(Some((600., 100.)), (430., 240.), 20.),
            (600., 340.)
        );
        drag.follow((5000., -5000.));
        assert_eq!(drag.size, (900., 400.));
        drag.follow((0., 5000.));
        assert_eq!(drag.size, (220., 20.));
    }

    #[test]
    fn a_dragged_list_stays_on_its_side() {
        let low = List {
            caret: (200., 400., 420.),
            size: Some((430., 380.)),
            side: Some(false),
            ..list()
        };
        let placed = low.place();
        assert_eq!((placed.above, placed.frame.h), (false, 258.));
        assert!(List { side: None, ..low }.place().above);
    }

    #[test]
    fn the_list_goes_below_the_cursor_if_it_fits_or_has_more_room_there() {
        let below = list().place();
        assert!(!below.above);
        assert_eq!(
            below.frame,
            Frame {
                x: 200.,
                y: 120.,
                w: 430.,
                h: 240.
            }
        );
        let low = List {
            caret: (200., 600., 620.),
            ..list()
        }
        .place();
        assert!(low.above);
        assert_eq!((low.frame.y, low.frame.h), (360., 240.));
        // A short list has room where a long one has not.
        let short = List {
            caret: (200., 600., 620.),
            rows: 2,
            ..list()
        }
        .place();
        assert_eq!(
            (short.above, short.frame.y, short.frame.h),
            (false, 620., 42.)
        );
        let narrow = List {
            window: (300., 700.),
            caret: (280., 100., 120.),
            ..list()
        }
        .place();
        assert_eq!((narrow.frame.x, narrow.frame.w), (30., 270.));
    }

    #[test]
    fn a_chosen_size_stays_within_limits() {
        let size = |size| {
            List {
                size: Some(size),
                ..list()
            }
            .place()
            .frame
        };
        assert_eq!((size((600., 90.)).w, size((600., 90.)).h), (600., 90.));
        assert_eq!((size((50., 1.)).w, size((50., 1.)).h), (220., 20.));
        assert_eq!(size((5000., 5000.)).w, 970.);
        assert_eq!(size((400., 5000.)).h, 700. - 120. - 22.);
        let few = List {
            rows: 1,
            status: true,
            size: Some((400., 300.)),
            ..list()
        };
        assert_eq!(few.place().frame.h, 42.);
        let message = List {
            message: true,
            ..list()
        }
        .place()
        .frame;
        assert_eq!((message.w, message.h), (215., 22.));
    }

    #[test]
    fn details_go_right_then_left_then_below_or_above() {
        let place = |frame, size, below| place_panel(WINDOW, frame, size, 20., below);
        let left = Frame {
            x: 100.,
            y: 120.,
            w: 430.,
            h: 240.,
        };
        let right = place(left, (330., 100.), true);
        assert!(right.east && right.top);
        assert_eq!(
            right.frame,
            Frame {
                x: 529.,
                y: 120.,
                w: 330.,
                h: 100.
            }
        );
        let far = Frame { x: 560., ..left };
        let west = place(far, (330., 100.), true);
        assert!(!west.east);
        assert_eq!((west.frame.x, west.frame.w), (231., 330.));
        let wide = Frame {
            x: 150.,
            w: 700.,
            ..left
        };
        let south = place(wide, (330., 100.), true);
        assert_eq!((south.frame.y, south.frame.w), (359., 698.));
        let north = place(Frame { y: 400., ..wide }, (330., 100.), false);
        assert_eq!((north.frame.y, north.frame.h), (301., 100.));
    }

    #[test]
    fn long_details_end_at_the_edge_of_the_window() {
        let low = Frame {
            x: 100.,
            y: 500.,
            w: 430.,
            h: 120.,
        };
        let up = place_panel(WINDOW, low, (330., 400.), 20., false);
        assert!(!up.top);
        assert_eq!((up.frame.y, up.frame.h), (220., 400.));
        let down = place_panel(WINDOW, Frame { y: 120., ..low }, (330., 900.), 20., true);
        assert_eq!((down.frame.y, down.frame.h), (120., 556.));
        let short = place_panel(WINDOW, low, (330., 5.), 20., true);
        assert_eq!(short.frame.h, 40.);
    }
}
