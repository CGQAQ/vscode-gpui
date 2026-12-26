//! A cursor that leaves the visible text takes the text along over several
//! frames. The component goes there at once, so its editor is laid out first
//! to learn where that is, and again where it was.
use super::*;
use gpui::{AnyElement, AvailableSpace, Size, WindowId};

/// How an editor was in the last frame of its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    window: WindowId,
    /// This frame has not begun yet.
    fresh: bool,
    cursor: usize,
    length: usize,
    at: Point<f64>,
}

/// Where the text goes after the cursor moved. All are distances from the
/// first row.
#[derive(Clone, Copy, Debug)]
struct Moved {
    was: f64,
    /// Where the component has put it.
    now: f64,
    /// Where it has to be to show the cursor.
    needed: f64,
    /// What shows the cursor from where the text was going already.
    ahead: Option<f64>,
    /// Nothing but that way has moved it.
    own: bool,
}

impl Moved {
    fn goal(self) -> Option<f64> {
        let same = |a: f64, b: f64| (a - b).abs() <= 1.;
        match self.ahead {
            // A command chose the place itself if the cursor needs another.
            Some(ahead) if self.own || same(self.now, self.needed) => Some(ahead),
            _ if same(self.now, self.was) => None,
            _ => Some(self.now),
        }
    }
}

impl Motion {
    /// The next time that this editor is drawn, its cursor is in the middle,
    /// unless it is visible.
    pub(in crate::workbench) fn show_cursor(&self, state: &Entity<EditorState>) {
        self.0.arrivals.borrow_mut().insert(state.entity_id());
    }

    pub(in crate::workbench) fn shows_cursor(&self, state: &Entity<EditorState>) -> bool {
        self.0.arrivals.borrow().contains(&state.entity_id())
    }

    /// A window draws another frame. Forget editors that the last one did not
    /// show, so that they are at their place at once when they come back.
    pub(super) fn begin_frame(&self, w: &Window) {
        let window = w.window_handle().window_id();
        let mut seen = self.0.seen.borrow_mut();
        seen.retain(|_, seen| seen.window != window || std::mem::take(&mut seen.fresh));
    }

    fn seen(&self, state: &Entity<EditorState>, w: &Window, cx: &App) -> Seen {
        let editor = state.read(cx);
        let offset = editor.scroll_offset();
        Seen {
            window: w.window_handle().window_id(),
            fresh: true,
            cursor: editor.cursor(),
            length: editor.text().len(),
            at: point(-f64::from(offset.x), -editor.scroll_y_f64()),
        }
    }

    /// Where the text is and where it goes, if that takes several frames.
    fn way(
        &self,
        state: &Entity<EditorState>,
        space: Space,
        line: f64,
        w: &Window,
        cx: &App,
    ) -> Option<(Point<f64>, Point<f64>)> {
        let now = self.seen(state, w, cx);
        let old = *self.0.seen.borrow().get(&state.entity_id())?;
        let is_moved = old.window == now.window
            && old.cursor != now.cursor
            && old.length == now.length
            && self.0.pressed.get() != Some(state.entity_id());
        if !is_moved {
            return None;
        }
        let editor = state.read(cx);
        let height = f64::from(f32::from(editor.input_bounds().size.height)) / line;
        let row = row(editor, now.cursor);
        let show = |top: f64| first_row(top / line, height, row, space.around) * line;
        let reach = self.0.reach.borrow();
        let reach = reach.as_ref().filter(|reach| {
            reach.editor.entity_id() == state.entity_id()
                && (reach.is_on_its_way(old.at.y) || reach.is_on_its_way(now.at.y))
        });
        // The command that scrolls has moved the cursor as well.
        if reach.is_some_and(|reach| reach.fresh) {
            return None;
        }
        let own = reach.is_some_and(|reach| reach.is_on_its_way(now.at.y));
        let moved = Moved {
            was: old.at.y,
            now: now.at.y,
            needed: show(old.at.y),
            ahead: reach.map(|reach| show(reach.to.y)),
            own,
        };
        let from = if own { now.at } else { old.at };
        let goal = point(now.at.x, moved.goal().unwrap_or(from.y));
        let far = |a: f64, b: f64| (a - b).abs() > line;
        (reach.is_some() || far(goal.y, from.y) || far(goal.x, from.x)).then_some((from, goal))
    }

    /// An editor in place of the one that `make` returns, after `prepare`.
    /// `below` is the height of what is under the row of the cursor.
    pub(in crate::workbench) fn follow<E: IntoElement>(
        &self,
        state: &Entity<EditorState>,
        space: Space,
        (line, below): (f32, usize),
        make: impl Fn() -> E,
    ) -> gpui::Canvas<AnyElement> {
        let (first, second) = (make().into_any_element(), make().into_any_element());
        let (state, motion) = (state.clone(), self.clone());
        canvas(
            move |bounds, w, cx| {
                let place = |mut editor: AnyElement, w: &mut Window, cx: &mut App| {
                    let size: Size<AvailableSpace> = bounds.size.into();
                    editor.prepaint_as_root(bounds.origin, size, w, cx);
                    editor
                };
                // GPUI keeps what it told a screen reader about the first
                // one. A build for tests stops if it hears that again, so
                // the first one stays for a frame there.
                let once = cfg!(debug_assertions) && w.is_a11y_active();
                let (mut way, mut arrives) = (None, false);
                let laid = w.transact(|w| {
                    let editor = place(first, w, cx);
                    if motion.0.arrivals.borrow_mut().remove(&state.entity_id()) {
                        arrives = state.update(cx, |state, cx| center_with(state, below, cx));
                    } else {
                        way = motion.way(&state, space, f64::from(line), w, cx);
                    }
                    match way.is_some() || arrives {
                        true if !once => Err(()),
                        _ => Ok(editor),
                    }
                });
                if arrives && once {
                    let state = state.clone();
                    cx.defer(move |cx| state.update(cx, |_, cx| cx.notify()));
                }
                if let Some((from, to)) = way {
                    state.update(cx, |state, cx| put(state, from, cx));
                    motion.set_out(&state, from, to, w);
                }
                let editor = laid.unwrap_or_else(|()| place(second, w, cx));
                let id = state.entity_id();
                if let Some(reach) = &mut *motion.0.reach.borrow_mut()
                    && reach.editor.entity_id() == id
                {
                    reach.fresh = false;
                }
                let seen = motion.seen(&state, w, cx);
                motion.0.seen.borrow_mut().insert(id, seen);
                editor
            },
            |_, mut editor, w, cx| editor.paint(w, cx),
        )
    }
}

/// Scroll to a distance from the first letter.
pub(super) fn put(state: &mut EditorState, at: Point<f64>, cx: &mut Context<EditorState>) {
    state.set_scroll_offset(point(px(-at.x as f32), px(-at.y as f32)), cx);
    state.set_scroll_y_f64(-at.y, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_editor_shows_its_cursor_and_what_is_below_it() {
        // Visible already, also at the edges.
        assert_eq!(middle(0., 20., 0, 0), 0.);
        assert_eq!(middle(5., 20., 24, 0), 5.);
        assert_eq!(middle(0., 21., 10, 10), 0.);
        // In the middle, but not above the first row.
        assert_eq!(middle(0., 21., 100, 0), 90.);
        assert_eq!(middle(50., 21., 4, 0), 0.);
        // The view below the row counts, and never hides it.
        assert_eq!(middle(0., 21., 100, 10), 95.);
        assert_eq!(middle(0., 8., 100, 10), 100.);
    }

    #[test]
    fn the_text_goes_where_the_component_or_a_command_puts_it() {
        let still = Moved {
            was: 100.,
            now: 100.,
            needed: 100.,
            ahead: None,
            own: false,
        };
        assert_eq!(still.goal(), None);
        let below = Moved {
            now: 400.,
            needed: 400.,
            ..still
        };
        assert_eq!(below.goal(), Some(400.));
        // A command shows the cursor in the middle.
        let middle = Moved {
            now: 600.,
            needed: 400.,
            ..still
        };
        assert_eq!(middle.goal(), Some(600.));
    }

    #[test]
    fn a_text_on_its_way_goes_on_from_where_it_leads() {
        // The next page is there soon, and has the cursor.
        let paging = Moved {
            was: 100.,
            now: 700.,
            needed: 700.,
            ahead: Some(900.),
            own: false,
        };
        assert_eq!(paging.goal(), Some(900.));
        // The cursor is here now, but not where the text goes.
        let back = Moved {
            now: 100.,
            needed: 100.,
            ahead: Some(500.),
            ..paging
        };
        assert_eq!(back.goal(), Some(500.));
        // The next step came before the frame.
        let step = Moved {
            now: 180.,
            own: true,
            ..paging
        };
        assert_eq!(step.goal(), Some(900.));
        // Another command chose a place of its own.
        let other = Moved {
            now: 300.,
            ..paging
        };
        assert_eq!(other.goal(), Some(300.));
    }
}
