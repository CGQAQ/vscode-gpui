//! Entries of a list setting change their places when they are dragged.
use super::*;
use carry::Ghost;
use settings::{Action::Member, collection::Command};
use tree_drag::Preview;

struct EntryDrag {
    owner: gpui::EntityId,
    /// The setting that it belongs to.
    key: String,
    at: usize,
}

pub(super) fn entry(
    line: Stateful<Div>,
    key: &str,
    at: usize,
    value: String,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let owner = cx.entity_id();
    let drag = EntryDrag {
        owner,
        key: key.to_owned(),
        at,
    };
    let line = line.on_drag(drag, move |_, offset, w, cx| {
        let name = cx.new(|_| Preview(value.clone()));
        cx.new(|_| Ghost::new(name, offset, w))
    });
    let back = theme::line(cx, "list.dropBackground");
    let key = key.to_owned();
    line.can_drop(move |drag, _, _| {
        let drag = drag.downcast_ref::<EntryDrag>();
        drag.is_some_and(|drag| drag.owner == owner && drag.key == key && drag.at != at)
    })
    .drag_over::<EntryDrag>(move |s, _, _, _| s.bg(back))
    .on_drop(cx.listener(move |app, drag: &EntryDrag, w, cx| {
        app.preference_action(Member(Command::Move(drag.at, at)), w, cx);
    }))
}
