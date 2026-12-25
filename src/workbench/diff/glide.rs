//! Commands go to another place of a comparison over several frames if editors
//! scroll that way.
use super::*;
use crate::workbench::scrolling;

/// On the way to another place. Both are distances from the first row.
struct Way {
    from: f64,
    to: f64,
    /// Where the last frame left it.
    last: f64,
    since: Instant,
}

#[derive(Default)]
pub(super) struct Glide {
    way: RefCell<Option<Way>>,
    /// The next frame goes to the place that a command chose. Otherwise the
    /// lines only stay where they are.
    pub jumps: Cell<bool>,
}

/// Where a list goes to show a row, if it has to.
fn goal(row: f64, strategy: ScrollStrategy, strict: bool, from: f64, room: f64) -> Option<f64> {
    let (above, below) = (row < from, row + 1. > from + room);
    if !strict && !above && !below {
        return None;
    }
    let (top, bottom) = (row, row + 1. - room);
    match strategy {
        ScrollStrategy::Top => Some(top),
        ScrollStrategy::Center => Some((top + bottom) / 2.),
        ScrollStrategy::Bottom => Some(bottom),
        ScrollStrategy::Nearest if above => Some(top),
        ScrollStrategy::Nearest => below.then_some(bottom),
    }
}

impl State {
    pub(super) fn glides(&self) -> bool {
        self.glide.way.borrow().is_some()
    }

    /// Take several frames for what a command wants, in a list of so many
    /// rows. Without that it goes there at once.
    pub(super) fn set_out(&self, smooth: bool, count: usize) {
        let jumps = self.glide.jumps.take();
        if !smooth || !jumps || !self.measured.get() {
            return;
        }
        let mut scroll = self.scroll.0.borrow_mut();
        let Some(target) = scroll.deferred_scroll_to_item.take() else {
            return;
        };
        drop(scroll);
        let (from, tall) = (self.down(), f64::from(self.tall()));
        let room = f64::from(f32::from(self.height.get())) / tall;
        let (strategy, strict) = (target.strategy, target.scroll_strict);
        let to = goal(
            target.item_index as f64,
            strategy,
            strict,
            from / tall,
            room,
        );
        let to = to.map(|to| to.min(count as f64 - room).max(0.) * tall);
        let way = to.filter(|to| (to - from).abs() > 1.).map(|to| Way {
            from,
            to,
            last: from,
            since: Instant::now(),
        });
        self.glide.way.replace(way);
    }

    /// One step on the way. Returns whether there are more.
    pub(super) fn step(&self) -> bool {
        let Some(mut way) = self.glide.way.take() else {
            return false;
        };
        // Something else has scrolled.
        if (self.down() - way.last).abs() > 1. {
            return false;
        }
        let done = f64::from(scrolling::progress(way.since));
        way.last = way.from + (way.to - way.from) * done;
        self.go_down(way.last);
        if done < 1. {
            self.glide.way.replace(Some(way));
        }
        done < 1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rows_go_where_the_list_would_put_them() {
        use ScrollStrategy::*;
        let goal = |row, strategy, strict| goal(row, strategy, strict, 20., 10.);
        assert_eq!(goal(25., Top, false), None);
        assert_eq!(goal(25., Top, true), Some(25.));
        assert_eq!(goal(25., Center, true), Some(20.5));
        assert_eq!(goal(29.5, Bottom, false), Some(20.5));
        assert_eq!(goal(40., Nearest, true), Some(31.));
        assert_eq!(goal(4., Nearest, false), Some(4.));
        assert_eq!(goal(22., Nearest, true), None);
    }

    #[test]
    fn a_command_glides_until_something_else_scrolls() {
        let text: String = (0..100).map(|i| format!("{i}\n")).collect();
        let next = text.replace("50\n", "other\n");
        let editor = DiffEditor::new("".into(), "".into(), "".into(), Prepared::new(text, next));
        let state = &editor.state;
        let jump = |smooth| {
            state.scroll_to(50, ScrollStrategy::Center);
            state.glide.jumps.set(true);
            state.set_out(smooth, 100);
        };
        state.height.set(px(200.));
        // The first frame is there at once.
        jump(true);
        assert!(!state.glides());
        state.measured.set(true);
        jump(false);
        assert!(!state.glides());
        assert!(state.scroll.0.borrow().deferred_scroll_to_item.is_some());
        jump(true);
        assert!(state.glides() && state.scroll.0.borrow().deferred_scroll_to_item.is_none());
        assert!(state.step());
        assert!(state.down() < 910.);
        let earlier = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        state.glide.way.borrow_mut().as_mut().unwrap().since = earlier;
        assert!(!state.step() && !state.glides());
        assert_eq!(state.down(), 910.);
        jump(true);
        assert!(!state.glides(), "it is there");
        state.go_down(0.);
        jump(true);
        state.go_down(300.);
        assert!(!state.step());
        assert_eq!(state.down(), 300.);
    }
}
