//! Discussions in small windows over the text, which the mouse can move and
//! resize. They go along with the line that they are about.
use super::*;
use gpui::{Pixels, Point};
use std::cell::RefCell;

pub(in crate::workbench) const STYLE: &str = "comments.thread.experimental.style";
/// Space to the edges of the text, and between two windows.
const GAP: f32 = 8.;
const LEAST: (f32, f32) = (240., 90.);
/// A text that is narrower than this keeps its discussions between the lines.
const NARROW: f32 = 520.;

/// Where a window is: from the left edge of the text, and from the top of
/// its line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Place {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// What somebody chose. The rest follows from the editor and the comments.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Choice {
    at: Option<(f32, f32)>,
    width: Option<f32>,
    height: Option<f32>,
}

/// Which side the mouse holds: -1 is left or top, 1 is right or bottom. The
/// title has none.
pub(in crate::workbench) type Side = [i8; 2];

#[derive(Clone, Copy, Debug)]
struct Drag {
    key: Key,
    side: Side,
    from: Point<Pixels>,
    place: Place,
}

#[derive(Default)]
pub(in crate::workbench) struct Store {
    chosen: BTreeMap<Key, Choice>,
    /// A new window gets the width that somebody liked last.
    width: Option<f32>,
    front: Option<Key>,
    drag: Option<Drag>,
    /// Where the last frame drew them.
    pub drawn: RefCell<BTreeMap<Key, Place>>,
}

/// A discussion that wants a window.
#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) struct Wish {
    pub key: Key,
    /// The top of its line in the whole text.
    pub line: f32,
    /// How high its comments are.
    pub height: f32,
}

impl Store {
    /// Those that nobody moved are at the right edge, one below the other.
    pub fn arrange(&self, wishes: &[Wish], (width, height): (f32, f32)) -> Vec<Place> {
        let usual = self.width.unwrap_or((width * 0.4).clamp(320., 560.));
        let most = (width - 2. * GAP).max(LEAST.0);
        let mut taken: Vec<(f32, f32)> = vec![];
        (wishes.iter())
            .map(|wish| {
                let choice = self.chosen.get(&wish.key).copied().unwrap_or_default();
                let wide = choice.width.unwrap_or(usual).min(most);
                let high = (choice.height).unwrap_or(wish.height.min((height * 0.6).max(LEAST.1)));
                if let Some((left, top)) = choice.at {
                    return Place {
                        left: left.min(width - GAP - wide).max(0.),
                        top,
                        width: wide,
                        height: high,
                    };
                }
                let mut top = wish.line;
                for (start, end) in &taken {
                    if top < end + GAP && top + high + GAP > *start {
                        top = end + GAP;
                    }
                }
                taken.push((top, top + high));
                taken.sort_by(|one, other| one.0.total_cmp(&other.0));
                Place {
                    left: width - GAP - wide,
                    top: top - wish.line,
                    width: wide,
                    height: high,
                }
            })
            .collect()
    }

    /// The one that the mouse touched last is above the others.
    pub fn order(&self, wishes: &mut [Wish]) {
        wishes.sort_by_key(|wish| (Some(wish.key) == self.front, wish.line as i64));
    }

    pub fn hold(&mut self, key: Key, side: Side, from: Point<Pixels>) {
        self.front = Some(key);
        let place = self.drawn.borrow().get(&key).copied();
        self.drag = place.map(|place| Drag {
            key,
            side,
            from,
            place,
        });
    }

    pub fn raise(&mut self, key: Key) -> bool {
        self.front.replace(key) != Some(key)
    }

    /// Back to where it was before somebody moved it.
    pub fn restore(&mut self, key: Key) {
        self.chosen.remove(&key);
        self.drag = None;
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    /// Whether something changed.
    pub fn drag(&mut self, to: Point<Pixels>) -> bool {
        let Some(Drag {
            key,
            side: [x, y],
            from,
            place,
        }) = self.drag
        else {
            return false;
        };
        let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
        let choice = self.chosen.entry(key).or_default();
        let before = *choice;
        if [x, y] == [0, 0] {
            choice.at = Some(((place.left + dx).max(0.), place.top + dy));
            return *choice != before;
        }
        let mut at = (place.left, place.top);
        if x != 0 {
            let width = (place.width + dx * f32::from(x)).max(LEAST.0);
            if x < 0 {
                at.0 += place.width - width;
            }
            choice.width = Some(width);
            self.width = Some(width);
        }
        if y != 0 {
            let height = (place.height + dy * f32::from(y)).max(LEAST.1);
            if y < 0 {
                at.1 += place.height - height;
            }
            choice.height = Some(height);
        }
        choice.at = Some(at);
        *choice != before
    }

    pub fn keep(&mut self, exists: impl Fn(&Key) -> bool) {
        self.chosen.retain(|key, _| exists(key));
        self.drawn.get_mut().retain(|key, _| exists(key));
        self.front = self.front.filter(&exists);
        self.drag = self.drag.filter(|drag| exists(&drag.key));
    }
}

impl Workbench {
    /// Whether discussions are over the text of this editor.
    pub(in crate::workbench) fn comments_float(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> bool {
        if self.settings.get(STYLE, "") != "floating" {
            return false;
        }
        let state = editor.read(cx);
        let width = f32::from(state.input_bounds().size.width - state.line_number_width());
        // Nobody knows before the first frame.
        width <= 0. || width >= NARROW
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    fn wish(handle: u64, line: f32, height: f32) -> Wish {
        Wish {
            key: (1, handle),
            line,
            height,
        }
    }

    #[test]
    fn windows_leave_room_for_each_other() {
        let mut store = Store::default();
        let wishes = [wish(1, 100., 120.), wish(2, 140., 900.), wish(3, 900., 50.)];
        let places = store.arrange(&wishes, (1000., 500.));
        let place = |left, top, width, height| Place {
            left,
            top,
            width,
            height,
        };
        assert_eq!(places[0], place(592., 0., 400., 120.));
        assert_eq!(places[1], place(592., 88., 400., 300.));
        assert_eq!(places[2].top, 0.);

        // One that somebody moves leaves the row.
        store.drawn.borrow_mut().insert((1, 1), places[0]);
        store.hold((1, 1), [0, 0], point(px(700.), px(10.)));
        assert!(store.drag(point(px(200.), px(40.))));
        assert!(!store.drag(point(px(200.), px(40.))));
        let places = store.arrange(&wishes, (1000., 500.));
        assert_eq!(places[0], place(92., 30., 400., 120.));
        assert_eq!(places[1].top, 0.);
        store.restore((1, 1));
        assert_eq!(store.arrange(&wishes, (1000., 500.))[1].top, 88.);
    }

    #[test]
    fn edges_change_the_size_and_new_windows_follow() {
        let mut store = Store::default();
        let start = store.arrange(&[wish(1, 0., 200.)], (1000., 500.))[0];
        store.drawn.borrow_mut().insert((1, 1), start);
        store.hold((1, 1), [-1, 1], point(px(0.), px(0.)));
        assert!(store.drag(point(px(-100.), px(50.))));
        let places = store.arrange(&[wish(1, 0., 200.), wish(2, 0., 90.)], (1000., 500.));
        assert_eq!((places[0].left, places[0].width), (492., 500.));
        assert_eq!((places[0].height, places[1].width), (250., 500.));
        // It never gets too small to use, and its other side stays.
        store.drag(point(px(900.), px(-900.)));
        let place = store.arrange(&[wish(1, 0., 200.)], (1000., 500.))[0];
        assert_eq!((place.left, place.width, place.height), (752., 240., 90.));
        store.keep(|_| false);
        assert_eq!(
            store.arrange(&[wish(1, 0., 200.)], (1000., 500.))[0].top,
            0.
        );
    }

    #[test]
    fn the_last_touched_window_is_in_front() {
        let mut store = Store::default();
        let mut wishes = [wish(1, 5., 9.), wish(2, 0., 9.)];
        store.order(&mut wishes);
        assert_eq!(wishes[0].key, (1, 2));
        assert!(store.raise((1, 2)) && !store.raise((1, 2)));
        store.order(&mut wishes);
        assert_eq!(wishes[1].key, (1, 2));
    }
}
