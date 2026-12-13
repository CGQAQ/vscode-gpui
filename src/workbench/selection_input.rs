//! Selection changes arrive via GPUI notifications, after input dispatch.
//! Track the editor that handled the input, independently of workbench focus.
use super::*;
use gpui::{App, EntityId, MouseExitEvent, MouseMoveEvent, MouseUpEvent};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Default)]
struct State {
    serial: u64,
    key: Option<EntityId>,
    drag: Option<EntityId>,
}

#[derive(Clone, Default)]
pub(super) struct Input(Rc<Cell<State>>);

impl Input {
    pub(super) fn clear(&self) {
        self.0.set(State {
            serial: self.0.get().serial + 1,
            ..State::default()
        });
    }

    pub(super) fn source(&self, editor: &Entity<EditorState>) -> &'static str {
        let state = self.0.get();
        let id = Some(editor.entity_id());
        if state.drag == id {
            "mouse"
        } else if state.key == id {
            "keyboard"
        } else {
            "command"
        }
    }

    // A capture handler runs before the editor queues its notify. Defer
    // twice to let that notification run, even for a no-op at a boundary.
    // Never let cleanup from an earlier dispatch cancel a subsequent drag.
    fn expire(&self, cx: &mut App) {
        let serial = self.0.get().serial;
        let input = self.clone();
        cx.defer(move |cx| {
            cx.defer(move |_| {
                if input.0.get().serial == serial {
                    input.clear();
                }
            })
        });
    }

    pub(super) fn command(&self, editor: &Entity<EditorState>) {
        let state = self.0.get();
        if state.key == Some(editor.entity_id()) || state.drag == Some(editor.entity_id()) {
            self.clear();
        }
    }

    pub(super) fn key(&self, target: EntityId, cx: &mut App) {
        self.0.set(State {
            serial: self.0.get().serial + 1,
            key: Some(target),
            drag: None,
        });
        self.expire(cx);
    }

    pub(super) fn mouse(&self, target: EntityId) {
        self.0.set(State {
            serial: self.0.get().serial + 1,
            key: None,
            drag: Some(target),
        });
    }

    // Match the editor's window-wide drag routing, including autoscroll
    // outside the pane and mouse releases over a different editor.
    pub(super) fn end_gestures(&self) -> impl IntoElement + use<> {
        let input = self.clone();
        gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let up = input.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && up.0.get().drag.is_some() {
                        up.expire(cx);
                    }
                });
                let exit = input.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, _| {
                    if phase.capture() && exit.0.get().drag.is_some() {
                        exit.clear();
                    }
                });
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, _| {
                    if phase.capture() && !e.dragging() && input.0.get().drag.is_some() {
                        input.clear();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
