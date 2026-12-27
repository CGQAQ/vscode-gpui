//! Notebooks are searched cell by cell: the text of a cell, its Markdown as it
//! is shown, and what it has printed. Their files hold more than that.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ops::{Deref, DerefMut};

/// The parts of a cell with text, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Text,
    /// Markdown as it is shown.
    Formatted,
    Output(usize),
}

/// Where to look in notebooks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filters {
    pub source: bool,
    pub formatted: bool,
    pub code: bool,
    pub outputs: bool,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            source: true,
            formatted: true,
            code: true,
            outputs: true,
        }
    }
}

impl Filters {
    /// Their names in a menu, with a line in the middle.
    pub const NAMES: [&str; 4] = [
        "Markdown Source",
        "Rendered Markdown",
        "Code Cell Source",
        "Code Cell Output",
    ];

    /// A Search Editor shows lines that lead to a text.
    const EDITOR: Self = Self {
        source: true,
        formatted: false,
        code: true,
        outputs: false,
    };

    pub fn read(setting: &Map<String, Value>) -> Self {
        let is_on = |name| setting.get(name) != Some(&Value::Bool(false));
        Self {
            source: is_on("markupSource"),
            formatted: is_on("markupPreview"),
            code: is_on("codeSource"),
            outputs: is_on("codeOutput"),
        }
    }

    pub fn all(self) -> [bool; 4] {
        [self.source, self.formatted, self.code, self.outputs]
    }

    pub fn toggle(&mut self, index: usize) {
        let filter = match index {
            0 => &mut self.source,
            1 => &mut self.formatted,
            2 => &mut self.code,
            _ => &mut self.outputs,
        };
        *filter = !*filter;
    }

    /// Whether the text of a cell counts. Markdown has one text at a time:
    /// what is on the page, if both kinds are searched.
    pub fn text(self, markup: bool, formatted: bool) -> bool {
        match markup {
            true => self.source && !(self.formatted && formatted),
            false => self.code,
        }
    }

    fn has(self, area: Area, cell: &Cell) -> bool {
        match area {
            Area::Text => self.text(cell.markup, cell.formatted),
            Area::Formatted => self.formatted,
            Area::Output(_) => self.outputs,
        }
    }
}

/// A cell of a notebook that is open. Its text has a key of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub handle: u64,
    pub key: Arc<Path>,
    pub version: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub open: Option<Open>,
    /// Whether it is a cell with Markdown, and shows that as formatted text.
    pub markup: bool,
    pub formatted: bool,
    pub parts: Vec<(Area, SharedString)>,
}

/// What a notebook has instead of the text of its file.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub cells: Vec<Cell>,
    /// Whether a tab shows it.
    pub open: bool,
}

/// The cell of a match.
#[derive(Clone, Debug, PartialEq)]
pub struct InCell {
    /// Its number in the notebook, from zero.
    pub index: usize,
    pub area: Area,
    pub open: Option<Open>,
}

/// A match in a cell, to go there.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub cell: InCell,
    pub start: Pos,
    pub end: Pos,
    pub digest: [u8; 32],
}

/// Whether a text is still the one that was searched.
pub fn is_same(digest: &[u8; 32], text: &str) -> bool {
    *digest == <[u8; 32]>::from(Sha256::digest(text.as_bytes()))
}

/// Where a match is in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub cell: Option<(usize, Area)>,
    pub start: Pos,
}

/// The texts of open files, and the cells of notebooks.
#[derive(Clone, Default)]
pub struct Buffers {
    texts: HashMap<PathBuf, (u64, SharedString)>,
    pub books: HashMap<PathBuf, Arc<Book>>,
}

impl Deref for Buffers {
    type Target = HashMap<PathBuf, (u64, SharedString)>;

    fn deref(&self) -> &Self::Target {
        &self.texts
    }
}

impl DerefMut for Buffers {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.texts
    }
}

impl FromIterator<(PathBuf, (u64, SharedString))> for Buffers {
    fn from_iter<T: IntoIterator<Item = (PathBuf, (u64, SharedString))>>(texts: T) -> Self {
        Self {
            texts: texts.into_iter().collect(),
            books: HashMap::new(),
        }
    }
}

impl<const N: usize> From<[(PathBuf, (u64, SharedString)); N]> for Buffers {
    fn from(texts: [(PathBuf, (u64, SharedString)); N]) -> Self {
        texts.into_iter().collect()
    }
}

/// A cell of a notebook that no tab shows.
#[derive(Debug, Deserialize)]
pub struct Closed {
    #[serde(default)]
    pub markup: bool,
    pub text: String,
    #[serde(default)]
    pub outputs: Vec<String>,
}

impl Book {
    /// A notebook that no tab shows. It has no formatted Markdown.
    pub fn closed(cells: Vec<Closed>) -> Self {
        let cells = cells.into_iter().map(|cell| {
            let outputs = cell.outputs.into_iter().enumerate();
            let outputs = outputs.map(|(index, text)| (Area::Output(index), text));
            let parts = std::iter::once((Area::Text, cell.text)).chain(outputs);
            let parts = parts.filter(|(_, text)| !text.is_empty());
            Cell {
                open: None,
                markup: cell.markup,
                formatted: false,
                parts: parts.map(|(area, text)| (area, text.into())).collect(),
            }
        });
        Self {
            cells: cells.collect(),
            open: false,
        }
    }

    /// The part of a cell with its version. The cell can have moved.
    pub fn part(&self, place: &InCell) -> Option<(Option<u64>, &SharedString)> {
        let cell = match &place.open {
            Some(open) => self.cells.iter().find(|cell| {
                let own = cell.open.as_ref();
                own.is_some_and(|own| own.handle == open.handle)
            }),
            None => self.cells.get(place.index),
        }?;
        let part = cell.parts.iter().find(|(area, _)| *area == place.area)?;
        Some((cell.open.as_ref().map(|open| open.version), &part.1))
    }
}

impl Buffers {
    pub fn new() -> Self {
        Self::default()
    }

    /// The files that a tab shows.
    pub fn open(&self) -> impl Iterator<Item = &PathBuf> {
        let books = self.books.iter().filter(|(_, book)| book.open);
        let books = books.map(|(path, _)| path);
        let texts = self.texts.keys();
        texts
            .filter(|path| !self.books.contains_key(*path))
            .chain(books)
    }

    pub fn is_open(&self, path: &Path) -> bool {
        match self.books.get(path) {
            Some(book) => book.open,
            None => self.texts.contains_key(path),
        }
    }

    /// Whether nobody has to read this file.
    pub fn is_known(&self, path: &Path) -> bool {
        self.texts.contains_key(path) || self.books.contains_key(path)
    }

    pub fn retain_paths(&mut self, mut stays: impl FnMut(&PathBuf) -> bool) {
        self.texts.retain(|path, _| stays(path));
        self.books.retain(|path, _| stays(path));
    }

    /// The text that a match is in, unless it has to be read from a file.
    pub fn source(&self, hit: &Match) -> Option<(Option<u64>, &SharedString)> {
        let Some(place) = &hit.cell else {
            let (version, text) = self.texts.get(&hit.path)?;
            return Some((Some(*version), text));
        };
        self.books.get(&hit.path)?.part(place)
    }
}

impl InCell {
    /// Only the text of a cell can change, and only in an open notebook.
    pub fn is_text(&self) -> bool {
        self.area == Area::Text && self.open.is_some()
    }
}

impl Match {
    pub fn spot(&self) -> Spot {
        Spot {
            cell: self.cell.as_ref().map(|cell| (cell.index, cell.area)),
            start: self.start,
        }
    }

    pub fn goal(&self) -> Option<Goal> {
        Some(Goal {
            cell: self.cell.clone()?,
            start: self.start,
            end: self.end,
            digest: self.digest,
        })
    }

    /// What a change of the match belongs to: the file, or the text of a cell.
    pub fn source(&self) -> &Path {
        let cell = self.cell.as_ref().filter(|cell| cell.is_text());
        let open = cell.and_then(|cell| cell.open.as_ref());
        open.map_or(&self.path, |open| &open.key)
    }

    /// Whether both are in the same text.
    pub fn is_beside(&self, other: &Self) -> bool {
        self.path == other.path && self.spot().cell == other.spot().cell
    }
}

impl Scan<'_> {
    pub(super) fn book(
        &self,
        path: &Path,
        book: &Book,
        stopped: &impl Fn() -> bool,
    ) -> Result<Option<Scanned>> {
        let in_editor = self.query.editor.is_some();
        let filters = match in_editor {
            true => Filters::EDITOR,
            false => self.query.cells,
        };
        let (mut hits, mut texts, mut modified) = (vec![], vec![], None);
        'cells: for (index, cell) in book.cells.iter().enumerate() {
            for (area, text) in &cell.parts {
                if !filters.has(*area, cell) {
                    continue;
                }
                let version = cell.open.as_ref().map(|open| open.version);
                let found = self.text(path, text.clone(), version, None, stopped)?;
                let Some(found) = found else {
                    continue;
                };
                modified = found.modified;
                if in_editor {
                    texts.push((found.hits.len(), text.clone()));
                }
                hits.extend(found.hits.into_iter().map(|mut hit| {
                    let place = InCell {
                        index,
                        area: *area,
                        open: cell.open.clone(),
                    };
                    if !place.is_text() {
                        (hit.replacement, hit.replacement_lines) = (None, 0);
                    }
                    hit.cell = Some(place);
                    hit
                }));
                // One more than fits says that something is missing.
                if hits.len() > self.limit {
                    break 'cells;
                }
            }
        }
        if stopped() || hits.is_empty() {
            return Ok(None);
        }
        Ok(Some(Scanned {
            hits,
            source: Source::Cells(texts),
            modified,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_follow_the_setting_and_the_menu() {
        let setting = json!({"markupSource": false, "codeOutput": false, "codeSource": 1});
        let mut filters = Filters::read(setting.as_object().unwrap());
        assert_eq!(filters.all(), [false, true, true, false]);
        filters.toggle(0);
        filters.toggle(1);
        assert_eq!(filters.all(), [true, false, true, false]);
        filters.toggle(2);
        filters.toggle(3);
        assert_eq!(filters.all(), [true, false, false, true]);
        assert_eq!(Filters::read(&Default::default()), Filters::default());
    }

    #[test]
    fn markdown_is_searched_as_it_is_shown() {
        let mut filters = Filters::default();
        assert!(!filters.text(true, true) && filters.text(true, false));
        assert!(filters.text(false, false));
        // Without the formatted text, the source of all cells counts.
        filters.formatted = false;
        assert!(filters.text(true, true));
        filters.source = false;
        filters.code = false;
        assert!(!filters.text(true, false) && !filters.text(false, false));
    }

    fn cell(handle: u64, parts: &[(Area, &'static str)]) -> Cell {
        Cell {
            open: Some(Open {
                handle,
                key: Path::new(&format!("cell:{handle}")).into(),
                version: handle + 10,
            }),
            markup: parts[0].0 == Area::Formatted,
            formatted: parts[0].0 == Area::Formatted,
            parts: (parts.iter())
                .map(|(area, text)| (*area, SharedString::from(*text)))
                .collect(),
        }
    }

    struct Folder {
        _dir: tempfile::TempDir,
        root: PathBuf,
        buffers: Buffers,
    }

    /// Two notebooks and a file. One of the notebooks is open.
    fn folder() -> Folder {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        fs::write(root.join("a.ipynb"), "cat in the file").unwrap();
        fs::write(root.join("b.ipynb"), "cat in the file").unwrap();
        fs::write(root.join("c.txt"), "a cat").unwrap();
        let cells = vec![
            cell(5, &[(Area::Formatted, "The cat")]),
            cell(
                3,
                &[
                    (Area::Text, "one\ncat = 1\ncat"),
                    (Area::Output(0), "no"),
                    (Area::Output(1), "x\ncat 2"),
                ],
            ),
        ];
        let mut buffers = Buffers::new();
        let book = Book { cells, open: true };
        buffers.books.insert(root.join("a.ipynb"), Arc::new(book));
        Folder {
            _dir: dir,
            root,
            buffers,
        }
    }

    fn query() -> Query {
        Query {
            term: "cat".into(),
            replace: Some("dog".into()),
            ..Default::default()
        }
    }

    fn shown(found: &Results) -> Vec<String> {
        let hits = found.hits.iter().map(|hit| {
            let name = hit.path.file_stem().unwrap().to_string_lossy();
            let place = hit.cell.as_ref().map(|cell| (cell.index, cell.area));
            format!("{name} {place:?} {}", hit.start.line)
        });
        hits.collect()
    }

    #[test]
    fn an_open_notebook_has_cells_instead_of_its_file() -> Result<()> {
        let Folder { root, buffers, .. } = &folder();
        let found = find(root, &query(), buffers, || false)?;
        assert_eq!(
            shown(&found),
            [
                "a Some((0, Formatted)) 0",
                "a Some((1, Text)) 1",
                "a Some((1, Text)) 2",
                "a Some((1, Output(1))) 1",
                "b None 0",
                "c None 0",
            ]
        );
        assert_eq!(found.files, 3);
        // Only the text of a cell gets something else.
        let new: Vec<_> = found.hits.iter().map(|hit| !hit.fixed()).collect();
        assert_eq!(new, [false, true, true, false, true, true]);
        assert!((found.hits.iter()).all(|hit| hit.fixed() == hit.replacement.is_none()));

        let only = |change: fn(&mut Query)| {
            let mut query = query();
            change(&mut query);
            shown(&find(root, &query, buffers, || false).unwrap()).len()
        };
        assert_eq!(only(|query| query.only_open = true), 4);
        assert_eq!(only(|query| query.exclude = "a.ipynb".into()), 2);
        assert_eq!(only(|query| query.include = "*.ipynb".into()), 5);
        assert_eq!(only(|query| query.rules.limit = 2), 2);
        assert_eq!(only(|query| query.term = "in the file".into()), 1);
        assert_eq!(only(|query| query.cells.toggle(1)), 5);
        assert_eq!(only(|query| query.cells.toggle(2)), 4);
        assert_eq!(only(|query| query.cells.toggle(3)), 5);
        Ok(())
    }

    #[test]
    fn a_closed_notebook_has_results_for_its_cells() -> Result<()> {
        let mut folder = folder();
        let cells = json!([
            {"markup": true, "text": "# A *cat*", "outputs": []},
            {"text": "", "outputs": ["one", "", "two\ncat"]},
        ]);
        let closed = Arc::new(Book::closed(serde_json::from_value(cells)?));
        let path = folder.root.join("b.ipynb");
        folder.buffers.books.insert(path.clone(), closed);
        let Folder { root, buffers, .. } = &folder;
        assert!(buffers.is_known(&path) && !buffers.is_open(&path));
        let mut query = query();
        query.include = "b.ipynb".into();
        let found = find(root, &query, buffers, || false)?;
        assert_eq!(
            shown(&found),
            ["b Some((0, Text)) 0", "b Some((1, Output(2))) 1"]
        );
        // Nobody has the text of a cell to change.
        assert!(found.hits.iter().all(Match::fixed));
        query.only_open = true;
        assert_eq!(find(root, &query, buffers, || false)?.hits.len(), 0);
        Ok(())
    }

    #[test]
    fn only_notebooks_that_a_search_covers_are_read() -> Result<()> {
        let Folder { root, buffers, .. } = &folder();
        let project = Project::single(root.clone());
        let list = |query: &Query| -> Vec<String> {
            let is_book = |path: &Path| {
                path.extension().is_some_and(|name| name == "ipynb") && !buffers.is_known(path)
            };
            let found = super::list(&project, &Default::default(), query, is_book, || false);
            let names = found.unwrap().into_iter();
            names
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        fs::write(root.join("d.ipynb"), "")?;
        let mut query = query();
        assert_eq!(list(&query), ["b.ipynb", "d.ipynb"]);
        query.include = "b.*, c.*".into();
        assert_eq!(list(&query), ["b.ipynb"]);
        query.exclude = "*.ipynb".into();
        assert!(list(&query).is_empty());
        Ok(())
    }

    #[test]
    fn a_replacement_changes_the_texts_of_cells() -> Result<()> {
        let Folder { root, buffers, .. } = &folder();
        let found = find(root, &query(), buffers, || false)?.hits;
        let hits: Vec<_> = found.into_iter().filter(|hit| !hit.fixed()).collect();
        let changed = changes(&hits, buffers)?;
        let first = &changed[0];
        assert_eq!(first.path, Path::new("cell:3"));
        assert_eq!(
            (first.version, &*first.text),
            (Some(13), "one\ndog = 1\ndog")
        );
        assert_eq!(changed.len(), 3);

        // It is the same cell after others came before it.
        let mut moved = buffers.clone();
        let book = moved.books.values_mut().next().unwrap();
        Arc::make_mut(book).cells.reverse();
        assert_eq!(changes(&hits[..1], &moved)?[0].text, "one\ndog = 1\ncat");
        // It has another text or is gone.
        let book = moved.books.values_mut().next().unwrap();
        Arc::make_mut(book).cells[0].parts[0].1 = "cat".into();
        assert!(changes(&hits[..1], &moved).is_err());
        moved.books.clear();
        assert!(changes(&hits[..1], &moved).is_err());
        Ok(())
    }

    #[test]
    fn copied_lines_come_from_the_part_with_the_match() -> Result<()> {
        let Folder { root, buffers, .. } = &folder();
        let found = find(root, &query(), buffers, || false)?.hits;
        let lines = full_lines(&found, buffers, |_| Encoding::Utf8);
        let lines: Vec<_> = lines.iter().map(|lines| lines.join("|")).collect();
        assert_eq!(
            lines,
            [
                "The cat",
                "cat = 1",
                "cat",
                "cat 2",
                "cat in the file",
                "a cat"
            ]
        );
        Ok(())
    }

    #[test]
    fn a_search_editor_has_the_lines_of_each_cell() -> Result<()> {
        let mut folder = folder();
        let book = folder.buffers.books.values_mut().next().unwrap();
        let more = cell(9, &[(Area::Text, "above\na cat\nbelow")]);
        Arc::make_mut(book).cells.push(more);
        let mut query = query();
        query.editor = Some(EditorOptions {
            context: 1,
            path: None,
        });
        query.include = "a.ipynb".into();
        let found = find(&folder.root, &query, &folder.buffers, || false)?;
        assert_eq!((found.hits.len(), found.files), (3, 1));
        let lines = found.lines.unwrap();
        let lines: Vec<_> = lines
            .iter()
            .map(|line| (line.file, line.cell, line.number, line.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (0, Some(1), 0, "one"),
                (0, Some(1), 1, "cat = 1"),
                (0, Some(1), 2, "cat"),
                (0, Some(2), 0, "above"),
                (0, Some(2), 1, "a cat"),
                (0, Some(2), 2, "below"),
            ]
        );
        Ok(())
    }
}
