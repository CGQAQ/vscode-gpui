//! **Ignore** changes no text, but Undo and Redo take it as a step of the
//! result.
use super::*;

/// The same place after the changes were found again.
fn step(model: &Model, ix: usize, side: usize) -> u64 {
    model.blocks[ix].base.start as u64 * 2 + side as u64
}

fn place(model: &Model, step: u64) -> Option<(usize, usize)> {
    let (line, side) = ((step / 2) as usize, (step % 2) as usize);
    let mut blocks = model.blocks.iter();
    let ix = blocks.position(|block| block.base.start == line)?;
    Some((ix, side))
}

impl Workbench {
    /// Nothing from a side is needed at a place.
    pub(super) fn ignore_side(&mut self, ix: usize, side: usize, cx: &mut Context<Self>) {
        let Some(merge) = self.active_merge() else {
            return;
        };
        let step = step(merge.model(), ix, side);
        let Some(doc) = self.tabs.get_mut(self.active).and_then(Tab::doc_mut) else {
            return;
        };
        doc.eol_history.mark_beside(step);
        // Text typed before and after this are two steps.
        (doc.editor).update(cx, |state, cx| state.set_selections(state.selections(), cx));
        self.mark_side(step, true, cx);
    }

    fn mark_side(&mut self, step: u64, ignored: bool, cx: &mut Context<Self>) -> bool {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let key = doc.map(|doc| doc.editor.entity_id().as_u64());
        let Some(merge) = key.and_then(|key| self.git_merges.get_mut(&key)) else {
            return false;
        };
        let Some((ix, side)) = place(merge.model(), step) else {
            return false;
        };
        let mut handled = merge.model().handled[ix];
        if std::mem::replace(&mut handled[side], ignored) == ignored {
            return false;
        }
        merge.panes.edit(|model| model.mark(ix, handled));
        merge.refresh(cx);
        self.pick_conflict(ix, cx);
        true
    }

    /// Take back what was ignored, or ignore it again, if that is next.
    pub(in crate::workbench) fn replay_ignored(
        &mut self,
        undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let next = |app: &mut Self| {
            let doc = app.tabs.get_mut(app.active)?.doc_mut()?;
            doc.eol_history.drop_file_steps(undo);
            doc.eol_history.take_beside(undo)
        };
        // There can be steps of a merge that has ended.
        while let Some(step) = next(self) {
            if self.mark_side(step, !undo, cx) {
                return true;
            }
        }
        false
    }

    /// The sides can't be changed, so that these keys are for the result.
    pub(in crate::workbench) fn undo_in_result(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_side = self.in_merge_side(w, cx);
        if let Some(merge) = self.active_merge().filter(|_| is_side) {
            let result = merge.panes.editors[RESULT].focus_handle(cx);
            w.focus(&result, cx);
        }
        is_side
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_finds_its_place_again() {
        let sides = ["a\nB\nc\nD\n".into(), "a\nX\nc\nY\n".into()];
        let model = Model::new("a\nb\nc\nd\n".into(), sides);
        for (ix, side) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            assert_eq!(place(&model, step(&model, ix, side)), Some((ix, side)));
        }
        assert_eq!(place(&model, 0), None);
    }
}
