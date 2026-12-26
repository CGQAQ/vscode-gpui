//! How a cell is shown, apart from its text: edited or formatted, collapsed,
//! with line numbers. The host gets the parts that conditions ask for.
use super::*;
use document::LineNumbers;
use gpui::{Pixels, px};
use options::{Options, Reveal};
use std::cell::OnceCell;

/// Rows of the first line, with the heading of the cell above it.
const FIRST_LINE: Pixels = px(64.);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Look {
    /// Whether a Markdown cell shows its source.
    pub editing: bool,
    /// Whether that is only because of a search.
    pub by_find: bool,
    /// Whether the text or the outputs are collapsed.
    pub input: bool,
    pub output: bool,
    /// A choice for this cell instead of the setting.
    pub lines: Option<bool>,
    pub scrolls: Option<bool>,
}

/// Editing, collapsed input and output, and line numbers.
pub(super) type Told = (bool, bool, bool, Option<bool>);

impl Look {
    pub(super) fn has_lines(&self, options: &Options) -> bool {
        self.lines.unwrap_or(options.lines)
    }

    pub(super) fn is_scrolling(&self, options: &Options) -> bool {
        self.scrolls.unwrap_or(options.scrolls)
    }

    pub(super) fn change(&mut self, command: &str, options: &Options) {
        match command {
            "notebook.cell.expandCellInput" | "notebook.cell.expandAllCellInputs" => {
                self.input = false;
            }
            "notebook.cell.collapseCellOutput" | "notebook.cell.collapseAllCellOutputs" => {
                self.output = true;
            }
            "notebook.cell.expandCellOutput" | "notebook.cell.expandAllCellOutputs" => {
                self.output = false;
            }
            "notebook.cell.toggleOutputs" => self.output = !self.output,
            "notebook.cell.toggleOutputScrolling" => {
                self.scrolls = Some(!self.is_scrolling(options));
                self.output = false;
            }
            "notebook.cell.toggleLineNumbers" => self.lines = Some(!self.has_lines(options)),
            _ => {}
        }
    }
}

impl Cell {
    /// The numbers beside the lines, unless an extension chose others. The
    /// setting for files says of which kind they are.
    pub(super) fn usual_numbers(&self, options: &Options) -> LineNumbers {
        match self.look.has_lines(options) {
            false => LineNumbers::Off,
            true if self.numbers == LineNumbers::Off => LineNumbers::On,
            true => self.numbers,
        }
    }

    pub(super) fn line_numbers(&self, options: &Options) -> LineNumbers {
        match self.doc.line_numbers == self.doc.default_line_numbers {
            true => self.usual_numbers(options),
            false => self.doc.line_numbers,
        }
    }

    pub(super) fn set_text(&mut self, text: SharedString) {
        let level = || outline::entries::level(&text);
        self.level = self.markup.then(level).flatten();
        self.sent = text;
        self.formatted = OnceCell::new();
    }

    pub(super) fn has_output(&self) -> bool {
        !self.markup && (!self.output.is_empty() || !self.rendered.is_empty())
    }

    /// The number of the last run in brackets, if the kernel counts.
    pub(super) fn count(&self, kernel: &Kernel) -> Option<String> {
        let counts =
            !self.markup && (kernel.counts || kernel.label.is_none() && self.last.order.is_some());
        counts.then(|| match self.last.order {
            Some(order) => format!("[{order}]"),
            None => "[ ]".into(),
        })
    }

    /// Whether a Markdown cell shows formatted text.
    pub(super) fn is_formatted(&self) -> bool {
        self.markup && !self.look.editing && !self.look.input
    }

    /// Whether the editor of the cell is on the page.
    pub(super) fn shows_text(&self) -> bool {
        !self.look.input && (!self.markup || self.look.editing)
    }
}

impl Notebook {
    /// What the host does not know yet about the look of cells.
    pub(super) fn look_events(&mut self) -> Vec<Value> {
        let mut events = Vec::new();
        for cell in &mut self.cells {
            let Look {
                editing,
                input,
                output,
                lines,
                ..
            } = cell.look;
            let now = (editing, input, output, lines);
            if cell.told == now {
                continue;
            }
            cell.told = now;
            let lines = match lines {
                Some(true) => "on",
                Some(false) => "off",
                None => "inherit",
            };
            events.push(json!({"type":"notebook", "op":"look", "id":self.id,
                "view":self.view, "handle":cell.handle, "editing":editing, "input":input, "output":output,
                "lines":lines}));
        }
        events
    }

    /// Scroll to the selected cell.
    pub(super) fn reveal(&mut self, how: Reveal) {
        let index = self.selection.focus;
        if self.cells.is_empty() || how == Reveal::No {
            return;
        }
        self.sticky.keep(index);
        let view = self.scroll.bounds();
        let cell = self.scroll.bounds_for_item(index);
        if let Some(cell) = cell.filter(|_| how == Reveal::FirstLine) {
            let offset = self.scroll.offset();
            let line = cell.top() + offset.y + FIRST_LINE.min(cell.size.height);
            if cell.top() + offset.y >= view.top() {
                let beyond = (line - view.bottom()).max(px(0.));
                let to = gpui::point(offset.x, offset.y - beyond);
                self.scroll.set_offset(to);
                return;
            }
        }
        // The start of a long cell says more than its end, and the cursor even
        // more.
        if cell.is_some_and(|cell| cell.size.height > view.size.height) {
            if !self.follows_text() {
                self.scroll.scroll_to_top_of_item(index);
            }
        } else {
            self.scroll.scroll_to_item(index);
        }
    }

    /// Scroll to a cell. The places are those of `NotebookEditorRevealType`.
    pub(super) fn reveal_at(&mut self, index: usize, place: u8) {
        const CENTER: u8 = 1;
        const CENTER_IF_OUTSIDE: u8 = 2;
        const TOP: u8 = 3;
        let view = self.scroll.bounds();
        let Some(cell) = self.scroll.bounds_for_item(index).filter(|_| place != 0) else {
            // This one may still have to be laid out.
            self.scroll.scroll_to_item(index);
            return self.sticky.keep(index);
        };
        let top = cell.top() + self.scroll.offset().y;
        let is_inside = top >= view.top() && top + cell.size.height <= view.bottom();
        match place {
            TOP => {
                self.scroll.scroll_to_top_of_item(index);
                self.sticky.keep(index);
            }
            CENTER_IF_OUTSIDE if is_inside => {}
            CENTER | CENTER_IF_OUTSIDE => self.center(index),
            _ => {}
        }
    }

    /// The list, and a cell in it.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn stands(
        &self,
        index: usize,
    ) -> Option<[gpui::Bounds<gpui::Pixels>; 2]> {
        Some([self.scroll.bounds(), self.place_of(index)?])
    }

    pub(super) fn center(&mut self, index: usize) {
        let view = self.scroll.bounds();
        if let Some(cell) = self.scroll.bounds_for_item(index) {
            let middle = view.top() + (view.size.height - cell.size.height) / 2.;
            let to = (middle - cell.top()).clamp(-self.scroll.max_offset().y, px(0.));
            self.scroll
                .set_offset(gpui::point(self.scroll.offset().x, to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_overrides_the_settings_and_goes_back() {
        let options = settings::Settings::default().notebook(None, "");
        let mut look = Look::default();
        assert!(!look.has_lines(&options) && !look.is_scrolling(&options));
        look.change("notebook.cell.toggleLineNumbers", &options);
        assert!(look.has_lines(&options));
        look.change("notebook.cell.toggleLineNumbers", &options);
        assert_eq!(look.lines, Some(false));
        look.change("notebook.cell.collapseCellOutput", &options);
        assert!(look.output);
        // Scrolling makes no sense for outputs that nobody sees.
        look.change("notebook.cell.toggleOutputScrolling", &options);
        assert_eq!((look.scrolls, look.output), (Some(true), false));
        look.change("notebook.cell.toggleOutputs", &options);
        assert!(look.output);
        look.input = true;
        look.change("notebook.cell.expandAllCellInputs", &options);
        assert!(!look.input);
    }
}
