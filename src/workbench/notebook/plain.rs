//! The output of cells as texts to read somewhere else.
use super::{preview::Output, *};

impl Cell {
    fn plain(&self) -> String {
        let parts = self.rendered.iter().map(|part| match &part.output {
            Output::Text(text) => text.plain(),
            Output::Error(message, stack) => format!("{message}\n{}", stack.plain()),
            Output::Markdown(text) => text.plain().to_owned(),
            Output::Raster(image) => format!("An image, {} by {}", image.width, image.height),
            Output::Page(_) => "An output that only its page can show".to_owned(),
        });
        let parts = parts.map(|text| text.trim_end().to_owned());
        parts.collect::<Vec<_>>().join("\n\n")
    }
}

impl Notebook {
    /// All that a cell has printed.
    pub(super) fn output_of(&self, handle: u64) -> String {
        let cell = self.cells.iter().find(|cell| cell.handle == handle);
        cell.map(Cell::plain).unwrap_or_default()
    }

    /// The number of each cell that has output with its text, and which of
    /// them is the selected cell or the first one after it. In a box it is the
    /// last one.
    pub(in crate::workbench) fn outputs(&self) -> (Vec<(usize, String)>, usize) {
        let cells = self.cells.iter().enumerate();
        let texts = cells.map(|(index, cell)| (index, cell.plain()));
        let texts: Vec<_> = texts.filter(|(_, text)| !text.is_empty()).collect();
        let at = if self.asks() {
            usize::MAX
        } else {
            self.selection.focus
        };
        let before = texts.partition_point(|(index, _)| *index < at);
        let last = texts.len().saturating_sub(1);
        (texts, before.min(last))
    }
}
