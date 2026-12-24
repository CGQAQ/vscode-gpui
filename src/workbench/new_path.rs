//! A file that isn't there yet, by the name that somebody gave it at the start.
//! Its editor has unsaved changes until the first save makes the file.
use super::*;

impl Workbench {
    /// Open a file that somebody named, also one that doesn't exist.
    pub(super) fn open_named(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self.index(path).is_some() || self.notebook_index(path).is_some();
        // Without a clear answer the usual way says what is wrong.
        if known || path.try_exists().unwrap_or(true) {
            return self.open_file(path, position, w, cx);
        }
        let format = self.settings.default_encoding(Some(path));
        let start = if format.bom { "\u{feff}" } else { "" };
        let text = document::FileContents::from_disk(start.into(), format.encoding, None);
        let ix = self.add_doc(Some(path.to_owned()), text, w, cx);
        if let Some(doc) = self.tabs[ix].doc_mut() {
            doc.unwritten = true;
        }
        self.place_tab(ix, Default::default(), w, cx);
        self.start_script_host(w, cx);
        true
    }
}
