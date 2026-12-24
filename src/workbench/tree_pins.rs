//! Rows of a tree that stay at its top while the rows inside them scroll by.
use super::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Div, KeyDownEvent, Keystroke, MouseButton,
    OperatingSystem, Pixels, Point, Stateful, UniformList, UniformListDecoration, WeakEntity, div,
    point, px, rgb, size,
};
use list_commands::List;
use view::roles::Spoken as _;

const ENABLED: &str = "workbench.tree.enableStickyScroll";
const MOST: &str = "workbench.tree.stickyScrollMaxItemCount";
pub(super) const TOGGLE: &str = "tree.toggleStickyScroll";
pub(super) const COLLAPSE: &str = "list.stickyScroll.collapse";
pub(super) const SELECT: &str = "list.stickyScrollselect";
pub(super) const EXPAND: &str = "list.stickyScrolltoggleExpand";

/// How much of a list the rows at its top may cover.
const SHARE: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pin {
    row: usize,
    /// Below the top of the list. The last row of a folder pushes it up.
    top: f32,
}

/// The part of a list that is visible, in pixels.
struct Room {
    count: usize,
    scroll: f32,
    height: f32,
    row: f32,
    most: usize,
}

fn parent(row: usize, depth: &dyn Fn(usize) -> usize) -> Option<usize> {
    let own = depth(row);
    (own > 0).then(|| (0..row).rev().find(|above| depth(*above) < own))?
}

/// The row itself or the one around it that is directly inside of `previous`.
fn below(row: usize, previous: Option<usize>, depth: &dyn Fn(usize) -> usize) -> Option<usize> {
    let mut at = row;
    loop {
        match parent(at, depth) {
            above if above == previous => return Some(at),
            Some(above) => at = above,
            None => return None,
        }
    }
}

impl Room {
    fn pins(&self, depth: &dyn Fn(usize) -> usize) -> Vec<Pin> {
        let mut pins: Vec<Pin> = vec![];
        if self.scroll <= 0. || self.row <= 0. {
            return pins;
        }
        let at = |y: f32| ((self.scroll + y) / self.row).floor() as usize;
        let mut under = at(0.);
        while under < self.count && pins.len() <= self.most {
            let height = pins.len() as f32 * self.row;
            let Some(row) = below(under, pins.last().map(|pin| pin.row), depth) else {
                break;
            };
            let own = depth(row);
            let branch = row + 1 < self.count && depth(row + 1) > own;
            if (row == under && !branch) || self.scroll + height <= row as f32 * self.row {
                break;
            }
            // Rows further down than the pin don't change its place.
            let far = (at(height + self.row) + 2).min(self.count);
            let end = (row + 1..far).find(|next| depth(*next) <= own);
            let bottom = end.unwrap_or(far) as f32 * self.row - self.scroll;
            let top = match height + self.row > bottom && height <= bottom {
                true => bottom - self.row,
                false => height,
            };
            pins.push(Pin { row, top });
            under = at(top + self.row);
        }
        let fits = |pin: &&Pin| pin.top + self.row <= self.height * SHARE;
        let count = pins.iter().take(self.most).take_while(fits).count();
        pins.truncate(count);
        pins
    }
}

/// What a list shows at its top, for the mouse and the keyboard.
struct Shown {
    rows: Vec<usize>,
    area: Bounds<Pixels>,
}

#[derive(Default)]
pub(super) struct Pins {
    shown: Vec<(List, Shown)>,
    focus: Vec<(List, FocusHandle)>,
    /// The one with the keyboard, counted from the top.
    at: usize,
    /// These rows are in the list a second time.
    pub drawing: bool,
}

impl Pins {
    fn shown(&self, list: List) -> Option<&Shown> {
        let found = self.shown.iter().find(|(own, _)| *own == list);
        found.map(|(_, shown)| shown)
    }

    pub fn rows(&self, list: List) -> &[usize] {
        self.shown(list).map_or(&[], |shown| &shown.rows)
    }

    fn keep(&mut self, list: List, shown: Option<Shown>) {
        self.shown.retain(|(own, _)| *own != list);
        self.shown.extend(shown.map(|shown| (list, shown)));
    }
}

/// Draws the rows above the others.
struct Layer {
    app: WeakEntity<Workbench>,
    list: List,
    most: usize,
}

impl UniformListDecoration for Layer {
    fn compute(
        &self,
        _: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        scroll: Point<Pixels>,
        row: Pixels,
        count: usize,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let room = Room {
            count,
            scroll: -f32::from(scroll.y),
            height: f32::from(bounds.size.height),
            row: f32::from(row),
            most: self.most,
        };
        // The list has moved this layer along with its rows.
        let place = point(-scroll.x, -scroll.y);
        let bounds = Bounds::new(bounds.origin + place, bounds.size);
        let layer = self
            .app
            .update(cx, |app, cx| app.pin_layer(self.list, room, bounds, w, cx));
        let layer = layer.ok().flatten().map(|layer| {
            layer
                .absolute()
                .left(place.x)
                .top(place.y)
                .w(bounds.size.width)
        });
        div().size_full().children(layer).into_any_element()
    }
}

impl Pins {
    pub fn focus_for(&mut self, list: List, cx: &mut App) -> FocusHandle {
        if let Some((_, focus)) = self.focus.iter().find(|(own, _)| *own == list) {
            return focus.clone();
        }
        // The list of breadcrumbs closes as soon as it loses the keyboard.
        let focus = cx.focus_handle().tab_stop(list != List::Crumbs);
        self.focus.push((list, focus.clone()));
        focus
    }
}

impl Workbench {
    fn pins_on(&self) -> bool {
        self.settings.get(ENABLED, "") != false
    }

    fn most_pins(&self) -> usize {
        self.settings.get(MOST, "").as_u64().unwrap_or(7).max(1) as usize
    }

    /// The rows around this one, from the inside out.
    fn rows_around(&self, list: List, row: usize) -> usize {
        let depth = |row| self.depth(list, row);
        std::iter::successors(parent(row, &depth), |row| parent(*row, &depth)).count()
    }

    /// How many rows the top of a list has room for.
    fn pin_limit(&self, list: List) -> usize {
        let most = self.most_pins();
        let fits = self.scroll_of(list).and_then(|scroll| {
            let height = f32::from(scroll.0.borrow().last_item_size?.item.height);
            Some((height * SHARE / list_commands::ROW) as usize)
        });
        most.min(fits.unwrap_or(most))
    }

    /// Give a list the rows that stay at its top.
    pub(super) fn pinned(
        &self,
        list: List,
        rows: UniformList,
        cx: &mut Context<Self>,
    ) -> UniformList {
        let Some(scroll) = self.scroll_of(list).filter(|_| self.pins_on()) else {
            return rows;
        };
        // A row that comes into view stands below them.
        let goal = scroll.0.borrow().deferred_scroll_to_item;
        if let Some(mut goal) = goal
            && goal.offset == 0
            && matches!(goal.strategy, ScrollStrategy::Nearest | ScrollStrategy::Top)
        {
            let around = self.rows_around(list, goal.item_index);
            goal.offset = around.min(self.pin_limit(list));
            scroll.0.borrow_mut().deferred_scroll_to_item = Some(goal);
        }
        rows.with_decoration(Layer {
            app: cx.weak_entity(),
            list,
            most: self.most_pins(),
        })
    }

    fn pin_layer(
        &mut self,
        list: List,
        room: Room,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let pins = room.pins(&|row| self.depth(list, row));
        let focus = self.lists.pins.focus_for(list, cx);
        let focused = focus.is_focused(w);
        let Some(last) = pins.last() else {
            self.lists.pins.keep(list, None);
            if focused && let Some(focus) = self.focus_of(list) {
                w.defer(cx, move |w, cx| w.focus(&focus, cx));
            }
            return None;
        };
        let height = px(last.top + room.row);
        self.lists.pins.keep(
            list,
            Some(Shown {
                rows: pins.iter().map(|pin| pin.row).collect(),
                area: Bounds::new(bounds.origin, size(bounds.size.width, height)),
            }),
        );
        let at = self.lists.pins.at.min(pins.len() - 1);
        self.lists.pins.at = self.focused_pins(w).map_or(0, |_| at);
        let look = self.pin_look(list, cx);
        let mut layer = div()
            .id("tree-pins")
            .rows("Rows at the Top", pins.len())
            .h(height)
            .block_mouse_except_scroll()
            .track_focus(&focus)
            // A click gives the list the keyboard.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .bg(rgb(look.back))
            .shadow_sm()
            .when_some(look.edge, |s, edge| s.border_b_1().border_color(rgb(edge)));
        self.lists.pins.drawing = true;
        // The outer rows cover the last one while it leaves.
        for (ix, pin) in pins.iter().enumerate().rev() {
            let marked = focused && self.lists.pins.at == ix;
            layer = layer.child(
                div()
                    .absolute()
                    .top(px(pin.top))
                    .left_0()
                    .w_full()
                    .h(px(room.row))
                    .bg(rgb(look.back))
                    .children(
                        self.pinned_row(list, pin.row, w, cx)
                            .map(|row| row.when(marked, |s| s.aria_active_descendant())),
                    )
                    .when(marked, |s| {
                        s.child(
                            div()
                                .absolute()
                                .inset_0()
                                .border_1()
                                .border_color(rgb(look.accent)),
                        )
                    }),
            );
        }
        self.lists.pins.drawing = false;
        Some(layer)
    }

    /// The list whose rows at the top have the keyboard.
    pub(super) fn focused_pins(&self, w: &Window) -> Option<List> {
        let mut all = self.lists.pins.focus.iter();
        all.find(|(_, focus)| focus.is_focused(w))
            .map(|(list, _)| *list)
    }

    /// Whether the row is one of those at the top.
    pub(super) fn is_pinned(&self, list: List, row: usize) -> bool {
        self.pins_on() && self.lists.pins.rows(list).contains(&row)
    }

    /// Go to the place of a row in its list.
    fn leave_pins(&mut self, list: List, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.go_to_line(list, row);
        let above = self.rows_around(list, row).min(self.pin_limit(list));
        if let Some(scroll) = self.scroll_of(list) {
            scroll.scroll_to_item_strict_with_offset(row, ScrollStrategy::Top, above);
        }
        if let Some(focus) = self.focus_of(list) {
            w.focus(&focus, cx);
        }
        cx.notify();
    }

    /// A click on a row at the top goes to its place instead.
    pub(super) fn takes_pinned(
        &mut self,
        list: List,
        row: usize,
        event: &ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = self.lists.pins.shown(list);
        let hit = matches!(event, ClickEvent::Mouse(_))
            && self.is_pinned(list, row)
            && shown.is_some_and(|shown| shown.area.contains(&event.position()));
        if hit {
            self.leave_pins(list, row, w, cx);
        }
        hit
    }

    pub(super) fn pins_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(list) = self.focused_pins(w) else {
            return false;
        };
        let key = &event.keystroke;
        let id = keys(cx.platform_info().os).find(|(_, keys)| {
            Keystroke::parse(keys)
                .is_ok_and(|wanted| wanted.key == key.key && wanted.modifiers == key.modifiers)
        });
        if let Some((id, _)) = id {
            return !self.takes_key(id, key, w, cx) && self.pins_command(id, w, cx);
        }
        let rows = self.lists.pins.rows(list);
        match key.key.as_str() {
            _ if key.modifiers.modified() => return false,
            "up" => self.lists.pins.at = self.lists.pins.at.saturating_sub(1),
            "down" | "right" if self.lists.pins.at + 1 < rows.len() => self.lists.pins.at += 1,
            "down" | "right" => {
                if let Some(row) = rows.last().copied() {
                    self.leave_pins(list, row + 1, w, cx);
                }
            }
            "tab" => return false,
            _ => {
                // The other keys are for the list.
                if let Some(focus) = self.focus_of(list) {
                    w.focus(&focus, cx);
                }
                return false;
            }
        }
        cx.notify();
        true
    }

    pub(super) fn toggle_pins(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let list = self.focused_pins(w);
        if let Some(focus) = list.and_then(|list| self.focus_of(list)) {
            w.focus(&focus, cx);
        }
        let on = !self.pins_on();
        self.set_preference(false, ENABLED, json!(on), cx);
    }

    /// Close the row at its own place, where the rest of the list can follow.
    pub(super) fn fold_pinned(
        &mut self,
        list: List,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_pins(list, row, w, cx);
        self.press_in_list(list, "left", w, cx);
    }

    pub(super) fn pins_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(list) = self.focused_pins(w) else {
            return false;
        };
        let Some(row) = self.lists.pins.rows(list).get(self.lists.pins.at).copied() else {
            return false;
        };
        match id {
            COLLAPSE => self.fold_pinned(list, row, w, cx),
            _ => self.leave_pins(list, row, w, cx),
        }
        true
    }
}

pub(super) fn handles(id: &str) -> bool {
    matches!(id, COLLAPSE | SELECT | EXPAND)
}

/// What the keys do with a row at the top.
pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    [(COLLAPSE, "left"), (SELECT, "enter"), (EXPAND, "space")]
        .into_iter()
        .chain(
            [(COLLAPSE, "cmd-up"), (SELECT, "cmd-down")]
                .into_iter()
                .filter(move |_| mac),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    // a > b > (c, d), a > e, f > g
    const TREE: [usize; 7] = [0, 1, 2, 2, 1, 0, 1];

    fn at(scroll: f32) -> Vec<(usize, f32)> {
        of(scroll, 1000., 7)
    }

    fn of(scroll: f32, height: f32, most: usize) -> Vec<(usize, f32)> {
        let room = Room {
            count: TREE.len(),
            scroll,
            height,
            row: 10.,
            most,
        };
        let pins = room.pins(&|row| TREE[row]);
        pins.into_iter().map(|pin| (pin.row, pin.top)).collect()
    }

    #[test]
    fn folders_stay_while_something_inside_is_visible() {
        assert_eq!(at(0.), []);
        assert_eq!(at(1.), [(0, 0.), (1, 10.)]);
        assert_eq!(at(10.), [(0, 0.), (1, 10.)]);
        // Row e pushes b away, and f pushes a away.
        assert_eq!(at(25.), [(0, 0.), (1, 5.)]);
        assert_eq!(at(35.), [(0, 0.)]);
        assert_eq!(at(45.), [(0, -5.)]);
        // f is at its own place.
        assert_eq!(at(50.), []);
        assert_eq!(at(52.), [(5, 0.)]);
        assert_eq!(at(60.), [(5, 0.)]);
    }

    #[test]
    fn there_are_never_too_many() {
        assert_eq!(of(10., 1000., 1), [(0, 0.)]);
        // A list keeps most of its height for its own rows.
        assert_eq!(of(10., 40., 7), [(0, 0.)]);
        assert_eq!(of(10., 20., 7), []);
        assert_eq!(of(100., 1000., 7), []);
    }

    #[test]
    fn a_row_knows_what_is_around_it() {
        let depth = |row: usize| TREE[row];
        let parents: Vec<_> = (0..7).map(|row| parent(row, &depth)).collect();
        assert_eq!(
            parents,
            [None, Some(0), Some(1), Some(1), Some(0), None, Some(5)]
        );
        assert_eq!(below(3, None, &depth), Some(0));
        assert_eq!(below(3, Some(0), &depth), Some(1));
        assert_eq!(below(3, Some(1), &depth), Some(3));
        assert_eq!(below(4, Some(1), &depth), None);
    }

    #[test]
    fn each_key_has_a_command() {
        for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
            for (id, _) in keys(os) {
                assert!(handles(id));
                assert!(COMMANDS.iter().any(|(name, ..)| *name == id), "{id}");
            }
        }
        assert!(COMMANDS.iter().any(|(name, ..)| *name == TOGGLE));
    }
}
