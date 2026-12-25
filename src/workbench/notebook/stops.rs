//! What a debugger does in a notebook: its programs stop in cells, and boxes
//! open below their lines.
use super::*;
use gpui_kit::component::input::RopeExt as _;
use std::collections::HashSet;

impl Notebook {
    /// The program waits in the cells with these addresses.
    pub(in crate::workbench) fn pause(&mut self, keys: &HashSet<PathBuf>) {
        for cell in &mut self.cells {
            let key = cell.doc.source();
            cell.paused |= cell.running && key.is_some_and(|key| keys.contains(key));
        }
    }

    /// The text that debuggers know: that of the cell in which the user works,
    /// or of the chosen one.
    pub(in crate::workbench) fn source_text(&self) -> Option<&Document> {
        let doc = self.text().or_else(|| self.active_text());
        doc.filter(|doc| doc.source().is_some())
    }

    /// The number of the cell with this editor.
    pub(in crate::workbench) fn cell_with(&self, editor: &Entity<EditorState>) -> Option<u64> {
        let mut cells = self.cells.iter();
        let cell = cells.find(|cell| cell.editor == *editor)?;
        Some(cell.handle)
    }

    /// Scroll the page until a line of a cell and some rows below it are there.
    pub(in crate::workbench) fn show_below(
        &mut self,
        editor: &Entity<EditorState>,
        line: usize,
        rows: usize,
        cx: &App,
    ) {
        if let Some(cell) = self.cell_with(editor) {
            let text = editor.read(cx).text();
            let line = line.min(text.lines_len().saturating_sub(1));
            self.show_rows(cell, text.line_start_offset(line), rows);
        }
    }
}
