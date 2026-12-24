//! What a screen reader says for the cells.
use super::*;
use crate::workbench::view::roles::{Current, words};
use gpui_kit::component::input::RopeExt;

impl Cell {
    fn name(&self, index: usize) -> String {
        let kind = match self.markup {
            true => "Markdown",
            false => &*self.language,
        };
        words([&*format!("Cell {}", index + 1), kind])
    }

    fn state(&self) -> &'static str {
        match self.success {
            _ if self.running => "running",
            Some(true) => "succeeded",
            Some(false) => "failed",
            None => "",
        }
    }
}

impl Notebook {
    /// The name of the text in a cell.
    /// The cell at the end of an interactive window is not one of the others.
    pub(super) fn name_of(&self, cell: &Cell) -> String {
        let mut cells = self.cells.iter();
        let place = cells.position(|other| other.handle == cell.handle);
        place.map_or("Input".into(), |index| cell.name(index))
    }

    /// The cell that the keys of the list are for, with its first line.
    pub(super) fn current_cell(&self, cx: &App) -> Option<Current> {
        let index = self.selection.focus;
        let cell = self.cells.get(index)?;
        let text = cell.editor.read(cx).text().slice_line(0).to_string();
        Some(Current {
            role: gpui::Role::TreeItem,
            name: words([&*cell.name(index), cell.state(), &text]),
            index,
            depth: 0,
            open: None,
        })
    }
}
