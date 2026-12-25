//! Cells whose text looks like another language than theirs have a light bulb.
use super::*;
use crate::workbench::{
    detection::{self, DETECT_CELL},
    view::{icon, tool_button},
};
use gpui::{Div, Stateful};

const BULB: char = '\u{eb13}';

/// What was last seen of a cell. Nobody looks at it before its text or its
/// language changes.
pub(in crate::workbench) struct Look {
    version: u64,
    language: String,
    found: Option<&'static str>,
    task: Option<Task<()>>,
}

/// The cells of each notebook, which can be in several editors.
pub(in crate::workbench) type Looks = BTreeMap<String, BTreeMap<u64, Look>>;

impl Notebook {
    /// Whether the kernel runs this language. One that does not say so runs
    /// all of them.
    pub(super) fn runs_language(&self, id: &str) -> bool {
        let known = self.kernel.languages.as_ref();
        id == "markdown" || known.is_none_or(|known| known.iter().any(|known| known == id))
    }
}

impl Workbench {
    /// Look at the cells that have changed. Call it while drawing.
    pub(in crate::workbench) fn sync_cell_languages(&mut self, cx: &mut Context<Self>) {
        let hints = self.settings.whole(None, detection::HINTS, "")["notebookEditors"] != false;
        if !hints {
            return self.detection.cells.clear();
        }
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        if book.disconnected || book.is_interactive() || book.kernel.label.is_none() {
            return;
        }
        let looks = self.detection.cells.entry(book.id.clone()).or_default();
        for cell in &book.cells {
            let look = looks.entry(cell.handle).or_insert_with(|| Look {
                version: cell.doc.version,
                language: cell.language.clone(),
                found: None,
                task: None,
            });
            if look.version == cell.doc.version && look.language == cell.language {
                continue;
            }
            look.version = cell.doc.version;
            look.language.clone_from(&cell.language);
            let (id, handle) = (book.id.clone(), cell.handle);
            look.task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(detection::PAUSE).await;
                this.update(cx, |app, cx| app.look_at_cell(&id, handle, cx))
                    .ok();
            }));
        }
    }

    fn look_at_cell(&mut self, id: &str, handle: u64, cx: &mut Context<Self>) {
        let book = self.notebook_by_id(id).and_then(|ix| self.tabs[ix].book());
        let Some(book) = book else {
            self.detection.cells.remove(id);
            return;
        };
        let cell = book.cells.iter().find(|cell| cell.handle == handle);
        let text = cell.map(|cell| cell.editor.read(cx).value());
        let found = text.and_then(|text| self.guess_language(&text));
        let look = self.detection.cells.get_mut(id);
        if let Some(look) = look.and_then(|looks| looks.get_mut(&handle)) {
            look.found = found;
            cx.notify();
        }
    }

    /// The language that the text of a cell looks like, if it has another one.
    pub(super) fn offered_cell_language(
        &self,
        book: &Notebook,
        index: usize,
    ) -> Option<&'static str> {
        let cell = book.cells.get(index)?;
        let look = self.detection.cells.get(&book.id)?.get(&cell.handle)?;
        let other = |id: &&str| *id != cell.language && book.runs_language(id);
        look.found.filter(other)
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn offered_in_cells(&self) -> Vec<Option<&'static str>> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return vec![];
        };
        let cells = 0..book.cells.len();
        cells
            .map(|index| self.offered_cell_language(book, index))
            .collect()
    }

    /// The light bulb beside the language of a cell.
    pub(super) fn language_bulb(
        &self,
        book: &Notebook,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let id = self.offered_cell_language(book, index)?;
        let handle = book.cells[index].handle;
        let name = document::languages::title(id);
        let glyph = self
            .product_icons
            .get("lightbulb-autofix", icons::drawn(BULB));
        let tint = crate::theme::palette(cx).text;
        let bulb = tool_button(
            ("detected-language", handle),
            format!("Accept Detected Language: {name}"),
            cx,
        );
        let bulb = bulb.child(icon(glyph, 14., tint));
        let bulb = parts::runs(bulb, DETECT_CELL, Some(handle), cx);
        Some(self.beside_text("detected-language", bulb, cx))
    }
}
