//! What the encoding of a file might be, by its first bytes. The extension host
//! has the tables for this, so the answer comes after the text.
use super::*;
use unopened::Why;

const SETTING: &str = "files.autoGuessEncoding";

/// A file that the usual encoding can't read, until the answer comes.
struct Waiting {
    why: Why,
    placement: host::Placement,
}

#[derive(Default)]
pub(in crate::workbench) struct Guesses {
    asked: BTreeMap<PathBuf, Option<Waiting>>,
}

impl Workbench {
    fn guesses(&self, path: &Path) -> bool {
        self.host.is_some()
            && self
                .settings
                .at(Some(path), SETTING, document::language(path))
                == true
    }

    pub(super) fn ask_for_guess(&self, path: &Path) {
        if self.host.is_some() {
            self.send(json!({"type":"guessEncoding","path":path}));
        }
    }

    /// A file has just been read. Texts that look the same in all encodings
    /// need no guess, and Unicode can be recognized without one.
    pub(in crate::workbench) fn guess_encoding(&mut self, ix: usize) {
        let Some(doc) = self.tabs[ix].doc() else {
            return;
        };
        let saved = &doc.saved;
        let plain = saved.bom
            || matches!(saved.encoding, Encoding::Utf16Le | Encoding::Utf16Be)
            || saved.original.is_ascii();
        let path = doc.path.clone().filter(|path| !plain && self.guesses(path));
        if let Some(path) = path {
            self.ask_for_guess(&path);
            self.guesses.asked.insert(path, None);
        }
    }

    /// Whether a guess comes before the page that tells `why` a file is no text.
    pub(in crate::workbench) fn guess_first(
        &mut self,
        path: &Path,
        why: &Why,
        placement: &host::Placement,
    ) -> bool {
        if *why != Why::Encoding || !self.guesses(path) {
            return false;
        }
        self.ask_for_guess(path);
        let (why, placement) = (why.clone(), placement.clone());
        let waiting = Waiting { why, placement };
        self.guesses.asked.insert(path.to_owned(), Some(waiting));
        true
    }

    pub(in crate::workbench) fn encoding_guessed(
        &mut self,
        path: PathBuf,
        id: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = id.and_then(TextEncoding::parse);
        if let Some(Picker::Encoding(menu)) = &mut self.picker
            && menu.path.as_ref() == Some(&path)
            && found.is_some()
        {
            menu.guessed = found;
            self.filter(cx);
        }
        let Some(waiting) = self.guesses.asked.remove(&path) else {
            return;
        };
        // The text comes from the same bytes once more.
        if crate::remote::is(&path) && !crate::disk::is_loaded(&path) {
            let limit = self.most_bytes(&path);
            let file = path.clone();
            self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                app.take_guess(file, found, waiting, w, cx);
            });
            return;
        }
        self.take_guess(path, found, waiting, w, cx);
    }

    fn take_guess(
        &mut self,
        path: PathBuf,
        found: Option<TextEncoding>,
        waiting: Option<Waiting>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = |format: TextEncoding| {
            document::read_as(&path, Some(format.encoding), Encoding::Utf8).ok()
        };
        let Some(waiting) = waiting else {
            let Some(ix) = self.index(&path) else {
                return;
            };
            let other = |doc: &Document| {
                !doc.dirty()
                    && ready(doc, cx)
                    && Some(doc.saved.encoding) != found.map(|e| e.encoding)
            };
            if self.tabs[ix].doc().is_some_and(other)
                && let Some(saved) = found.and_then(read)
            {
                self.reload_encoded(ix, saved, w, cx);
            }
            return;
        };
        let Waiting { why, placement } = waiting;
        match found.filter(|format| read(*format).is_some()) {
            Some(format) => {
                self.open_encoded(&path, Some(format.encoding), placement, w, cx);
            }
            None => {
                self.ask_which_editor(path, why, placement, w, cx);
            }
        }
    }
}
