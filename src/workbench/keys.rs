//! Keys that the workbench takes before an editor does, in the main window, a
//! separate one and the cells of a notebook.
use super::*;
use gpui::{App, InteractiveElement, WeakEntity};
use gpui_kit::component::input;
use std::{cell::Cell, rc::Rc};

type Take = fn(&mut Workbench, &Entity<EditorState>, &mut Window, &mut Context<Workbench>) -> bool;

pub(super) struct Keys {
    owner: WeakEntity<Workbench>,
    editor: Entity<EditorState>,
    /// The workbench sends a key itself and cannot be asked about it.
    sent: Rc<Cell<bool>>,
}

impl Keys {
    pub(super) fn new(owner: WeakEntity<Workbench>, editor: &Entity<EditorState>) -> Self {
        Self {
            owner,
            editor: editor.clone(),
            sent: Rc::default(),
        }
    }

    pub(super) fn handler<A: 'static>(
        &self,
        take: Take,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static + use<A> {
        let (owner, editor, sent) = (self.owner.clone(), self.editor.clone(), self.sent.clone());
        move |_, w, cx| {
            let taken = !sent.get()
                && editor.focus_handle(cx).is_focused(w)
                && owner
                    .update(cx, |app, cx| take(app, &editor, w, cx))
                    .unwrap_or(false);
            if taken {
                cx.stop_propagation();
            } else {
                cx.propagate();
            }
        }
    }

    /// Keys that change indentation, delete, move the cursor or end a selection.
    pub(super) fn typing<T: InteractiveElement>(&self, area: T) -> T {
        use gpui_kit::base::actions::{SelectLeft, SelectRight};
        use input::{
            Backspace, Delete, Escape, Indent, IndentInline, MoveLeft, MoveRight, Outdent,
            OutdentInline,
        };
        area.capture_action(self.handler::<IndentInline>(Workbench::tab_key))
            .capture_action(self.handler::<OutdentInline>(Workbench::back_tab_key))
            .capture_action(self.handler::<Indent>(Workbench::indent_lines))
            .capture_action(self.handler::<Outdent>(Workbench::outdent))
            .capture_action(self.handler::<Backspace>(Workbench::backspace))
            .capture_action(self.handler::<Delete>(Workbench::delete))
            .capture_action(self.handler::<MoveLeft>(Workbench::step_left))
            .capture_action(self.handler::<MoveRight>(Workbench::step_right))
            .capture_action(self.handler::<SelectLeft>(Workbench::select_left))
            .capture_action(self.handler::<SelectRight>(Workbench::select_right))
            .capture_action(self.handler::<Escape>(Workbench::leave_cursors))
            // The editor closes its own lists, hovers and hints before.
            .on_action(self.handler::<Escape>(Workbench::leave_selection))
    }

    /// All keys of an editor that has none of its own.
    pub(super) fn all<T: InteractiveElement>(&self, area: T) -> T {
        let enter = self.handler(|app, editor, w, cx| {
            app.extension_enter(editor, w, cx) || app.enter(editor, w, cx)
        });
        self.typing(area)
            .capture_action(move |key: &input::Enter, w, cx| {
                if key.secondary {
                    cx.propagate();
                } else {
                    enter(key, w, cx);
                }
            })
            .capture_action(self.handler::<input::Undo>(Workbench::undoes))
            .capture_action(self.handler::<input::Redo>(Workbench::redoes))
    }
}

impl Workbench {
    pub(super) fn keys_of(&self, editor: &Entity<EditorState>, cx: &Context<Self>) -> Keys {
        Keys {
            sent: self.sends_key.clone(),
            ..Keys::new(cx.weak_entity(), editor)
        }
    }
}
