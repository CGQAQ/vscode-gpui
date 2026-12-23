//! Where the files of a list are. There can be thousands, and most heights
//! are guesses until their files are read. So the place is a file and the
//! distance to its top, which stays when files above it change.
use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use gpui_kit::component::scroll::ScrollbarHandle;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Place {
    pub file: usize,
    /// How much of the file is above the upper edge.
    pub down: f64,
}

#[derive(Default)]
pub(super) struct Track {
    heights: RefCell<Vec<f32>>,
    place: Cell<Place>,
    pub view: Cell<Bounds<Pixels>>,
}

/// The same place for the scroll bar.
#[derive(Clone)]
pub(super) struct Bar(pub Rc<Track>);

impl Track {
    fn room(&self) -> f64 {
        f64::from(f32::from(self.view.get().size.height))
    }

    #[cfg(feature = "smoke")]
    pub fn height(&self, file: usize) -> f32 {
        self.heights.borrow()[file]
    }

    pub fn total(&self) -> f64 {
        self.heights.borrow().iter().map(|&h| f64::from(h)).sum()
    }

    /// The distance from the first file to a file.
    pub fn above(&self, file: usize) -> f64 {
        let heights = self.heights.borrow();
        heights[..file].iter().map(|&h| f64::from(h)).sum()
    }

    /// How much is above the upper edge.
    pub fn top(&self) -> f64 {
        let place = self.place.get();
        self.above(place.file) + place.down
    }

    pub fn place(&self) -> Place {
        self.place.get()
    }

    pub fn set_place(&self, place: Place) {
        self.place.set(place);
    }

    pub fn go(&self, top: f64) {
        let mut place = Place {
            file: 0,
            down: top.min(self.total() - self.room()).max(0.),
        };
        let heights = self.heights.borrow();
        while place.file + 1 < heights.len() && place.down >= f64::from(heights[place.file]) {
            place.down -= f64::from(heights[place.file]);
            place.file += 1;
        }
        self.place.set(place);
    }

    pub fn scroll(&self, by: f64) {
        self.go(self.top() + by);
    }

    pub fn set_heights(&self, heights: Vec<f32>) {
        *self.heights.borrow_mut() = heights;
        self.settle();
    }

    /// Give a file its real height.
    pub fn resize(&self, file: usize, height: f32) {
        self.heights.borrow_mut()[file] = height;
    }

    /// Bring the place back between the ends of the list.
    pub fn settle(&self) {
        let last = self.heights.borrow().len().saturating_sub(1);
        let place = self.place.get();
        if place.file > last {
            self.place.set(Place {
                file: last,
                down: 0.,
            });
        }
        self.go(self.top());
    }

    /// Bring a part of a file into sight, in the middle if it is not there.
    pub fn reveal(&self, file: usize, from: f64, height: f64, header: f64) {
        let start = self.above(file) + from;
        let (top, room) = (self.top(), self.room());
        // The header of the file stays over its first lines.
        if start >= top + header && start + height <= top + room {
            return;
        }
        let space = room - header;
        let before = ((space - height) / 2.).max(0.);
        self.go(start - header - before);
    }

    /// The files in sight, and where each one begins below the upper edge.
    pub fn shown(&self) -> Vec<(usize, f64)> {
        let Place { file, down } = self.place.get();
        let (heights, room) = (self.heights.borrow(), self.room());
        let mut y = -down;
        let mut shown = Vec::new();
        for (ix, height) in heights.iter().enumerate().skip(file) {
            if y >= room {
                break;
            }
            shown.push((ix, y));
            y += f64::from(*height);
        }
        shown
    }

    pub fn at(&self, y: Pixels) -> Option<usize> {
        let y = f64::from(f32::from(y - self.view.get().origin.y));
        let shown = self.shown();
        let count = shown.partition_point(|(_, top)| *top <= y);
        Some(shown[..count].last()?.0)
    }
}

impl ScrollbarHandle for Bar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.view.get()
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), px(-self.0.top() as f32))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.0.go(f64::from(-f32::from(offset.y)));
    }

    fn content_size(&self) -> Size<Pixels> {
        size(self.0.view.get().size.width, px(self.0.total() as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(heights: &[f32]) -> Track {
        let track = Track::default();
        track.view.set(Bounds::new(
            point(px(0.), px(10.)),
            size(px(300.), px(100.)),
        ));
        track.set_heights(heights.to_vec());
        track
    }

    #[test]
    fn a_file_stays_when_others_above_it_get_their_real_heights() {
        let track = track(&[500., 500., 500., 40.]);
        track.go(1020.);
        assert_eq!(track.place(), Place { file: 2, down: 20. });
        assert_eq!(track.shown(), [(2, -20.)]);
        track.resize(0, 60.);
        track.resize(1, 8000.);
        track.settle();
        assert_eq!(track.place(), Place { file: 2, down: 20. });
        assert_eq!(track.top(), 8080.);
        track.scroll(-30.);
        assert_eq!(
            track.place(),
            Place {
                file: 1,
                down: 7990.
            }
        );
        assert_eq!(track.shown(), [(1, -7990.), (2, 10.)]);
        assert_eq!(track.at(px(15.)), Some(1));
        assert_eq!(track.at(px(25.)), Some(2));
    }

    #[test]
    fn the_place_stays_between_the_ends() {
        let track = track(&[40., 40., 40.]);
        track.go(1000.);
        assert_eq!(track.top(), 20.);
        assert_eq!(track.shown(), [(0, -20.), (1, 20.), (2, 60.)]);
        track.go(-5.);
        assert_eq!(track.top(), 0.);
        track.go(20.);
        track.set_heights(vec![40.]);
        assert_eq!((track.top(), track.total()), (0., 40.));
        track.set_heights(vec![]);
        assert!(track.shown().is_empty());
        assert_eq!(track.at(px(15.)), None);
    }

    #[test]
    fn a_change_comes_to_the_middle_only_if_it_is_out_of_sight() {
        let track = track(&[400., 400.]);
        track.reveal(0, 60., 20., 40.);
        assert_eq!(track.top(), 0.);
        track.reveal(0, 200., 20., 40.);
        assert_eq!(track.top(), 140.);
        // Below the header it would not be seen.
        track.go(180.);
        track.reveal(0, 200., 20., 40.);
        assert_eq!(track.top(), 140.);
        // A long change begins below the header.
        track.reveal(1, 100., 300., 40.);
        assert_eq!(track.top(), 460.);
    }

    #[test]
    fn thousands_of_files_have_exact_places() {
        let track = track(&vec![500.3; 20_000]);
        track.go(5_000_000.);
        let place = track.place();
        track.scroll(1.);
        assert!((track.place().down - place.down - 1.).abs() < 1e-6);
        track.scroll(1e12);
        assert_eq!(track.shown().last().unwrap().0, 19_999);
    }
}
