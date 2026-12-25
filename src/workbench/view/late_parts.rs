//! While a view is dragged over the editors, the closed panel or the closed
//! second side bar opens as soon as the mouse is near its place for a moment.
use super::carry::Carry;
use super::*;
use crate::workbench::panel_position::Position;
use gpui::{DragMoveEvent, Task};
use std::time::Duration;
use view_locations::Side;

const NEAR: f32 = 100.;
const WAIT: Duration = Duration::from_millis(200);

/// The side that the mouse is near to, once sideways and once upright.
#[derive(Default)]
pub(in crate::workbench) struct Near([Option<(Position, Task<()>)>; 2]);

/// The sides that are near to a place in the editors.
fn sides(at: [f32; 2], size: [f32; 2]) -> [Option<Position>; 2] {
    if !(0. ..size[0]).contains(&at[0]) || !(0. ..size[1]).contains(&at[1]) {
        return [None; 2];
    }
    let ends = |axis: usize| [at[axis] < NEAR, at[axis] > size[axis] - NEAR];
    let sideways = match ends(0) {
        [_, true] => Some(Position::Right),
        [left, _] => left.then_some(Position::Left),
    };
    let upright = match ends(1) {
        [true, _] => Some(Position::Top),
        [_, bottom] => bottom.then_some(Position::Bottom),
    };
    [sideways, upright]
}

impl Workbench {
    pub(super) fn parts_open_late(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.carried(cx)?;
        let moved = cx.listener(|app, event: &DragMoveEvent<Carry>, w, cx| {
            let area = app.panel_layout(w);
            let at = event.event.position;
            let at = [
                f32::from(at.x) - area.origin[0],
                f32::from(at.y) - area.origin[1],
            ];
            app.near(sides(at, area.editor), w, cx);
        });
        Some(div().absolute().size_0().on_drag_move(moved))
    }

    fn near(&mut self, sides: [Option<Position>; 2], w: &Window, cx: &mut Context<Self>) {
        let known = &mut self.view_locations.panes.near.0;
        for (known, side) in known.iter_mut().zip(sides) {
            if known.as_ref().map(|(side, _)| *side) == side {
                continue;
            }
            *known = side.map(|side| {
                let open = cx.spawn_in(w, async move |app, cx| {
                    cx.background_executor().timer(WAIT).await;
                    let _ = app.update_here(cx, |app, w, cx| {
                        if app.carried(cx).is_some() {
                            app.open_part_at(side, w, cx);
                        }
                    });
                });
                (side, open)
            });
        }
    }

    fn open_part_at(&mut self, place: Position, w: &mut Window, cx: &mut Context<Self>) {
        let beside = match self.side_right() {
            true => Position::Left,
            false => Position::Right,
        };
        if !self.side_open(Side::Panel) && place == self.panel_layout(w).position {
            self.snap(Side::Panel, true, w, cx);
        } else if !self.side_open(Side::Secondary) && place == beside {
            self.snap(Side::Secondary, true, w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Position::{Bottom, Left, Right, Top};

    #[test]
    fn corners_are_near_to_two_sides() {
        let size = [600., 400.];
        assert_eq!(sides([300., 200.], size), [None; 2]);
        assert_eq!(sides([99., 200.], size), [Some(Left), None]);
        assert_eq!(sides([501., 301.], size), [Some(Right), Some(Bottom)]);
        assert_eq!(sides([300., 20.], size), [None, Some(Top)]);
        assert_eq!(sides([-1., 20.], size), [None; 2]);
        // Little room is near to both.
        assert_eq!(sides([60., 60.], [150., 150.]), [Some(Right), Some(Top)]);
    }
}
