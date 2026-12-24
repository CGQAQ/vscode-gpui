//! What is about all outputs of a cell at once: selecting them, and showing
//! those that are empty.
use super::*;
use preview::{Output, Part};
use renderer::Live;

pub(super) const SELECT: &str = "notebook.cell.output.selectAll";
/// The name has this form in VS Code.
pub(super) const SHOW: &str = "notebook.cellOuput.showEmptyOutputs";
/// Copies the outputs that are selected. Only a key runs it.
pub(super) const COPY: &str = "notebook.cell.output.copyAll";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, SELECT | SHOW | COPY)
}

impl Part {
    fn is_empty(&self) -> bool {
        match &self.output {
            Output::Text(text) => text.is_empty(),
            Output::Error(header, stack) => header.is_empty() && stack.is_empty(),
            Output::Page(page) => page.empty,
            Output::Markdown(_) | Output::Raster(_) => false,
        }
    }

    /// Whether the output takes no place. The first one of a cell always does.
    pub(super) fn hides(&self, index: usize) -> bool {
        index > 0 && !self.forced && self.is_empty()
    }
}

impl Cell {
    pub(super) fn hides_outputs(&self) -> bool {
        let mut parts = self.rendered.iter().enumerate();
        parts.any(|(index, part)| part.hides(index))
    }

    fn show_empty(&mut self) {
        for (index, part) in self.rendered.iter_mut().enumerate() {
            part.forced |= part.hides(index);
        }
    }
}

impl Notebook {
    /// Select all outputs of a cell, or none any more.
    pub(super) fn select_outputs(&mut self, cell: Option<u64>) {
        let before = std::mem::replace(&mut self.all_outputs, cell);
        if before == cell {
            return;
        }
        let changed = |cell: &&Cell| [before, self.all_outputs].contains(&Some(cell.handle));
        for cell in self.cells.iter().filter(changed) {
            let all = self.all_outputs == Some(cell.handle);
            for page in cell.pages() {
                if let Live::Shown(browser) = &page.live {
                    let _ = (browser.panel).post_message(&json!({"op":"select", "all":all}));
                }
            }
        }
    }
}

impl Workbench {
    pub(super) fn whole_output_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let focused = book.in_outputs(w, cx);
        let Some(cell) = book.cells.get_mut(book.selection.focus) else {
            return;
        };
        let handle = cell.handle;
        match id {
            SHOW => cell.show_empty(),
            SELECT if focused => book.select_outputs(Some(handle)),
            COPY if focused && book.all_outputs == Some(handle) => self.ask_for_output("copyAll"),
            _ => {}
        }
        cx.notify();
    }

    /// The outputs are only selected as long as they have the keyboard.
    pub(super) fn sync_selected_outputs(&mut self, id: &str, w: &Window, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        if let Tab::Notebook(book) = &mut self.tabs[ix]
            && let Some(handle) = book.all_outputs
        {
            let chosen = book.cells.get(book.selection.focus);
            if chosen.is_none_or(|cell| cell.handle != handle) || !book.in_outputs(w, cx) {
                book.select_outputs(None);
                cx.notify();
            }
        }
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The outputs of a cell that take no place, and whether all are selected.
    pub fn whole_output(&self, index: usize) -> (Vec<usize>, bool) {
        let cell = &self.cells[index];
        let parts = cell.rendered.iter().enumerate();
        let hidden = parts.filter(|(index, part)| part.hides(*index));
        (
            hidden.map(|(index, _)| index).collect(),
            self.all_outputs == Some(cell.handle),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::notebook::Preview;

    #[test]
    fn empty_outputs_after_the_first_one_take_no_place() {
        let mut items = ["", "text", "", "\u{1b}[31m\u{1b}[0m", "\n"].map(|text| Preview {
            text: text.into(),
            ..Default::default()
        });
        let mut parts = preview::parts(&mut items, vec![]);
        let hidden = |parts: &[Part]| -> Vec<bool> {
            let parts = parts.iter().enumerate();
            parts.map(|(index, part)| part.hides(index)).collect()
        };
        assert_eq!(hidden(&parts), [false, false, true, true, false]);
        parts[2].forced = true;
        assert_eq!(hidden(&parts), [false, false, false, true, false]);
    }
}
