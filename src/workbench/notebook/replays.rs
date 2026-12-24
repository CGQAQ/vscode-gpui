//! Undo steps in editors that don't have the keyboard. Only an action reaches
//! the steps of an editor, and only while it is on the page.
use super::*;
use document::{Ranges, Tracked};
use gpui::{App, WeakEntity};
use gpui_kit::component::input::{Redo, Undo};
use look::Look;

/// How many steps can lead to a text.
const MOST: usize = 500;

/// What an editor should have again.
pub(super) struct Goal {
    pub editor: Entity<EditorState>,
    pub text: SharedString,
    pub cursors: Option<Ranges>,
    /// How the cell looked before it had to show its text.
    pub look: Option<Look>,
}

impl Goal {
    fn is_reached(&self, cx: &App) -> bool {
        self.editor.read(cx).value() == self.text
    }
}

impl Cell {
    /// Show the source for a moment, so that its editor is on the page. Returns
    /// how the cell was.
    pub(super) fn show_text(&mut self) -> Look {
        let look = self.look;
        self.look.input = false;
        self.look.editing |= self.markup;
        look
    }

    pub(super) fn hide_text(&mut self, look: Look) {
        self.look.input = look.input;
        self.look.editing = look.editing;
    }
}

impl Workbench {
    /// Undo or redo in editors of a notebook until each has its text.
    pub(super) fn replay_texts(
        &mut self,
        id: &str,
        goals: Vec<Goal>,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if goals.is_empty() {
            return;
        }
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        if let Tab::Notebook(book) = &mut self.tabs[ix] {
            book.replaying += 1;
        }
        let (app, id) = (cx.weak_entity(), id.to_owned());
        w.defer(cx, move |w, cx| step(app, id, goals, undo, MOST, w, cx));
    }

    pub(super) fn end_replay(&mut self, id: &str) {
        if let Some(ix) = self.notebook_by_id(id)
            && let Tab::Notebook(book) = &mut self.tabs[ix]
        {
            book.replaying = book.replaying.saturating_sub(1);
        }
    }

    fn cell_of_goal(&mut self, id: &str, goal: &Goal) -> Option<&mut Cell> {
        let ix = self.notebook_by_id(id)?;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return None;
        };
        book.cells
            .iter_mut()
            .find(|cell| cell.editor == goal.editor)
    }

    /// Write a text that no step leads to, as in a cell of a folded section.
    fn write_goal(&mut self, goal: &Goal, w: &mut Window, cx: &mut Context<Self>) {
        let old = goal.editor.read(cx).value();
        let edits = Tracked::between(&old, &goal.text);
        let cursors = edits.follow(&goal.editor.read(cx).selections());
        let keep = tracked::Keep::Offset;
        self.edit_text(&goal.editor, &edits, &goal.text, cursors, keep, w, cx);
    }
}

/// Let an editor undo or redo its step. Its keys only tell the workbench about
/// it while it has the keyboard.
pub(super) fn dispatch(
    app: &WeakEntity<Workbench>,
    editor: &Entity<EditorState>,
    undo: bool,
    w: &mut Window,
    cx: &mut App,
) {
    let focus = editor.focus_handle(cx);
    if !focus.is_focused(w) {
        let _ = app.update(cx, |app, cx| app.before_replay(editor, undo, w, cx));
    }
    match undo {
        true => focus.dispatch_action(&Undo, w, cx),
        false => focus.dispatch_action(&Redo, w, cx),
    }
}

fn step(
    app: WeakEntity<Workbench>,
    id: String,
    mut goals: Vec<Goal>,
    undo: bool,
    left: usize,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(goal) = goals.last_mut() else {
        let _ = app.update(cx, |app, _| app.end_replay(&id));
        return;
    };
    let mut left = left;
    if !goal.is_reached(cx) {
        let old = goal.editor.read(cx).value();
        let focus = goal.editor.focus_handle(cx);
        if goal.look.is_none() && !focus.is_rendered(w) {
            let look = app.update(cx, |app, cx| {
                cx.notify();
                Some(app.cell_of_goal(&id, goal)?.show_text())
            });
            goal.look = look.ok().flatten();
            w.draw(cx).clear(cx);
        }
        dispatch(&app, &goal.editor, undo, w, cx);
        left -= 1;
        if left == 0 || goal.editor.read(cx).value() == old {
            left = 0;
            let _ = app.update(cx, |app, cx| app.write_goal(goal, w, cx));
        }
    }
    if left == 0 || goal.is_reached(cx) {
        if let Some(cursors) = goal.cursors.clone() {
            let editor = &goal.editor;
            editor.update(cx, |state, cx| state.set_selections(cursors, cx));
        }
        if let Some(look) = goal.look {
            let _ = app.update(cx, |app, cx| {
                if let Some(cell) = app.cell_of_goal(&id, goal) {
                    cell.hide_text(look);
                }
                cx.notify();
            });
        }
        goals.pop();
        left = MOST;
    }
    // Each step reports its change before the next one.
    w.defer(cx, move |w, cx| step(app, id, goals, undo, left, w, cx));
}
