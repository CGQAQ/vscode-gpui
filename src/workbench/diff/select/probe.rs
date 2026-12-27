//! What is selected in a comparison, for the desktop workflows.
use super::*;

impl DiffEditor {
    /// The selected text, and whether it is in the original side.
    pub(in crate::workbench) fn selected_text(&self, cx: &App) -> (bool, String) {
        let side = self.state.side.get();
        let live = self.right_on(side).map(|right| right.editor.read(cx));
        let ranges = match live {
            Some(editor) => editor.selections(),
            None => self.selections(side, cx),
        };
        let text = match live {
            Some(editor) => editor.text(),
            None => self.chosen_text().expect("texts").editor.read(cx).text(),
        };
        let parts = ranges.into_iter();
        let parts = parts.map(|(range, _)| text.slice(range).to_string());
        (side == Side::Old, parts.collect::<Vec<_>>().join("|"))
    }

    /// The cursors as lines and bytes, the first one before the others.
    pub(in crate::workbench) fn carets(&self, cx: &App) -> Vec<(usize, usize)> {
        let text = self.chosen_text().expect("texts").editor.read(cx).text();
        let selections = self.selections(self.state.side.get(), cx);
        let heads = selections.iter().map(|selection| ends(selection).1);
        let places = heads.map(|at| text.offset_to_point(at));
        places.map(|at| (at.row, at.column)).collect()
    }

    /// The middle of the number of a line in sight.
    pub(in crate::workbench) fn number(&self, old: bool, line: usize) -> Option<Point<Pixels>> {
        let side = if old { Side::Old } else { Side::New };
        let strips = self.state.strips.borrow();
        let mut mine = strips.iter().filter(|strip| strip.side == side);
        let strip = mine.find(|strip| strip.line == line)?;
        let left = self.state.area(side).left();
        Some(point(left + px(12.), strip.area.center().y))
    }

    /// The first and the last line of a side in sight.
    pub(in crate::workbench) fn in_sight(&self, old: bool) -> (usize, usize) {
        let side = if old { Side::Old } else { Side::New };
        let strips = self.state.strips.borrow();
        let lines = strips.iter().filter(|strip| strip.side == side);
        let lines = lines.map(|strip| strip.line);
        (lines.clone().min().unwrap(), lines.max().unwrap())
    }

    /// How far the texts are scrolled to the side.
    pub(in crate::workbench) fn across(&self) -> f32 {
        f32::from(self.state.horizontal.get())
    }

    /// The bottom edge of the texts.
    pub(in crate::workbench) fn bottom(&self) -> Pixels {
        self.state.select.frame.get().bottom()
    }
}

impl Workbench {
    /// The comparison that commands are about, alone or in a list.
    pub(in crate::workbench) fn compared(&self) -> Option<&DiffEditor> {
        self.front_comparison()
    }
}
