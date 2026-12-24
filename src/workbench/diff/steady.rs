//! A comparison with one column that gets wider while someone drags an edge
//! keeps it, so that the lines don't jump away from the pointer. "Automatic"
//! or less space ends that.
use super::{Options, State};
use gpui::{Pixels, Size};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// Steps with less time between them belong to one resize.
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy)]
struct Resize {
    /// The width before it.
    start: f32,
    last: Instant,
    held: bool,
    /// How often the window got another size meanwhile.
    windows: usize,
}

/// How the width changed. The files of a list share it.
#[derive(Default)]
pub(super) struct Steady {
    /// The mouse holds an edge in the window.
    held: Cell<bool>,
    resize: Cell<Option<Resize>>,
    window: Cell<Option<Size<Pixels>>>,
    /// The width with which a dragged resize began.
    from: Cell<Option<f32>>,
}

impl Steady {
    pub fn hold(&self, held: bool) {
        if self.held.replace(held) && !held {
            self.resize.set(None);
        }
    }

    /// Take the widths of the last frame and of this one.
    pub fn measure(&self, [before, after]: [f32; 2], window: Size<Pixels>, now: Instant) {
        let last = self.window.replace(Some(window));
        let moved = last.is_some_and(|last| last != window);
        if before == after && !moved {
            return;
        }
        let held = self.held.get();
        let last = self.resize.get();
        let goes_on = |last: &Resize| last.held && held || now - last.last < PAUSE;
        let resize = last.filter(goes_on).unwrap_or(Resize {
            start: before,
            last: now,
            held,
            windows: 0,
        });
        let resize = Resize {
            last: now,
            held: resize.held || held,
            windows: resize.windows + usize::from(moved),
            ..resize
        };
        self.resize.set(Some(resize));
        // Another part that opens or closes is no drag.
        if before != after && (resize.held || resize.windows > 1) {
            let from = self.from.get().unwrap_or(f32::INFINITY);
            self.from.set(Some(resize.start.min(from)));
        }
    }

    pub fn release(&self) {
        self.from.set(None);
    }

    fn keeps(&self, width: f32, options: &Options) -> bool {
        if width <= options.breakpoint {
            self.release();
        }
        let narrow = |from: f32| from <= options.breakpoint;
        options.side_by_side && options.automatic && self.from.get().is_some_and(narrow)
    }
}

impl State {
    /// Decide about the columns, once the width and the options are known.
    pub(super) fn settle(&self) {
        let options = self.options.get();
        let now = (options.side_by_side, options.automatic, options.breakpoint);
        let steady = self.steady.borrow();
        if self
            .decided
            .replace(Some(now))
            .is_some_and(|old| old != now)
        {
            steady.release();
        }
        let width = f32::from(self.width.get());
        self.kept.set(steady.keeps(width, &options));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};

    const OPTIONS: Options = Options {
        breakpoint: 900.,
        ..Options::FIXED
    };

    struct Pane {
        steady: Steady,
        width: f32,
        window: f32,
        now: Instant,
    }

    impl Pane {
        fn new(width: f32) -> Self {
            let steady = Steady::default();
            steady.window.set(Some(size(px(2000.), px(900.))));
            Self {
                steady,
                width,
                window: 2000.,
                now: Instant::now(),
            }
        }

        fn go(&mut self, to: f32, pause: u64) -> bool {
            self.now += Duration::from_millis(pause);
            let window = size(px(self.window), px(900.));
            self.steady.measure([self.width, to], window, self.now);
            self.width = to;
            self.steady.keeps(to, &OPTIONS)
        }

        fn drag(&mut self, to: f32) -> bool {
            self.steady.hold(true);
            let kept = self.go(to, 1000);
            self.steady.hold(false);
            kept
        }
    }

    #[test]
    fn a_dragged_edge_keeps_the_column() {
        let mut pane = Pane::new(800.);
        assert!(!pane.drag(880.));
        assert!(pane.drag(950.) && pane.drag(1200.));
        // Something else that changes the width doesn't end it.
        assert!(pane.go(1100., 1000));
        assert!(!pane.drag(900.));
        // It ended there, and this is no drag.
        assert!(!pane.go(1100., 1000));
        // Two columns come back in a drag that began with them.
        pane.steady.hold(true);
        assert!(!pane.go(700., 1000) && !pane.go(1000., 1000));
        // The next drag begins with one.
        assert!(!pane.go(700., 1000));
        pane.steady.hold(false);
        assert!(pane.drag(1000.));
    }

    #[test]
    fn a_dragged_window_counts_from_the_second_step() {
        let mut pane = Pane::new(800.);
        pane.window = 2010.;
        assert!(!pane.go(1000., 1000));
        pane.window = 2020.;
        assert!(pane.go(1010., 50));
        pane.steady.release();
        // Parts that open one after another don't count.
        let mut pane = Pane::new(800.);
        assert!(!pane.go(1000., 1000) && !pane.go(1010., 50));
        // Neither do two resizes with a pause between them.
        let mut pane = Pane::new(800.);
        pane.window = 2010.;
        assert!(!pane.go(850., 1000));
        pane.window = 2020.;
        assert!(!pane.go(1000., 300));
    }

    #[test]
    fn only_the_automatic_view_has_it() {
        let steady = Steady::default();
        steady.from.set(Some(800.));
        assert!(steady.keeps(1000., &OPTIONS));
        for (side_by_side, automatic) in [(false, true), (true, false)] {
            let options = Options {
                side_by_side,
                automatic,
                ..OPTIONS
            };
            assert!(!steady.keeps(1000., &options));
        }
        steady.release();
        assert!(!steady.keeps(1000., &OPTIONS));
    }
}
