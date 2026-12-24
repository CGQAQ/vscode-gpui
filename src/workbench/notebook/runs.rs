//! One list of steps for a whole notebook, with what was typed in its cells.
//! Usually each cell has a list of its own, and the notebook one for changes
//! to its cells.
use super::*;
use arrange::{History, Step};
use options::Reveal;

pub(super) const PER_CELL: &str = "notebook.undoRedoPerCell";

/// What was typed in one cell before something else changed. Its editor knows
/// the steps in between.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    handle: u64,
    before: SharedString,
    after: SharedString,
}

impl History {
    fn list(&mut self, undo: bool) -> &mut Vec<Step> {
        match undo {
            true => &mut self.done,
            false => &mut self.undone,
        }
    }

    /// The cell whose text the next step changes. Nothing if that is a change
    /// to the list of cells.
    fn next_run(&self, undo: bool) -> Option<u64> {
        let steps = if undo { &self.done } else { &self.undone };
        Some(steps.last()?.run.as_ref()?.handle)
    }

    /// A text got an edit. It belongs to the last step if that is about the
    /// same cell.
    fn typed(&mut self, handle: u64, before: &SharedString, after: &SharedString) {
        self.undone.clear();
        let run = self.done.last_mut().and_then(|step| step.run.as_mut());
        match run.filter(|run| run.handle == handle && run.after == *before) {
            Some(run) => run.after = after.clone(),
            None => self.done.push(Step::typed(Run {
                handle,
                before: before.clone(),
                after: after.clone(),
            })),
        }
    }

    /// An editor took back a part of a run, or did it again.
    fn replayed(&mut self, handle: u64, from: &SharedString, to: &SharedString, undo: bool) {
        if self.next_run(undo) != Some(handle) {
            return;
        }
        let Some(mut run) = self.list(undo).pop().and_then(|step| step.run) else {
            return;
        };
        let end = if undo {
            &mut run.after
        } else {
            &mut run.before
        };
        end.clone_from(to);
        if run.before != run.after {
            self.list(undo).push(Step::typed(run));
        }
        let other = self.list(!undo);
        let last = other.last_mut().and_then(|step| step.run.as_mut());
        let (before, after) = if undo { (to, from) } else { (from, to) };
        match last {
            Some(run) if undo && run.handle == handle && run.before == *after => {
                run.before.clone_from(before);
            }
            Some(run) if !undo && run.handle == handle && run.after == *before => {
                run.after.clone_from(after);
            }
            _ => other.push(Step::typed(Run {
                handle,
                before: before.clone(),
                after: after.clone(),
            })),
        }
    }

    /// Only changes to the list of cells stay.
    fn forget_runs(&mut self) {
        self.done.retain(|step| step.run.is_none());
        self.undone.retain(|step| step.run.is_none());
    }
}

impl Workbench {
    /// Whether the cells of a notebook have their steps in one list.
    pub(super) fn shares_steps(&mut self, ix: usize) -> bool {
        let shares = self.settings.get(PER_CELL, "") == false;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return false;
        };
        let shares = shares && !book.is_interactive();
        if !shares {
            book.history.forget_runs();
        }
        shares
    }

    /// The text of a cell changed, by an edit or by a step of its editor.
    pub(super) fn note_run(
        &mut self,
        ix: usize,
        (old, new): (&SharedString, &SharedString),
        is_replayed: bool,
    ) {
        if old == new || !self.shares_steps(ix) {
            return;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let Some(editor) = book.text().map(|doc| doc.editor.clone()) else {
            return;
        };
        let cell = book.cells.iter().find(|cell| cell.editor == editor);
        let Some(handle) = cell.map(|cell| cell.handle) else {
            return;
        };
        // Other steps with several cells count as one already.
        if book.session.is_some() || book.replaying > 0 {
            return;
        }
        match is_replayed {
            true => book.history.replayed(handle, old, new, book.undoing),
            false => book.history.typed(handle, old, new),
        }
    }

    /// Take back the last change in any cell, or do it again.
    pub(super) fn replay_shared(&mut self, undo: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        book.undoing = undo;
        let index = loop {
            let Some(handle) = book.history.next_run(undo) else {
                let ix = self.active;
                if !self.replays_linked(ix, undo, w, cx) {
                    self.replay_cells(ix, undo, w, cx);
                }
                return;
            };
            if let Some(index) = book.cells.iter().position(|cell| cell.handle == handle) {
                break index;
            }
            book.history.list(undo).pop();
        };
        book.unfold_to(index);
        let from_list = !book.in_text;
        let cell = &mut book.cells[index];
        let shown = cell.show_text();
        let (editor, handle) = (cell.editor.clone(), cell.handle);
        let old = editor.read(cx).value();
        book.replaying += 1;
        let (id, app) = (book.id.clone(), cx.weak_entity());
        cx.notify();
        w.defer(cx, move |w, cx| {
            let focus = editor.focus_handle(cx);
            if !focus.is_rendered(w) {
                w.draw(cx).clear(cx);
            }
            replays::dispatch(&app, &editor, undo, w, cx);
            let is_done = editor.read(cx).value() != old;
            let _ = app.update(cx, |app, cx| {
                app.end_replay(&id);
                let Some(book) = app.book().filter(|book| book.id == id) else {
                    return;
                };
                let index = book.cells.iter().position(|cell| cell.handle == handle);
                if !is_done {
                    // The editor has forgotten this step.
                    book.history.list(undo).pop();
                    return app.replay_shared(undo, w, cx);
                }
                match index {
                    Some(index) if from_list => {
                        book.choose(index);
                        app.settle_run(cx);
                    }
                    Some(index) => book.cells[index].hide_text(shown),
                    None => {}
                }
                cx.notify();
            });
        });
    }

    /// Show the cell that a step has changed. The keyboard stays in the list.
    fn settle_run(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        book.reveal(Reveal::Whole);
        let mut events = book.look_events();
        events.push(book.selection_event());
        for event in events {
            self.send(event);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(steps: &[Step]) -> Vec<(u64, &str, &str)> {
        let runs = steps.iter().map(|step| step.run.as_ref().unwrap());
        runs.map(|run| (run.handle, run.before.as_ref(), run.after.as_ref()))
            .collect()
    }

    #[test]
    fn cells_take_turns_in_one_list() {
        let mut history = History::default();
        for (handle, before, after) in
            [(1, "", "a"), (1, "a", "ab"), (2, "", "x"), (1, "ab", "abc")]
        {
            history.typed(handle, &before.into(), &after.into());
        }
        let all = [(1, "", "ab"), (2, "", "x"), (1, "ab", "abc")];
        assert_eq!(runs(&history.done), all);
        assert_eq!(history.next_run(true), Some(1));
        history.replayed(1, &"abc".into(), &"ab".into(), true);
        history.replayed(2, &"x".into(), &"".into(), true);
        // The editor needs two steps for what is one run here.
        history.replayed(1, &"ab".into(), &"a".into(), true);
        assert_eq!(runs(&history.done), [(1, "", "a")]);
        assert_eq!(history.next_run(false), Some(1));
        history.replayed(1, &"a".into(), &"".into(), true);
        assert!(history.done.is_empty());
        let back = [(1, "ab", "abc"), (2, "", "x"), (1, "", "ab")];
        assert_eq!(runs(&history.undone), back);

        history.replayed(1, &"".into(), &"a".into(), false);
        assert_eq!(runs(&history.undone)[2], (1, "a", "ab"));
        history.replayed(1, &"a".into(), &"ab".into(), false);
        assert_eq!(runs(&history.done), [(1, "", "ab")]);
        assert_eq!(history.next_run(false), Some(2));
        // A step of another cell is not the next one here.
        history.replayed(1, &"ab".into(), &"abc".into(), false);
        assert_eq!(history.undone.len(), 2);
        // An edit ends what could be done again.
        history.typed(3, &"".into(), &"z".into());
        assert_eq!(history.next_run(false), None);
        assert_eq!(runs(&history.done), [(1, "", "ab"), (3, "", "z")]);
        history.forget_runs();
        assert!(history.done.is_empty());
    }
}
