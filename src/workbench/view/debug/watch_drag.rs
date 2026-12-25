//! Expressions of Watch change their places when they are dragged.
use super::*;
use crate::workbench::debug::values::Trail;
use carry::Ghost;
use tree_drag::Preview;

struct WatchDrag {
    owner: gpui::EntityId,
    name: String,
}

impl Workbench {
    /// Values inside of an expression stay where they are.
    pub(super) fn drag_watch(
        &self,
        line: Stateful<Div>,
        trail: &Trail,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let owner = cx.entity_id();
        let name = trail[0].clone();
        let is_whole = trail.len() == 1;
        let line = line.when(is_whole, |s| {
            let drag = WatchDrag {
                owner,
                name: name.clone(),
            };
            s.on_drag(drag, |drag, offset, w, cx| {
                let name = cx.new(|_| Preview(drag.name.clone()));
                cx.new(|_| Ghost::new(name, offset, w))
            })
        });
        if !cx.has_active_drag() {
            return line;
        }
        let mark = theme::line(cx, "list.dropBetweenBackground");
        line.children([false, true].map(|after| {
            // Whatever comes onto a value goes to the end.
            let place = is_whole.then(|| (name.clone(), after));
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(gpui::relative(0.5))
                .map(|s| if after { s.bottom_0() } else { s.top_0() })
                .can_drop(move |drag, _, _| {
                    (drag.downcast_ref::<WatchDrag>()).is_some_and(|drag| drag.owner == owner)
                })
                .drag_over::<WatchDrag>(move |s, _, _, _| {
                    let s = s.border_color(mark);
                    match after {
                        true => s.border_b_2(),
                        false => s.border_t_2(),
                    }
                })
                .on_drop(cx.listener(move |app, drag: &WatchDrag, _, cx| {
                    let place = place.as_ref().map(|(name, after)| (&**name, *after));
                    app.debug.move_watch(&drag.name, place);
                    cx.notify();
                }))
        }))
    }
}
