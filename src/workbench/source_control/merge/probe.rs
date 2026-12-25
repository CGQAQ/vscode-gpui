//! What the desktop checks look at.
use super::*;
use gpui::{App, Pixels, Point, point, px};

impl Workbench {
    /// What a click on **Ignore** does.
    pub(in crate::workbench) fn ignore_in_front(
        &mut self,
        ix: usize,
        side: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(merge) = self.active_merge() else {
            return;
        };
        let (key, model) = (merge.key(), Rc::downgrade(&merge.panes.sight.model));
        self.run_merge_action(key, &model, ix, Act::Ignore(side), w, cx);
    }
}

impl MergeEditor {
    pub(in crate::workbench) fn editor(&self, ix: usize) -> &Entity<EditorState> {
        &self.panes.editors[ix]
    }

    pub(in crate::workbench) fn handled(&self, ix: usize) -> [bool; 2] {
        self.model().handled[ix]
    }

    /// How large a part of the window is, along the columns or the rows.
    pub(in crate::workbench) fn part(&self, rows: bool, ix: usize) -> f32 {
        let (axis, size) = self.axis(rows);
        self.parts(axis)[ix] * size
    }

    fn axis(&self, rows: bool) -> (sizes::Axis, f32) {
        let size = self.panes.area.get().size;
        match rows {
            true => (sizes::Axis::Rows, f32::from(size.height)),
            false => (sizes::Axis::Columns, f32::from(size.width)),
        }
    }

    /// Where the mouse gets hold of an edge between two editors.
    pub(in crate::workbench) fn edge_at(&self, rows: bool, ix: usize) -> Point<Pixels> {
        let (axis, size) = self.axis(rows);
        let along = self.parts(axis)[..=ix].iter().sum::<f32>() * size;
        let area = self.panes.area.get().origin;
        area + match rows {
            true => point(px(60.), px(along)),
            false => point(px(along), px(60.)),
        }
    }

    /// Which algorithm has found the changes.
    pub(in crate::workbench) fn advanced(&self) -> bool {
        self.model().advanced
    }

    pub(in crate::workbench) fn open_conflicts(&self) -> usize {
        self.model().open_count()
    }

    /// Whether the letters that are different in the result are known.
    pub(in crate::workbench) fn compared(&self) -> bool {
        self.model().found.iter().all(|hunk| !hunk.marks.is_empty())
    }

    /// The lines of a place in an editor.
    pub(in crate::workbench) fn place(&self, editor: usize, ix: usize) -> std::ops::Range<usize> {
        self.panes.sight.places[editor][ix].clone()
    }

    /// The editor that commands work with.
    pub(in crate::workbench) fn last(&self) -> usize {
        self.panes.last.get()
    }

    pub(in crate::workbench) fn active_place(&self) -> Option<usize> {
        self.active()
    }

    /// The texts in the row above a place.
    pub(in crate::workbench) fn actions(&self, editor: usize, ix: usize) -> Vec<String> {
        let list = match editor {
            RESULT => actions::of_result(self.model(), ix, &self.titles),
            side => actions::of_side(self.model(), ix, side, &self.titles),
        };
        list.into_iter().map(|action| action.text).collect()
    }

    /// Where a line is on the screen, by the calculation of the drawing and
    /// by the editor itself.
    pub(in crate::workbench) fn line_top(
        &self,
        editor: usize,
        line: usize,
        cx: &App,
    ) -> [Option<Pixels>; 2] {
        let state = self.panes.editors[editor].read(cx);
        [
            paint::line_top(state, line),
            state.row_bounds(line).map(|row| row.top()),
        ]
    }

    /// The start of the row above a place.
    pub(in crate::workbench) fn action_at(
        &self,
        editor: usize,
        ix: usize,
        cx: &App,
    ) -> Point<Pixels> {
        let state = self.panes.editors[editor].read(cx);
        let line = self.place(editor, ix).start;
        let gap = self.panes.sight.gap(editor, line);
        let height = state.line_height().unwrap();
        let top = paint::line_top(state, line).unwrap();
        point(
            state.input_bounds().left() + state.line_number_width() + px(20.),
            top - height * ((gap.commands + gap.fill) as f32 - 0.5),
        )
    }
}
