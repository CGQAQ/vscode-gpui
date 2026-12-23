//! Every open text has a key that the extension host knows it by: the path of
//! a file, or the address of a new file (`untitled:Untitled-1`) and of a file
//! that an extension supplies (`memfs:/a.ts`). Features that ask for a text
//! by its key work in all of them.
use super::*;

/// The address of a new file with this title.
pub(super) fn untitled_key(title: &str) -> PathBuf {
    format!("untitled:{title}").into()
}

/// What a language names a file by, if the editor can open it as a file.
pub(super) fn key_of(uri: &lsp_types::Uri) -> Option<PathBuf> {
    match uri.scheme().map(|scheme| scheme.as_str()) {
        Some("file") => url::Url::parse(uri.as_str()).ok()?.to_file_path().ok(),
        Some(_) => Some(uri.as_str().into()),
        None => None,
    }
}

impl Tab {
    /// The text that languages work with, whoever owns it.
    pub(super) fn text(&self) -> Option<&Document> {
        match self {
            Self::Virtual(doc) => Some(doc),
            tab => tab.doc(),
        }
    }

    pub(super) fn text_mut(&mut self) -> Option<&mut Document> {
        match self {
            Self::Virtual(doc) => Some(doc),
            tab => tab.doc_mut(),
        }
    }
}

impl Tab {
    /// The text of a tab that is a text editor. An editor of an extension
    /// also has a text, but does not show it.
    pub(super) fn open_text(&self) -> Option<&Document> {
        matches!(self, Self::Doc(_) | Self::Virtual(_))
            .then(|| self.text())
            .flatten()
    }

    /// The key of the text that a text editor shows, also in a split.
    pub(super) fn view_key(&self) -> Option<&Path> {
        match self {
            Self::Linked(view) => view.key.as_deref(),
            tab => tab.open_text()?.key(),
        }
    }

    pub(super) fn open_text_mut(&mut self) -> Option<&mut Document> {
        matches!(self, Self::Doc(_) | Self::Virtual(_))
            .then(|| self.text_mut())
            .flatten()
    }
}

impl Workbench {
    /// The key of the text in the active editor.
    pub(super) fn active_key(&self) -> Option<&Path> {
        self.tabs.get(self.active)?.text()?.key()
    }

    /// The tab that owns the text of this view, of any kind.
    pub(super) fn text_index(&self, ix: usize) -> Option<usize> {
        match self.tabs.get(ix)? {
            Tab::Virtual(_) => Some(ix),
            _ => self.model_index(ix),
        }
    }

    /// The text that this view shows, of any kind.
    pub(super) fn text_of(&self, ix: usize) -> Option<&Document> {
        self.tabs[self.text_index(ix)?].text()
    }

    /// The tab that owns the text with this key.
    pub(super) fn key_index(&self, key: &Path) -> Option<usize> {
        if document::scheme(key).is_none() {
            return self.index(key);
        }
        self.tabs.iter().position(|tab| {
            !matches!(tab, Tab::Linked(_)) && tab.text().and_then(Document::key) == Some(key)
        })
    }

    /// The language of a text, also if it is not open.
    pub(super) fn key_language(&self, key: &Path) -> &str {
        match self.key_index(key).and_then(|ix| self.tabs[ix].text()) {
            Some(doc) => doc.language(),
            None => document::language(key),
        }
    }

    /// Open a text that only the extension host can read.
    pub(super) fn open_address(&self, key: &Path, at: Option<Pos>, placement: &host::Placement) {
        let at = at.unwrap_or_default();
        self.send(json!({
            "type":"openText", "uri":key, "line":at.line, "character":at.character,
            "column":placement.column, "preview":placement.preview,
        }));
    }

    /// Whether the user can change this text.
    pub(super) fn can_edit(&self, doc: &Document, cx: &gpui::App) -> bool {
        match &doc.path {
            Some(path) => self.readonly_reason(path).is_none(),
            None => doc.editor.read(cx).is_editable(),
        }
    }

    /// The tab that owns the text of this editor, of any kind.
    pub(super) fn text_editor_index(&self, editor: &Entity<EditorState>) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.text().is_some_and(|doc| doc.editor == *editor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_paths_or_addresses() {
        let key = |uri: &str| key_of(&uri.parse().unwrap());
        let file = std::env::temp_dir().join("a b.txt");
        let uri = url::Url::from_file_path(&file).unwrap();
        assert_eq!(key(uri.as_str()), Some(file));
        let new = untitled_key("Untitled-2");
        assert_eq!(key("untitled:Untitled-2"), Some(new));
        assert_eq!(key("memfs:/a%20b.ts"), Some("memfs:/a%20b.ts".into()));
    }
}
