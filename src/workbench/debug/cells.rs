//! Programs can stop in the cells of notebooks, too. A debugger knows a cell
//! by its address, as it knows a file by its path. The number in the address
//! stays with a cell until the notebook closes. The next time the cells get
//! new numbers in their order, so breakpoints have to follow.
use super::*;
use crate::workbench::texts::{cell_address, is_cell, with_number};
use gpui::EntityId;

/// The file of a cell, and which one it is on the page, counted from one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spot {
    pub file: PathBuf,
    pub number: usize,
    /// The notebook, if it is open.
    book: Option<String>,
}

impl Spot {
    /// What the address of a cell says without the notebook.
    fn told(path: &Path) -> Option<Self> {
        let (file, number) = cell_address(path)?;
        Some(Self {
            file,
            number: number as usize + 1,
            book: None,
        })
    }
}

/// What to do about a cell with breakpoints.
#[derive(Debug, PartialEq)]
enum Fate {
    Stays,
    /// It was deleted, and its breakpoints go with it.
    Gone,
    /// The notebook was closed, and the cell has this address from now on.
    Moved(PathBuf),
}

/// `now` is the place of the cell on a page, and `last` the one from before.
fn fate(path: &Path, last: Option<&Spot>, now: Option<&Spot>, open: &HashSet<&str>) -> Fate {
    let Some((last, book)) = last.and_then(|last| Some((last, last.book.as_deref()?))) else {
        return Fate::Stays;
    };
    if now.is_some_and(|now| now.book.as_deref() == Some(book)) {
        return Fate::Stays;
    }
    if open.contains(book) {
        return Fate::Gone;
    }
    match with_number(path, last.number as u64 - 1) {
        Some(next) if next != path => Fate::Moved(next),
        _ => Fate::Stays,
    }
}

impl Document {
    /// What debuggers call the text: the path of its file, or the address of
    /// a cell.
    pub(in crate::workbench) fn source(&self) -> Option<&Path> {
        let cell = || self.address.as_deref().filter(|key| is_cell(key));
        self.path.as_deref().or_else(cell)
    }
}

impl Tab {
    /// The text in which a program can stop: that of a file, or of the cell in
    /// which the user works.
    pub(in crate::workbench) fn source_text(&self) -> Option<&Document> {
        match self {
            Self::Notebook(book) => book.source_text(),
            tab => tab.doc(),
        }
    }

    /// The editor of that text, or of another one that is no file.
    pub(in crate::workbench) fn source_editor(&self) -> Option<&Entity<EditorState>> {
        match self {
            Self::Notebook(book) => book.source_text().map(|doc| &doc.editor),
            tab => tab.editor(),
        }
    }

    /// Whether this editor belongs to the tab, also as that of a cell.
    pub(super) fn has_editor(&self, editor: &Entity<EditorState>) -> bool {
        let has = |book: &crate::workbench::notebook::Notebook| {
            book.texts().any(|doc| doc.editor == *editor)
        };
        self.editor() == Some(editor) || self.book().is_some_and(has)
    }
}

impl Debugger {
    pub(super) fn spot<'a>(&'a self, path: &Path) -> Option<Cow<'a, Spot>> {
        if !is_cell(path) {
            return None;
        }
        let known = self.cells.get(path).map(Cow::Borrowed);
        known.or_else(|| Spot::told(path).map(Cow::Owned))
    }

    /// The name of a file, or such as "plan.ipynb • Cell 3".
    pub(in crate::workbench) fn source_name(&self, path: &Path) -> String {
        self.source_label(path, name)
    }

    /// The same with more of the path.
    pub(in crate::workbench) fn source_label(
        &self,
        path: &Path,
        label: impl FnOnce(&Path) -> String,
    ) -> String {
        match self.spot(path) {
            Some(spot) => {
                let text = format!("{} • Cell {}", label(&spot.file), spot.number);
                phrase(&text).into_owned()
            }
            None => label(path),
        }
    }

    /// The folder of a file, or of the notebook with a cell.
    pub(in crate::workbench) fn source_folder(&self, path: &Path) -> Option<PathBuf> {
        let spot = self.spot(path);
        let file = spot.as_ref().map_or(path, |spot| &spot.file);
        file.parent().map(Path::to_owned)
    }

    /// Whether a text has breakpoints, or the program stands in it.
    pub(super) fn has_marks(&self, path: &Path) -> bool {
        let frame = self.active_frame().and_then(|frame| frame.path.as_deref());
        frame == Some(path) || self.points.iter().any(|point| point.path == path)
    }

    /// The cells with breakpoints or with a frame of the program.
    fn marked_cells(&self) -> HashSet<PathBuf> {
        let points = self.points.iter().map(|point| &point.path);
        let frames = self.frames.iter().filter_map(|frame| frame.path.as_ref());
        let cells = points.chain(frames).filter(|path| is_cell(path));
        cells.cloned().collect()
    }
}

impl Workbench {
    /// The cell of an editor, also of a second editor of the notebook.
    pub(in crate::workbench) fn cell_behind(&self, editor: EntityId) -> Option<&Document> {
        let doc = self.text_behind(editor)?;
        (doc.path.is_none() && doc.source().is_some()).then_some(doc)
    }

    /// Whether a cell has a column for breakpoints. Without a debugger for its
    /// language there would never be anything in it.
    pub(in crate::workbench) fn has_lane(&self, doc: &Document) -> bool {
        self.lanes(std::iter::once(doc)) == [true]
    }

    /// The same for the cells of one notebook, which often share a language.
    pub(in crate::workbench) fn lanes<'a>(
        &self,
        cells: impl Iterator<Item = &'a Document>,
    ) -> Vec<bool> {
        let mut known = HashMap::new();
        let lane = |doc: &'a Document| {
            let Some(path) = doc.source() else {
                return false;
            };
            let language = doc.language();
            let [shows, takes] = *known.entry(language).or_insert_with(|| {
                let shows = self.settings.has_icon_column(doc.place(), language);
                [shows, shows && self.can_break_in(doc)]
            });
            takes || shows && self.debug.has_marks(path)
        };
        cells.map(lane).collect()
    }

    /// Learn where the cells with breakpoints are, and let the breakpoints
    /// follow when cells are deleted or the notebook closes.
    pub(in crate::workbench) fn sync_cell_points(&mut self, cx: &mut Context<Self>) {
        let wanted = self.debug.marked_cells();
        if wanted.is_empty() {
            self.debug.cells.clear();
            return;
        }
        let (mut now, mut open) = (HashMap::new(), HashSet::new());
        for tab in &self.tabs {
            let Tab::Notebook(book) = tab else { continue };
            open.insert(book.id.as_str());
            for (index, doc) in book.texts().enumerate() {
                let key = doc.source().filter(|key| wanted.contains(*key));
                if let Some(key) = key {
                    let spot = Spot {
                        file: book.path.clone().unwrap_or_else(|| (&book.title).into()),
                        number: index + 1,
                        book: Some(book.id.clone()),
                    };
                    now.insert(key.to_owned(), spot);
                }
            }
        }
        let (mut gone, mut moved) = (HashSet::new(), HashMap::new());
        for path in wanted {
            let last = self.debug.cells.get(&path);
            match fate(&path, last, now.get(&path), &open) {
                Fate::Stays => {}
                Fate::Gone => _ = gone.insert(path),
                Fate::Moved(next) => _ = moved.insert(path, next),
            }
        }
        if self.debug.cells != now {
            self.debug.cells = now;
            self.debug.sort_points();
        }
        if !moved.is_empty() {
            for point in &mut self.debug.points {
                if let Some(next) = moved.get(&point.path) {
                    point.path.clone_from(next);
                }
            }
            self.debug.sort_points();
            self.send(json!({"type":"debug", "action":"sync", "points":self.debug.points}));
        }
        let points = self.debug.points.iter();
        let gone = points.filter(|point| gone.contains(&point.path));
        let gone: Vec<_> = gone.map(|point| point.id.clone()).collect();
        if !gone.is_empty() {
            self.change_points(&Change::remove(gone), cx);
        }
    }

    /// Learn where a cell is before the next frame.
    pub(super) fn learn_cell(&mut self, path: &Path) {
        let cell = is_cell(path).then(|| self.cell_at(path)).flatten();
        let Some((book, number)) = cell else {
            return;
        };
        let spot = Spot {
            file: book.path.clone().unwrap_or_else(|| (&book.title).into()),
            number,
            book: Some(book.id.clone()),
        };
        self.debug.cells.insert(path.to_owned(), spot);
    }

    /// The same for all frames of the program.
    pub(super) fn learn_cells(&mut self) {
        for path in self.debug.marked_cells() {
            self.learn_cell(&path);
        }
    }

    /// The breakpoints as the next start needs them. Notebooks that are open
    /// now number their cells again then.
    pub(in crate::workbench) fn lasting_points(&self) -> Vec<Breakpoint> {
        let mut points = self.debug.points.clone();
        for point in &mut points {
            let spot = self.debug.cells.get(&point.path);
            let spot = spot.filter(|spot| spot.book.is_some());
            let next = spot.and_then(|spot| with_number(&point.path, spot.number as u64 - 1));
            point.path = next.unwrap_or_else(|| std::mem::take(&mut point.path));
        }
        points
    }

    /// The program waits in these cells. How long they run says nothing now.
    pub(super) fn pause_cells(&mut self) {
        let frames = self.debug.frames.iter();
        let keys = frames.filter_map(|frame| frame.path.clone());
        let keys: HashSet<_> = keys.filter(|key| is_cell(key)).collect();
        if !keys.is_empty() {
            let books = self.tabs.iter_mut().filter_map(Tab::book_mut);
            books.for_each(|book| book.pause(&keys));
        }
    }

    /// The page of a notebook scrolls until the rows below a line of this
    /// editor are on it.
    pub(in crate::workbench) fn show_below_line(
        &mut self,
        editor: &Entity<EditorState>,
        line: usize,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        for book in self.tabs.iter_mut().filter_map(Tab::book_mut) {
            book.show_below(editor, line, rows, cx);
        }
        cx.notify();
    }

    /// A press beside a line of a cell. The cell gets the keyboard first, also
    /// in a second editor of the notebook, so that the line is one of the
    /// active editor.
    pub(in crate::workbench) fn press_in_cell(
        &mut self,
        editor: &Entity<EditorState>,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = beside::pressed(editor.read(cx), event);
        let line = line.filter(|_| self.cell_behind(editor.entity_id()).is_some());
        let Some(line) = line else {
            return false;
        };
        let is_cell = self.go_into_cell(editor, w, cx).is_some();
        if is_cell {
            self.press_line(line, event, w, cx);
        }
        is_cell
    }

    /// The keyboard goes to the text of a cell. Returns its editor, which can
    /// be another one than before: the editors of a notebook change places when
    /// another one becomes active.
    pub(in crate::workbench) fn go_into_cell(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EditorState>> {
        let (ix, book, cell) = (self.tabs.iter().enumerate()).find_map(|(ix, tab)| {
            let book = tab.book()?;
            Some((ix, book.id.clone(), book.cell_with(editor)?))
        })?;
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        self.enter_cell(&book, cell, cx);
        let editor = self.tabs.get(self.active)?.source_editor()?.clone();
        w.focus(&editor.focus_handle(cx), cx);
        Some(editor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: &str = "vscode-notebook-cell:/c%3A/work/plan%20b.gpnb#";

    fn key(cell: &str) -> PathBuf {
        format!("{CELL}{cell}sZmlsZQ%3D%3D").into()
    }

    fn spot(number: usize, book: Option<&str>) -> Spot {
        Spot {
            file: "plan b.gpnb".into(),
            number,
            book: book.map(str::to_owned),
        }
    }

    #[test]
    fn breakpoints_follow_their_cells() {
        let (path, open) = (key("X11"), HashSet::from(["one"]));
        let last = spot(3, Some("one"));
        let fate = |last: Option<&Spot>, now: Option<&Spot>| super::fate(&path, last, now, &open);
        // Nobody has seen the cell on a page yet.
        assert_eq!(fate(None, None), Fate::Stays);
        assert_eq!(fate(Some(&spot(9, None)), None), Fate::Stays);
        assert_eq!(fate(None, Some(&last)), Fate::Stays);
        // It can have another number now.
        assert_eq!(fate(Some(&spot(2, Some("one"))), Some(&last)), Fate::Stays);
        assert_eq!(fate(Some(&last), None), Fate::Gone);
        // The notebook is closed, or open once more with new cells.
        let last = spot(3, Some("two"));
        assert_eq!(fate(Some(&last), None), Fate::Moved(key("W2")));
        let now = spot(8, Some("one"));
        assert_eq!(fate(Some(&last), Some(&now)), Fate::Moved(key("W2")));
        let last = spot(9, Some("two"));
        assert_eq!(fate(Some(&last), None), Fate::Stays);
    }

    #[test]
    fn a_cell_has_the_name_of_its_notebook_and_a_number() {
        let mut debug = Debugger::default();
        let path = key("W2");
        assert_eq!(debug.source_name(&path), "plan b.gpnb • Cell 3");
        debug.cells.insert(path.clone(), spot(5, Some("one")));
        assert_eq!(debug.source_name(&path), "plan b.gpnb • Cell 5");
        let short = |path: &Path| format!("notes/{}", name(path));
        let label = debug.source_label(&path, short);
        assert_eq!(label, "notes/plan b.gpnb • Cell 5");
        assert_eq!(debug.source_name(Path::new("src/main.rs")), "main.rs");
        let folder = debug.source_folder(Path::new("src/main.rs"));
        assert_eq!(folder.as_deref(), Some(Path::new("src")));
    }
}
