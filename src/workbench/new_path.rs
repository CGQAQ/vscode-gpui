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
        if !known && crate::remote::is(path) {
            return self.open_named_there(path, position, w, cx);
        }
        // Without a clear answer the usual way says what is wrong.
        if known || path.try_exists().unwrap_or(true) {
            return self.open_file(path, position, w, cx);
        }
        self.open_unwritten(path, w, cx);
        true
    }

    /// The same for a file of another computer. It opens as soon as that has
    /// answered, also if the window has no connection yet.
    fn open_named_there(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (file, limit) = (path.to_owned(), self.bytes_to_open(path));
        let again = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.open_named_there(&file, position, w, cx);
        };
        if self.loads_then(path, limit, w, cx, again) {
            return true;
        }
        let found = crate::disk::metadata(path);
        if found.is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
            self.open_unwritten(path, w, cx);
            return true;
        }
        let opened = self.open_file(path, position, w, cx);
        if !opened {
            self.file_failed(path);
        }
        opened
    }

    fn open_unwritten(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let format = self.settings.default_encoding(Some(path));
        let start = if format.bom { "\u{feff}" } else { "" };
        let text = document::FileContents::from_disk(start.into(), format.encoding, None);
        let ix = self.add_doc(Some(path.to_owned()), text, w, cx);
        if let Some(doc) = self.tabs[ix].doc_mut() {
            doc.unwritten = true;
        }
        self.place_tab(ix, Default::default(), w, cx);
        self.start_script_host(w, cx);
    }
}
