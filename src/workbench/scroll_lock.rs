//! Editors side by side that scroll by the same distance.
use super::*;
use gpui::{EntityId, Modifiers};

pub(super) const TOGGLE: &str = "workbench.action.toggleLockedScrolling";
pub(super) const HOLD: &str = "workbench.action.holdLockedScrolling";

type Offset = [f64; 2];

struct Pane {
    editor: EntityId,
    /// Where it was when the lock began.
    start: Offset,
    last: Offset,
    /// Whether it was moved to follow another one. It stops at its last line.
    follows: bool,
}

#[derive(Default)]
struct Panes(Vec<Pane>);

impl Panes {
    /// Where the other editors have to go. `now` has the visible ones.
    fn update(&mut self, now: &[(EntityId, Offset)]) -> Vec<(usize, Offset)> {
        let same = self.0.iter().map(|pane| pane.editor);
        if !same.eq(now.iter().map(|(editor, _)| *editor)) {
            let start = |&(editor, start): &(EntityId, Offset)| Pane {
                editor,
                start,
                last: start,
                follows: false,
            };
            self.0 = now.iter().map(start).collect();
            return vec![];
        }
        let mut moved = None;
        for (at, (pane, (_, offset))) in self.0.iter_mut().zip(now).enumerate() {
            let follows = std::mem::take(&mut pane.follows);
            let changed = std::mem::replace(&mut pane.last, *offset) != *offset;
            if changed && !follows {
                moved = moved.or(Some(at));
            }
        }
        let Some(moved) = moved else {
            return vec![];
        };
        let pane = &self.0[moved];
        let by = [0, 1].map(|axis| pane.last[axis] - pane.start[axis]);
        let mut targets = vec![];
        for (at, pane) in self.0.iter_mut().enumerate() {
            let target = [0, 1].map(|axis| (pane.start[axis] + by[axis]).min(0.));
            if at != moved && target != pane.last {
                pane.follows = true;
                targets.push((at, target));
            }
        }
        targets
    }
}

#[derive(Default)]
pub(super) struct ScrollLock {
    panes: Option<Panes>,
    /// The keys that hold it.
    held: Option<Modifiers>,
}

impl ScrollLock {
    pub fn on(&self) -> bool {
        self.panes.is_some()
    }
}

impl Workbench {
    pub(super) fn lock_scrolling(&mut self, id: &str, w: &Window, cx: &mut Context<Self>) {
        let lock = &mut self.scroll_lock;
        if id == HOLD {
            // The key repeats while it is down.
            if lock.held.is_some() || lock.on() {
                return;
            }
            lock.held = Some(w.modifiers());
        } else {
            lock.held = None;
        }
        lock.panes = match lock.panes {
            Some(_) => None,
            None => Some(Panes::default()),
        };
        self.follow_scrolling(cx);
        cx.notify();
    }

    /// A key went up, or other modifiers are down.
    pub(super) fn release_scrolling(&mut self, now: Option<Modifiers>, cx: &mut Context<Self>) {
        let held = self.scroll_lock.held;
        if held.is_some() && now.is_none_or(|now| held != Some(now)) {
            self.scroll_lock = ScrollLock::default();
            cx.notify();
        }
    }

    /// Call this while drawing.
    pub(super) fn follow_scrolling(&mut self, cx: &mut Context<Self>) {
        let Some(panes) = &mut self.scroll_lock.panes else {
            return;
        };
        let maximized = self.groups.maximized().then(|| self.groups.focused());
        let editors: Vec<_> = (0..self.groups.len())
            .filter(|group| maximized.is_none_or(|only| only == *group))
            .filter_map(|group| self.tabs.get(self.groups.selected(group)?)?.editor())
            .cloned()
            .collect();
        let offset = |editor: &Entity<EditorState>| {
            let state = editor.read(cx);
            let offset = [f64::from(state.scroll_offset().x), state.scroll_y_f64()];
            (editor.entity_id(), offset)
        };
        let now: Vec<_> = editors.iter().map(offset).collect();
        for (at, [x, y]) in panes.update(&now) {
            editors[at].update(cx, |state, cx| {
                state.set_scroll_offset(gpui::point(gpui::px(x as f32), gpui::px(y as f32)), cx);
                state.set_scroll_y_f64(y, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_keep_their_distance_and_stop_at_their_ends() {
        let ids = [1_u64, 2, 3].map(EntityId::from);
        let mut panes = Panes::default();
        let mut update = |offsets: &[Offset]| {
            let now: Vec<_> = ids.into_iter().zip(offsets.iter().copied()).collect();
            panes.update(&now)
        };
        assert_eq!(update(&[[0., -10.], [0., -50.]]), []);
        assert_eq!(update(&[[0., -30.], [0., -50.]]), [(1, [0., -70.])]);
        // The second one ends before that. It doesn't pull the first one back.
        assert_eq!(update(&[[0., -30.], [0., -60.]]), []);
        assert_eq!(update(&[[-5., -40.], [0., -60.]]), [(1, [-5., -80.])]);
        assert_eq!(update(&[[-5., -40.], [0., -60.]]), []);
        // Now the other one leads. Nothing goes above the first line.
        assert_eq!(update(&[[-5., -40.], [0., 0.]]), [(0, [0., 0.])]);
        assert_eq!(update(&[[0., 0.], [0., 0.]]), []);
        // Another editor appears, so the distances start anew.
        assert_eq!(update(&[[0., 0.], [0., -20.], [0., 0.]]), []);
        let targets = [(0, [0., -5.]), (2, [0., -5.])];
        assert_eq!(update(&[[0., 0.], [0., -25.], [0., 0.]]), targets);
    }
}
