//! Every open text has a key that the extension host knows it by: the path of
//! a file, or the address of a new file (`untitled:Untitled-1`) and of a file
//! that an extension supplies (`memfs:/a.ts`). Features that ask for a text
//! by its key work in all of them.
use super::*;

/// The address of a new file with this title.
pub(super) fn untitled_key(title: &str) -> PathBuf {
    format!("untitled:{title}").into()
}

/// What a language names a file by, if the editor can open it as a file. Files
/// of another computer have paths of their own here.
pub(super) fn key_of(uri: &lsp_types::Uri) -> Option<PathBuf> {
    match uri.scheme().map(|scheme| scheme.as_str()) {
        Some("file") => url::Url::parse(uri.as_str()).ok()?.to_file_path().ok(),
        Some(_) => {
            let there = crate::remote::parse(uri.as_str());
            Some(there.unwrap_or_else(|| uri.as_str().into()))
        }
        None => None,
    }
}

/// The address of a cell in a notebook starts with this.
const CELL: &str = "vscode-notebook-cell:";

/// Whether a key is the address of a cell.
pub(super) fn is_cell(key: &Path) -> bool {
    key.to_str().is_some_and(|key| key.starts_with(CELL))
}

/// How an address names the cell with this number. That has base seven, and
/// the letter in front tells its length, which lets addresses sort in the
/// order of the numbers.
pub(super) fn cell_part(number: u64) -> String {
    let mut digits = Vec::new();
    let mut rest = number;
    while rest > 0 || digits.is_empty() {
        digits.push(char::from(b'0' + (rest % 7) as u8));
        rest /= 7;
    }
    let pad = b"WXYZabcdef".get(digits.len() - 1).unwrap_or(&b'z');
    digits.push(char::from(*pad));
    digits.into_iter().rev().collect()
}

/// The notebook in the address of a cell, and the number of the cell.
pub(super) fn cell_address(key: &Path) -> Option<(PathBuf, u64)> {
    use base64::prelude::*;
    let (book, cell) = key.to_str()?.strip_prefix(CELL)?.split_once('#')?;
    let (number, scheme) = cell.split_once('s')?;
    let number = u64::from_str_radix(number.get(1..)?, 7).ok()?;
    let scheme = percent_encoding::percent_decode_str(scheme).decode_utf8();
    let scheme = BASE64_URL_SAFE.decode(scheme.ok()?.as_bytes()).ok()?;
    let address = format!("{}:{book}", String::from_utf8(scheme).ok()?);
    let file = match address.starts_with("file:") {
        true => url::Url::parse(&address).ok()?.to_file_path().ok()?,
        false => crate::remote::parse(&address).unwrap_or_else(|| address.into()),
    };
    Some((file, number))
}

/// The address of another cell in the same notebook.
pub(super) fn with_number(key: &Path, number: u64) -> Option<PathBuf> {
    let (book, cell) = key.to_str().filter(|_| is_cell(key))?.split_once('#')?;
    let (_, scheme) = cell.split_once('s')?;
    Some(format!("{book}#{}s{scheme}", cell_part(number)).into())
}

/// The commands of the language of a text, whose keys also work in cells.
pub(crate) fn in_every_text(id: &str) -> bool {
    id == linked_editing::START
        || debug::in_editor(id)
        || id == menu_key::SHOW
        || code_actions::handles(id)
        || line_commands::is_command(id)
        || multi_cursor::is_command(id)
}

/// Whether two texts are in one file, as the cells of a notebook are.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    let book = |key: &Path| {
        let (book, _) = key.to_str()?.split_once('#')?;
        book.starts_with(CELL).then(|| book.to_owned())
    };
    a == b || book(a).is_some_and(|a| Some(a) == book(b))
}

impl Tab {
    /// A text that the app has itself: of a file, or the results of a search.
    pub(super) fn own_text(&self) -> Option<&Document> {
        match self {
            Self::Search(page) => Some(&page.doc),
            tab => tab.doc(),
        }
    }

    /// The text that languages work with, whoever owns it. A notebook has one
    /// while the cursor is in a cell.
    pub(super) fn text(&self) -> Option<&Document> {
        match self {
            Self::Virtual(doc) => Some(doc),
            Self::Notebook(book) => book.text(),
            tab => tab.own_text(),
        }
    }

    pub(super) fn text_mut(&mut self) -> Option<&mut Document> {
        match self {
            Self::Virtual(doc) => Some(doc),
            Self::Notebook(book) => book.text_mut(),
            Self::Search(page) => Some(&mut page.doc),
            tab => tab.doc_mut(),
        }
    }

    /// The text with the file whose settings it follows.
    pub(super) fn placed_text(&self) -> Option<(&Document, Option<&Path>)> {
        let doc = self.text()?;
        let path = match self {
            Self::Notebook(_) => doc.place(),
            Self::Search(page) => page.path(),
            Self::Virtual(_) => None,
            tab => tab.path(),
        };
        Some((doc, path))
    }

    /// Whether commands may change the text.
    pub(super) fn is_writable(&self) -> bool {
        !matches!(self, Self::Virtual(doc) if !doc.writable)
    }

    /// All texts of this tab, which are several in a notebook and in a
    /// comparison.
    pub(super) fn texts(&self) -> impl Iterator<Item = &Document> {
        let cells = match self {
            Self::Notebook(book) => Some(book.texts()),
            _ => None,
        };
        let sides = self.comparisons().flat_map(diff::DiffEditor::texts);
        let waiting = match self {
            Self::Virtual(doc) => Some(doc.waiting().map(|doc| &**doc)),
            _ => None,
        };
        let own = if cells.is_none() { self.text() } else { None };
        (cells.into_iter().flatten())
            .chain(sides)
            .chain(waiting.into_iter().flatten())
            .chain(own)
    }

    /// The text that the user reads here. Questions about it work, but not
    /// commands that change it: a comparison also has one.
    pub(super) fn read_text(&self) -> Option<&Document> {
        match self {
            Self::Diff(diff, _) => diff.chosen_text(),
            tab => tab.text(),
        }
    }

    /// The text of this editor.
    pub(super) fn text_of_mut(&mut self, editor: &Entity<EditorState>) -> Option<&mut Document> {
        match self {
            Self::Diff(diff, _) => diff.text_of_mut(editor),
            tab => tab.text_mut(),
        }
    }

    /// The editor in which the user works with the text of this tab.
    pub(super) fn text_editor(&self) -> Option<&Entity<EditorState>> {
        match self {
            Self::Notebook(book) => book.text().map(|doc| &doc.editor),
            tab => tab.editor(),
        }
    }
}

impl Tab {
    /// The text of a tab that is a text editor. An editor of an extension
    /// also has a text, but does not show it.
    pub(super) fn open_text(&self) -> Option<&Document> {
        matches!(
            self,
            Self::Doc(_) | Self::Virtual(_) | Self::Notebook(_) | Self::Search(_)
        )
        .then(|| self.text())
        .flatten()
    }

    /// The key of the text that a text editor shows, also in a split.
    pub(super) fn view_key(&self) -> Option<&Path> {
        match self {
            Self::Linked(view) => view.key.as_deref(),
            Self::Twin(book) => book.entered_key(),
            tab => tab.open_text()?.key(),
        }
    }

    pub(super) fn open_text_mut(&mut self) -> Option<&mut Document> {
        matches!(
            self,
            Self::Doc(_) | Self::Virtual(_) | Self::Notebook(_) | Self::Search(_)
        )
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
            Tab::Virtual(_) | Tab::Notebook(_) | Tab::Search(_) => Some(ix),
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
            !matches!(tab, Tab::Linked(_)) && tab.texts().any(|doc| doc.key() == Some(key))
        })
    }

    /// The notebook of a cell, and the number of the cell from one.
    pub(super) fn cell_at(&self, key: &Path) -> Option<(&notebook::Notebook, usize)> {
        let Tab::Notebook(book) = &self.tabs[self.key_index(key)?] else {
            return None;
        };
        let mut texts = book.texts();
        let index = texts.position(|doc| doc.key() == Some(key))?;
        Some((book, index + 1))
    }

    /// What to call the file of a text, or the cell.
    pub(super) fn text_name(&self, key: &Path) -> String {
        match self.cell_at(key) {
            Some((book, number)) => format!("{} • Cell {number}", book.title),
            None => name(key),
        }
    }

    pub(super) fn spot_name(&self, key: &Path, at: Pos) -> String {
        let (line, column) = (at.line + 1, at.character + 1);
        match self.cell_at(key) {
            Some(_) => format!("{} [{line}:{column}]", self.text_name(key)),
            None => format!("{}:{line}:{column}", name(key)),
        }
    }

    /// The file that a text is in.
    pub(super) fn text_file<'a>(&'a self, key: &'a Path) -> &'a Path {
        let book = self.cell_at(key).and_then(|(book, _)| book.path.as_deref());
        book.unwrap_or(key)
    }

    /// The open text with this key.
    pub(super) fn text_at(&self, key: &Path) -> Option<&Document> {
        let tab = &self.tabs[self.key_index(key)?];
        match tab {
            Tab::Notebook(_) | Tab::Diff(..) | Tab::Changes(_) | Tab::Virtual(_) => {
                tab.texts().find(|doc| doc.key() == Some(key))
            }
            tab => tab.text(),
        }
    }

    /// The open text of this editor.
    pub(super) fn text_in(&self, editor: gpui::EntityId) -> Option<&Document> {
        let mut texts = self.tabs.iter().flat_map(Tab::texts);
        texts.find(|doc| doc.editor.entity_id() == editor)
    }

    /// The open text that this editor shows, also as a second editor of it.
    pub(super) fn text_behind(&self, editor: gpui::EntityId) -> Option<&Document> {
        self.text_in(self.source_behind(editor).unwrap_or(editor))
    }

    /// The texts on the screen, one of each group or several of a notebook.
    pub(super) fn shown_texts(&self) -> impl Iterator<Item = &Document> {
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.showing(group));
        let tabs = tabs.filter_map(|ix| self.tabs.get(ix));
        tabs.flat_map(|tab| {
            let cells = match tab {
                Tab::Notebook(book) => Some(book.shown_texts()),
                _ => None,
            };
            let own = if cells.is_none() {
                tab.open_text()
            } else {
                None
            };
            cells.into_iter().flatten().chain(own)
        })
    }

    /// Whether the user works in the text that this tab stands for now.
    pub(super) fn is_active(&self, ix: usize) -> bool {
        ix == self.active
            && !matches!(self.tabs.get(ix), Some(Tab::Notebook(book)) if book.is_elsewhere())
    }

    /// The language of a text, also if it is not open.
    pub(super) fn key_language(&self, key: &Path) -> &str {
        match self.text_at(key) {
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
            .position(|tab| tab.texts().any(|doc| doc.editor == *editor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_of_a_notebook_are_in_one_file() {
        let same = |a: &str, b: &str| same_file(Path::new(a), Path::new(b));
        let cell = "vscode-notebook-cell:/a.ipynb#W0sZmlsZQ%3D%3D";
        assert!(same(cell, "vscode-notebook-cell:/a.ipynb#W1sZmlsZQ%3D%3D"));
        assert!(!same(cell, "vscode-notebook-cell:/b.ipynb#W1sZmlsZQ%3D%3D"));
        assert!(same("a#1", "a#1"));
        assert!(!same("a#1", "a#2"));
    }

    #[test]
    fn the_address_of_a_cell_names_its_notebook_and_its_number() {
        let parts = [0, 6, 7, 48, 49, 400].map(cell_part);
        assert_eq!(parts, ["W0", "W6", "X10", "X66", "Y100", "Z1111"]);
        let folder = std::env::temp_dir();
        let book = url::Url::from_file_path(folder.join("my plan.ipynb")).unwrap();
        let key = |cell: &str| PathBuf::from(format!("{CELL}{}#{cell}", book.path()));
        let cell = key("X12sZmlsZQ%3D%3D");
        assert!(is_cell(&cell) && !is_cell(&folder));
        assert_eq!(cell_address(&cell), Some((folder.join("my plan.ipynb"), 9)));
        assert_eq!(with_number(&cell, 3), Some(key("W3sZmlsZQ%3D%3D")));
        // The notebook of an extension, and one that was never saved.
        let there = format!("{CELL}//server/a.ipynb#W4sbWVtZnM%3D");
        let there = cell_address(Path::new(&there));
        assert_eq!(there, Some(("memfs://server/a.ipynb".into(), 4)));
        let new = format!("{CELL}Untitled-1.ipynb#W0sdW50aXRsZWQ%3D");
        let new = cell_address(Path::new(&new));
        assert_eq!(new, Some(("untitled:Untitled-1.ipynb".into(), 0)));
        for other in ["vscode-notebook-cell:/a.ipynb", "/a.ipynb#W0sZmlsZQ%3D%3D"] {
            assert_eq!(cell_address(Path::new(other)), None);
            assert_eq!(with_number(Path::new(other), 1), None);
        }
    }

    #[test]
    fn places_are_paths_or_addresses() {
        let key = |uri: &str| key_of(&uri.parse().unwrap());
        let file = std::env::temp_dir().join("a b.txt");
        let uri = url::Url::from_file_path(&file).unwrap();
        assert_eq!(key(uri.as_str()), Some(file));
        let new = untitled_key("Untitled-2");
        assert_eq!(key("untitled:Untitled-2"), Some(new));
        assert_eq!(key("memfs:/a%20b.ts"), Some("memfs:/a%20b.ts".into()));
        let there = crate::remote::path("ssh-remote+box", "/home/me/a b.ts");
        assert_eq!(
            key("vscode-remote://ssh-remote%2Bbox/home/me/a%20b.ts"),
            there
        );
    }
}
