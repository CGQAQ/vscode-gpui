//! Breadcrumbs: the folders of a file, the file and the symbols around the
//! cursor, above the text. Each part opens a list of what is beside it.
use super::*;
use gpui::{App, KeyDownEvent, Keystroke, OperatingSystem, ScrollHandle};
use outline::model::{Sort, Tree, View};
use std::collections::HashSet;
use tree_find::{Names, Query};
use workspace::{Project, beside};

pub(super) const TOGGLE: &str = "breadcrumbs.toggle";
pub(super) const COPY: &str = "breadcrumbs.copyPath";
pub(super) const FOCUS: &str = "breadcrumbs.focus";
pub(crate) const PICK: &str = "breadcrumbs.focusAndSelect";
pub(super) const TURN_ON: &str = "breadcrumbs.toggleToOn";
const NEXT: &str = "breadcrumbs.focusNext";
const PREVIOUS: &str = "breadcrumbs.focusPrevious";
const NEXT_LIST: &str = "breadcrumbs.focusNextWithPicker";
const PREVIOUS_LIST: &str = "breadcrumbs.focusPreviousWithPicker";
const OPEN: &str = "breadcrumbs.selectFocused";
const SHOW: &str = "breadcrumbs.revealFocused";
const SHOW_BESIDE: &str = "breadcrumbs.revealFocusedFromTreeAside";
const LEAVE: &str = "breadcrumbs.selectEditor";

const ENABLED: &str = "breadcrumbs.enabled";
const IN_NEW: &str = "breadcrumbs.showInUntitledFiles";
const REPLACE_NEXT: &str = "editor.action.inPlaceReplace.down";

pub(super) fn handles(id: &str) -> bool {
    id.strip_prefix("breadcrumbs.").is_some()
}

/// Keys while a part has the keyboard, and while its list is open.
const PARTS: [(&str, &str); 9] = [
    (NEXT, "right"),
    (NEXT, "secondary-right"),
    (PREVIOUS, "left"),
    (PREVIOUS, "secondary-left"),
    (OPEN, "enter"),
    (OPEN, "down"),
    (SHOW, "space"),
    (SHOW, "secondary-enter"),
    (LEAVE, "escape"),
];
const LISTS: [(&str, &str); 4] = [
    (NEXT_LIST, "secondary-right"),
    (PREVIOUS_LIST, "secondary-left"),
    (SHOW_BESIDE, "secondary-enter"),
    (LEAVE, "escape"),
];

/// Cmd and the arrows already have a meaning on macOS.
fn on(keys: &'static str, os: OperatingSystem) -> &'static str {
    match keys {
        "secondary-right" if os == OperatingSystem::Mac => "alt-right",
        "secondary-left" if os == OperatingSystem::Mac => "alt-left",
        keys => keys,
    }
}

pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    (PARTS.into_iter().chain(LISTS)).map(move |(id, keys)| (id, on(keys, os)))
}

fn shortcut(key: &Keystroke, list: bool, os: OperatingSystem) -> Option<&'static str> {
    let keys: &[_] = if list { &LISTS } else { &PARTS };
    let is = |keys: &'static str| {
        Keystroke::parse_with_os(on(keys, os), os)
            .is_ok_and(|wanted| wanted.key == key.key && wanted.modifiers == key.modifiers)
    };
    keys.iter().find(|(_, keys)| is(keys)).map(|(id, _)| *id)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Part {
    Folder {
        name: String,
        path: PathBuf,
    },
    File(PathBuf),
    /// By its place in the tree of symbols.
    Symbol(usize),
    /// The file has symbols, but the cursor is in none of them.
    Symbols,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    All,
    Last,
    Nothing,
}

impl Shown {
    fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("off") => Self::Nothing,
            Some("last") => Self::Last,
            _ => Self::All,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Options {
    enabled: bool,
    pub icons: bool,
    files: Shown,
    symbols: Shown,
    sort: Sort,
    hidden: [bool; outline::KINDS.len()],
    /// In a notebook, other settings choose what is shown.
    cells: Option<notebook::Shown>,
}

impl Options {
    fn read(settings: &settings::Settings, path: &Path, language: &str, book: bool) -> Self {
        let get = |key: &str| settings.at(Some(path), key, language);
        Self {
            enabled: get(ENABLED) != false,
            icons: get("breadcrumbs.icons") != false,
            files: Shown::read(get("breadcrumbs.filePath")),
            symbols: Shown::read(get("breadcrumbs.symbolPath")),
            sort: match get("breadcrumbs.symbolSortOrder").as_str() {
                Some("name") => Sort::Name,
                Some("type") => Sort::Category,
                _ => Sort::Position,
            },
            hidden: outline::KINDS
                .map(|kind| get(&kind.replacen("outline", "breadcrumbs", 1)) == false),
            cells: book.then(|| notebook::Shown::read(settings, Some(path))),
        }
    }

    /// Whether a kind ends the way to the cursor.
    fn hides(&self, kind: u32) -> bool {
        if let Some(cells) = self.cells {
            return cells.hides_in_crumbs(kind);
        }
        self.hidden.get(kind as usize).copied().unwrap_or_default()
    }
}

/// What an editor shows.
struct Subject {
    path: PathBuf,
    language: String,
    version: u64,
    book: bool,
}

/// Where an editor was before a list showed other places in it.
enum Before {
    Text(linked::Position),
    Cells(notebook::Before),
}

/// The folders from the top down, and the file.
fn place(project: &Project, path: &Path) -> Vec<Part> {
    // The folders of an address are not on the disk.
    if document::scheme(path).is_some() {
        return vec![Part::File(path.to_owned())];
    }
    let relative = project.relative(path);
    let mut parts = vec![Part::File(path.to_owned())];
    let mut at = path;
    let folders = relative.parent().into_iter().flat_map(Path::components);
    // The top of a disk is only a separator, and a drive in front of it
    // stands for both.
    for name in folders
        .filter(|name| *name != std::path::Component::RootDir)
        .rev()
    {
        at = at.parent().unwrap_or(at);
        parts.push(Part::Folder {
            name: name.as_os_str().to_string_lossy().into_owned(),
            path: at.to_owned(),
        });
    }
    parts.reverse();
    parts
}

fn parts(project: &Project, path: &Path, options: &Options, tree: &Tree, at: Pos) -> Vec<Part> {
    let mut parts = place(project, path);
    match options.files {
        Shown::All => {}
        Shown::Last => drop(parts.drain(..parts.len() - 1)),
        Shown::Nothing => parts.clear(),
    }
    if options.symbols == Shown::Nothing || tree.is_empty() {
        return parts;
    }
    let mut symbols = tree.path_at(at, &|kind| options.hides(kind));
    if symbols.is_empty() {
        parts.push(Part::Symbols);
    } else if options.symbols == Shown::Last {
        symbols.drain(..symbols.len() - 1);
    }
    parts.extend(symbols.into_iter().map(Part::Symbol));
    parts
}

/// The breadcrumbs of one group.
pub(super) struct Pane {
    session: u64,
    group: usize,
    path: PathBuf,
    pub language: String,
    /// The version that the host knows about.
    version: Option<u64>,
    observing: bool,
    task: Option<Task<()>>,
    options: Option<Options>,
    pub tree: Tree,
    pub parts: Vec<Part>,
    pub scroll: ScrollHandle,
}

impl Pane {
    pub fn options(&self) -> Option<Options> {
        self.options
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn shown(&self) -> bool {
        self.options.is_some_and(|options| options.enabled)
    }

    /// Bring a part into sight. There is an arrow between two parts, and a
    /// margin after the last one.
    fn reveal(&self, part: usize) {
        let item = match self.parts.len() {
            0 => 0,
            count if part + 1 >= count => 2 * count - 1,
            _ => 2 * part,
        };
        self.scroll.scroll_to_item(item);
    }

    fn names(&self) -> Vec<&str> {
        let symbols = self.parts.iter().filter_map(|part| match part {
            Part::Symbol(ix) => Some(self.tree.item(*ix).symbol.name.as_str()),
            _ => None,
        });
        symbols.collect()
    }
}

pub(super) enum Rows {
    Files {
        /// `None` for the folders of a workspace.
        folder: Option<PathBuf>,
        open: HashSet<PathBuf>,
        rows: Vec<beside::Row>,
    },
    Symbols {
        /// Symbols start closed. These are open.
        open: HashSet<String>,
        rows: Vec<outline::model::Row>,
    },
}

pub(super) struct List {
    group: usize,
    pub part: usize,
    path: PathBuf,
    pub rows: Rows,
    pub selected: Option<usize>,
    /// The row that the editor shows.
    shown: Option<usize>,
    /// Where the editor was before it showed a row.
    before: Option<Before>,
    /// What rows need to have, while a search hides the others.
    wanted: Option<Query>,
    pub scroll: UniformListScrollHandle,
}

impl List {
    pub fn len(&self) -> usize {
        match &self.rows {
            Rows::Files { rows, .. } => rows.len(),
            Rows::Symbols { rows, .. } => rows.len(),
        }
    }

    /// How deep each row is, and whether it is open.
    pub fn lines(&self) -> Vec<(usize, Option<bool>)> {
        match &self.rows {
            Rows::Files { rows, .. } => rows.iter().map(|row| (row.depth, row.open)).collect(),
            Rows::Symbols { rows, .. } => rows.iter().map(|row| (row.depth, row.open)).collect(),
        }
    }

    pub fn depth(&self, row: usize) -> Option<usize> {
        match &self.rows {
            Rows::Files { rows, .. } => rows.get(row).map(|row| row.depth),
            Rows::Symbols { rows, .. } => rows.get(row).map(|row| row.depth),
        }
    }

    pub fn select(&mut self, row: usize) {
        self.selected = Some(row);
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }
}

pub(super) struct Crumbs {
    panes: Vec<Pane>,
    next: u64,
    pub focus: FocusHandle,
    /// The part of the active group that has the keyboard.
    pub at: Option<usize>,
    pub list: Option<List>,
    /// The size of the window, which limits the list.
    pub room: gpui::Size<gpui::Pixels>,
}

impl Crumbs {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            panes: vec![],
            next: 0,
            focus: cx.focus_handle(),
            at: None,
            list: None,
            room: Default::default(),
        }
    }

    pub fn pane(&self, group: usize) -> Option<&Pane> {
        self.panes.iter().find(|pane| pane.group == group)
    }

    /// The symbols of a file that is in front of a group.
    pub fn of(&self, path: &Path) -> Option<&Pane> {
        self.panes.iter().find(|pane| pane.path() == path)
    }

    /// Whether the editor shows a symbol of the list.
    pub fn previews(&self) -> bool {
        (self.list.as_ref()).is_some_and(|list| list.before.is_some())
    }

    /// Settings may have changed.
    pub fn configure(&mut self) {
        for pane in &mut self.panes {
            pane.options = None;
        }
    }

    /// The next host has to hear about the documents again.
    pub fn disconnect(&mut self) {
        for pane in &mut self.panes {
            pane.version = None;
            pane.observing = false;
            pane.task = None;
        }
    }
}

impl Workbench {
    fn crumb_target(&self, group: usize) -> Option<(usize, Subject)> {
        if self.groups.hides(group) {
            return None;
        }
        let ix = self.groups.selected(group)?;
        let doc = match self.tabs.get(ix)? {
            Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) => self.text_of(ix)?,
            Tab::Notebook(book) | Tab::Twin(book) => {
                let subject = Subject {
                    path: book.path.clone()?,
                    language: String::new(),
                    version: book.outline_version(),
                    book: true,
                };
                return Some((ix, subject));
            }
            Tab::Search(page) => {
                let subject = Subject {
                    path: page.path()?.to_owned(),
                    language: String::new(),
                    version: 0,
                    book: false,
                };
                return Some((ix, subject));
            }
            _ => return None,
        };
        let is_new = document::scheme(doc.key()?) == Some("untitled");
        if is_new && self.settings.at(None, IN_NEW, doc.language()) != true {
            return None;
        }
        // A merge says in its own headers what it shows.
        let subject = Subject {
            path: doc.key()?.to_owned(),
            language: doc.language().to_owned(),
            version: doc.version,
            book: false,
        };
        self.merge_for(doc).is_none().then_some((ix, subject))
    }

    /// Called for each frame, so that no change of an editor is missed.
    pub(super) fn sync_crumbs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut old = std::mem::take(&mut self.crumbs.panes);
        if self.leads(w, cx) {
            self.crumbs.room = w.viewport_size();
        }
        let mut renewed = None;
        for group in 0..self.groups.len() {
            let Some((ix, subject)) = self.crumb_target(group) else {
                continue;
            };
            let Subject {
                path,
                language,
                version,
                book,
            } = subject;
            let same =
                |pane: &Pane| pane.group == group && pane.path == path && pane.language == language;
            let mut pane = match old.iter().position(same) {
                Some(at) => old.swap_remove(at),
                None => {
                    self.crumbs.next += 1;
                    Pane {
                        session: self.crumbs.next,
                        group,
                        path,
                        language,
                        version: None,
                        observing: false,
                        task: None,
                        options: None,
                        tree: Tree::default(),
                        parts: vec![],
                        scroll: ScrollHandle::new(),
                    }
                }
            };
            let options = *pane.options.get_or_insert_with(|| {
                Options::read(&self.settings, &pane.path, &pane.language, book)
            });
            // Its outline belongs to the text and not to the file.
            let search = matches!(self.tabs[ix], Tab::Search(_));
            let wanted = options.enabled && options.symbols != Shown::Nothing && !search;
            if !wanted {
                pane.version = None;
                pane.task = None;
                pane.tree = Tree::default();
                if std::mem::take(&mut pane.observing) {
                    self.send(json!({"type":"dismissCrumbs", "session":pane.session}));
                }
            } else if let Some(book) = self.tabs[ix].book() {
                if pane.version != Some(version) {
                    pane.version = Some(version);
                    pane.tree = Tree::new(book.outline_entries());
                    renewed = Some(group);
                }
            } else if self.host.is_some() && pane.version != Some(version) {
                // Wait until typing pauses, and pass over files on the way.
                let pause = if pane.version.is_some() { 250 } else { 60 };
                pane.version = Some(version);
                let session = pane.session;
                pane.task = Some(cx.spawn(async move |this, cx| {
                    let pause = Duration::from_millis(pause);
                    cx.background_executor().timer(pause).await;
                    let _ = this.update(cx, |app, _| app.request_crumbs(session));
                }));
            }
            self.set_parts(ix, &mut pane, cx);
            self.crumbs.panes.push(pane);
        }
        for pane in old.iter().filter(|pane| pane.observing) {
            self.send(json!({"type":"dismissCrumbs", "session":pane.session}));
        }
        if let Some(group) = renewed {
            self.forget_symbol_rows(group, cx);
        }
        self.sync_crumb_list(w, cx);
    }

    fn set_parts(&self, ix: usize, pane: &mut Pane, cx: &App) {
        let Some(options) = &pane.options else {
            return;
        };
        let at = match &self.tabs[ix] {
            Tab::Notebook(book) | Tab::Twin(book) => book.outline_position(),
            tab => {
                let Some(editor) = tab.editor() else { return };
                let editor = editor.read(cx);
                Pos::at(editor.text(), editor.cursor())
            }
        };
        let project = &self.workspace.project;
        let next = parts(project, &pane.path, options, &pane.tree, at);
        if next != pane.parts {
            pane.parts = next;
            pane.reveal(pane.parts.len());
        }
    }

    fn request_crumbs(&mut self, session: u64) {
        let panes = &mut self.crumbs.panes;
        let Some(pane) = panes.iter_mut().find(|pane| pane.session == session) else {
            return;
        };
        pane.observing = true;
        let event = json!({"type":"crumbs", "session":session,
            "path":pane.path, "version":pane.version});
        self.send(event);
    }

    pub(super) fn receive_crumbs(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<host::Symbol>,
        cx: &mut Context<Self>,
    ) {
        let current = |pane: &Pane| {
            pane.session == session && pane.path == path && pane.version == Some(version)
        };
        let Some(at) = self.crumbs.panes.iter().position(current) else {
            return;
        };
        let mut pane = self.crumbs.panes.swap_remove(at);
        pane.tree = Tree::new(items);
        let group = pane.group;
        if let Some(ix) = self.groups.selected(group) {
            self.set_parts(ix, &mut pane, cx);
        }
        self.crumbs.panes.push(pane);
        self.forget_symbol_rows(group, cx);
        cx.notify();
    }

    /// The rows of a list stand for symbols that are gone.
    fn forget_symbol_rows(&mut self, group: usize, cx: &mut Context<Self>) {
        let list = self.crumbs.list.as_ref();
        if list.is_some_and(|list| list.group == group && matches!(list.rows, Rows::Symbols { .. }))
        {
            self.close_crumb_list(true, cx);
        }
    }

    /// The list belongs to one file and to the keyboard. The editor shows the
    /// symbol that is selected in it.
    fn sync_crumb_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        let pane = self.crumbs.pane(group).filter(|pane| pane.shown());
        let parts = pane.map_or(0, |pane| pane.parts.len());
        let path = pane.map(|pane| pane.path.clone());
        let list = list_commands::List::Crumbs;
        let focused = self.crumbs.focus.is_focused(w) || self.search_focused(list, w, cx);
        if let Some(list) = &self.crumbs.list
            && (!focused
                || list.group != group
                || list.part >= parts
                || path.as_ref() != Some(&list.path))
        {
            self.close_crumb_list(true, cx);
        }
        self.crumbs.at = self.crumbs.at.filter(|at| focused && *at < parts);
        if focused && self.crumbs.at.is_none() {
            return cx.defer_here(w, |app, w, cx| app.focus_editor(w, cx));
        }
        self.show_crumb_row(cx);
    }

    fn show_crumb_row(&mut self, cx: &mut Context<Self>) {
        let pane = self.crumbs.pane(self.groups.focused());
        let (Some(list), Some(pane)) = (&self.crumbs.list, pane) else {
            return;
        };
        let (Rows::Symbols { rows, .. }, Some(row)) = (&list.rows, list.selected) else {
            return;
        };
        let Some(row) = rows.get(row).filter(|_| list.shown != list.selected) else {
            return;
        };
        let symbol = &pane.tree.item(row.item).symbol;
        if symbol.is_provider() {
            return;
        }
        if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
            let (id, symbol) = (book.id.clone(), symbol.clone());
            let before = self.book_place().map(Before::Cells);
            if let Some(list) = &mut self.crumbs.list {
                list.before = list.before.take().or(before);
                list.shown = list.selected;
            }
            return self.point_at_entry(&id, &symbol, cx);
        }
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor).cloned() else {
            return;
        };
        let (start, end) = (symbol.start, symbol.end);
        let version = pane.version.unwrap_or_default();
        if let Some(list) = &mut self.crumbs.list {
            let position = || Before::Text(linked::Position::capture(editor.read(cx)));
            list.before.get_or_insert_with(position);
            list.shown = list.selected;
        }
        let lines = start.line..end.line.max(start.line) + 1;
        (self.found.marks).point_at(editor.entity_id(), version, lines);
        Self::reveal_editor(&editor, start, end, 2, cx);
        cx.notify();
    }

    /// `back` returns the editor to where it was before the list.
    fn close_crumb_list(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(list) = self.crumbs.list.take() else {
            return;
        };
        cx.notify();
        let Some(before) = list.before else {
            return;
        };
        self.found.marks.point_away();
        self.point_away_from_cells();
        let before = match before {
            Before::Text(before) => before,
            Before::Cells(before) if back => return self.return_to_book(&before),
            Before::Cells(_) => return,
        };
        let tab = self.groups.selected(list.group).filter(|_| back);
        if let Some(editor) = tab.and_then(|ix| self.tabs[ix].editor()) {
            editor.clone().update(cx, |editor, cx| {
                // A click in the text has chosen another place.
                if before.selects(editor) {
                    before.restore(editor, cx);
                }
            });
        }
    }

    fn leave_crumbs(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.close_crumb_list(back, cx);
        self.crumbs.at = None;
        self.focus_editor(w, cx);
        cx.notify();
    }

    pub(super) fn sift_crumbs(&mut self, wanted: Option<Query>) {
        let Some(mut list) = self.crumbs.list.take() else {
            return;
        };
        if let Some(pane) = self.crumbs.pane(list.group) {
            let ids = |rows: &Rows| -> Vec<String> {
                match rows {
                    Rows::Files { rows, .. } => {
                        let rows = rows.iter();
                        rows.map(|row| row.path.to_string_lossy().into_owned())
                            .collect()
                    }
                    Rows::Symbols { rows, .. } => {
                        let rows = rows.iter();
                        rows.map(|row| pane.tree.id(row.item).to_owned()).collect()
                    }
                }
            };
            let before = ids(&list.rows);
            list.wanted = wanted;
            self.crumb_rows(pane, &mut list.rows, list.wanted.as_ref());
            // The same row stays selected, and the editor does not move.
            let after = ids(&list.rows);
            let place = |row: Option<usize>| {
                let id = before.get(row?)?;
                after.iter().position(|other| other == id)
            };
            list.shown = place(list.shown);
            list.selected = place(list.selected);
        }
        self.crumbs.list = Some(list);
    }

    /// Fill the list. A search hides the rows that do not fit.
    fn crumb_rows(&self, pane: &Pane, rows: &mut Rows, wanted: Option<&Query>) {
        match rows {
            Rows::Files { folder, open, rows } => {
                let files = &self.workspace;
                *rows = beside::rows(&files.project, &files.excludes, folder.as_deref(), open);
                if let Some(query) = wanted {
                    let all = std::mem::take(rows);
                    let names = |row: &beside::Row| vec![name(&row.path)];
                    *rows = query.sift(all, |row| row.depth, names);
                }
            }
            Rows::Symbols { open, rows } => {
                let Some(options) = pane.options else {
                    return;
                };
                // A search looks into closed symbols, too.
                let none = HashSet::new();
                *rows = pane.tree.rows(&View {
                    sort: options.sort,
                    query: "",
                    fuzzy: false,
                    filter: false,
                    hidden: &|kind| match options.cells {
                        Some(cells) => cells.hides(kind),
                        None => options.hides(kind),
                    },
                    turned: if wanted.is_some() { &none } else { open },
                    start_open: wanted.is_some(),
                });
                if let Some(query) = wanted {
                    type Row = outline::model::Row;
                    let name = |row: &Row| vec![pane.tree.item(row.item).symbol.name.clone()];
                    let mut found = query.sift(std::mem::take(rows), |row| row.depth, name);
                    for row in found.iter_mut().filter(|row| row.open.is_some()) {
                        row.open = Some(open.contains(pane.tree.id(row.item)));
                    }
                    let closed = |row: &Row| row.open == Some(false);
                    *rows = tree_find::fold(found, |row| row.depth, closed);
                }
            }
        }
    }

    /// A click on a part. The second one closes its list.
    pub(super) fn click_crumb(
        &mut self,
        group: usize,
        part: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.crumbs.list.as_ref();
        if list.is_some_and(|list| (list.group, list.part) == (group, part)) {
            return self.leave_crumbs(true, w, cx);
        }
        if let Some(ix) = self.groups.selected(group)
            && self.active != ix
        {
            self.activate(ix, w, cx);
        }
        self.open_crumb(part, w, cx);
    }

    /// Show what is beside a part in the active group.
    fn open_crumb(&mut self, part: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.close_crumb_list(true, cx);
        let group = self.groups.focused();
        let Some(pane) = self.crumbs.pane(group) else {
            return;
        };
        let Some(wanted) = pane.parts.get(part).cloned() else {
            return;
        };
        if matches!(&wanted, Part::File(path) if document::scheme(path).is_some()) {
            return;
        }
        let files = |folder: Option<&Path>| Rows::Files {
            folder: folder.map(Path::to_owned),
            open: HashSet::new(),
            rows: vec![],
        };
        let project = &self.workspace.project;
        let mut rows = match &wanted {
            Part::Folder { path, .. } if project.multi() && project.is_root(path) => files(None),
            Part::Folder { path, .. } | Part::File(path) => {
                files(Some(path.parent().unwrap_or(path)))
            }
            Part::Symbol(_) | Part::Symbols => {
                let open = match wanted {
                    Part::Symbol(ix) => pane.tree.above(ix).map(str::to_owned).collect(),
                    _ => HashSet::new(),
                };
                Rows::Symbols { open, rows: vec![] }
            }
        };
        self.crumb_rows(pane, &mut rows, None);
        let selected = match (&rows, &wanted) {
            (Rows::Files { rows, .. }, Part::Folder { path, .. } | Part::File(path)) => {
                rows.iter().position(|row| row.path == *path)
            }
            (Rows::Symbols { rows, .. }, Part::Symbol(ix)) => {
                rows.iter().position(|row| row.item == *ix)
            }
            _ => None,
        };
        let scroll = UniformListScrollHandle::new();
        if let Some(row) = selected {
            scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        let path = pane.path.clone();
        self.crumbs.list = Some(List {
            group,
            part,
            path,
            rows,
            selected,
            shown: None,
            before: None,
            wanted: None,
            scroll,
        });
        self.crumbs.at = Some(part);
        self.forget_search(list_commands::List::Crumbs);
        w.focus(&self.crumbs.focus, cx);
        cx.notify();
    }

    pub(super) fn turn_crumb_row(&mut self, row: usize) {
        let Some(mut list) = self.crumbs.list.take() else {
            return;
        };
        let Some(pane) = self.crumbs.pane(list.group) else {
            return;
        };
        match &mut list.rows {
            Rows::Files { open, rows, .. } => {
                if let Some(row) = rows.get(row)
                    && !open.remove(&row.path)
                {
                    open.insert(row.path.clone());
                }
            }
            Rows::Symbols { open, rows } => {
                if let Some(row) = rows.get(row) {
                    let id = pane.tree.id(row.item);
                    if !open.remove(id) {
                        open.insert(id.to_owned());
                    }
                }
            }
        }
        self.crumb_rows(pane, &mut list.rows, list.wanted.as_ref());
        // The rows below have moved.
        list.selected = Some(row);
        list.shown = Some(row);
        self.crumbs.list = Some(list);
    }

    pub(super) fn click_crumb_row(
        &mut self,
        row: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.takes_pinned(list_commands::List::Crumbs, row, event, w, cx) {
            return;
        }
        let Some(list) = &mut self.crumbs.list else {
            return;
        };
        list.select(row);
        let folder = matches!(&list.rows, Rows::Files { rows, .. }
            if rows.get(row).is_some_and(|row| row.open.is_some()));
        if folder {
            if self.click_expands(event) {
                self.turn_crumb_row(row);
            }
        } else if self.click_opens(event) {
            let side = self.click_goes_beside(event.modifiers(), cx);
            let keep = event.click_count() == 2;
            self.choose_crumb_row(row, side, keep, w, cx);
        }
        cx.notify();
    }

    /// Open the file or show the symbol. `keep` opens a tab that stays.
    fn choose_crumb_row(
        &mut self,
        row: usize,
        side: bool,
        keep: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = &self.crumbs.list else {
            return;
        };
        match &list.rows {
            Rows::Files { rows, .. } => {
                let Some(found) = rows.get(row).cloned() else {
                    return;
                };
                if found.open.is_some() {
                    return self.turn_crumb_row(row);
                }
                self.leave_crumbs(true, w, cx);
                self.open_crumb_file(&found.path, side, keep, w, cx);
            }
            Rows::Symbols { rows, .. } => {
                let pane = self.crumbs.pane(list.group);
                let Some((pane, found)) = pane.zip(rows.get(row)) else {
                    return;
                };
                let symbol = pane.tree.item(found.item).symbol.clone();
                if symbol.is_provider() {
                    return self.turn_crumb_row(row);
                }
                self.leave_crumbs(side, w, cx);
                self.show_crumb_symbol(&symbol, side, w, cx);
            }
        }
    }

    fn open_crumb_file(
        &mut self,
        path: &Path,
        side: bool,
        keep: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if side {
            return self.open_to_side(path, w, cx);
        }
        let placement = host::Placement {
            preview: Some(!keep),
            ..Default::default()
        };
        self.open_file_as(path, None, true, placement, w, cx);
    }

    fn show_crumb_symbol(
        &mut self,
        symbol: &host::Symbol,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
            let id = book.id.clone();
            return self.show_entry(&id, symbol, true, w, cx);
        }
        let start = symbol.start;
        let Some(path) = self.active_key().map(Path::to_owned) else {
            return;
        };
        if side {
            let placement = host::Placement {
                column: Some(-2),
                preview: Some(false),
                ..Default::default()
            };
            self.open_file_as(&path, Some(start), false, placement, w, cx);
        }
        if self.active_key() == Some(path.as_path()) {
            self.jump(start, start, cx);
            if let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor) {
                Self::reveal_editor(editor, start, start, 2, cx);
            }
        }
    }

    /// Go to the file or the symbol of a part. A folder shows what is in it.
    fn show_crumb(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(at), Some(pane)) = (self.crumbs.at, self.crumbs.pane(self.groups.focused()))
        else {
            return;
        };
        match pane.parts.get(at) {
            Some(Part::Folder { .. }) => self.open_crumb(at + 1, w, cx),
            Some(Part::File(path)) => {
                let path = path.clone();
                self.leave_crumbs(true, w, cx);
                self.open_crumb_file(&path, false, false, w, cx);
            }
            Some(Part::Symbol(ix)) => {
                let symbol = pane.tree.item(*ix).symbol.clone();
                if symbol.is_provider() {
                    return self.open_crumb(at + 1, w, cx);
                }
                self.leave_crumbs(false, w, cx);
                self.show_crumb_symbol(&symbol, false, w, cx);
            }
            _ => {}
        }
    }

    /// Whether the active editor has breadcrumbs, and whether symbols are in
    /// them.
    pub(super) fn crumbs_shown(&self) -> (bool, bool) {
        let pane = self.crumbs.pane(self.groups.focused());
        let pane = pane.filter(|pane| pane.shown() && !pane.parts.is_empty());
        let symbols = pane.is_some_and(|pane| {
            let is = |part: &Part| matches!(part, Part::Symbol(_) | Part::Symbols);
            pane.parts.iter().any(is)
        });
        (pane.is_some(), symbols)
    }

    pub(super) fn crumb_context(&self, w: &Window) -> [(&'static str, bool); 4] {
        let (shown, symbols) = self.crumbs_shown();
        let possible = self.crumb_target(self.groups.focused()).is_some();
        let active = self.crumbs.at.is_some() && self.crumbs.focus.is_focused(w);
        [
            ("breadcrumbsPossible", possible),
            ("breadcrumbsVisible", shown),
            ("breadcrumbsActive", active),
            ("breadcrumbsHasSymbols", symbols),
        ]
    }

    /// The command palette offers only what does something now.
    pub(super) fn offers_crumbs(&self, id: &str) -> bool {
        let (shown, symbols) = self.crumbs_shown();
        match id {
            TOGGLE => true,
            FOCUS | PICK => shown,
            COPY => symbols,
            _ => false,
        }
    }

    fn set_crumbs(&mut self, on: bool, cx: &mut Context<Self>) {
        let local = self.settings.workspace.get(ENABLED).is_some();
        if let Err(error) = self.write_preference(local, ENABLED, json!(on), cx) {
            let text = format!("Could not change breadcrumbs. {error:#}");
            self.message("error", text, cx);
        }
    }

    fn copy_crumbs(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.crumbs.pane(self.groups.focused()) else {
            return;
        };
        let key = "breadcrumbs.symbolPathSeparator";
        let separator = self.settings.at(Some(&pane.path), key, &pane.language);
        let text = pane.names().join(separator.as_str().unwrap_or("."));
        if !text.is_empty() {
            clipboard::put(gpui::ClipboardItem::new_string(text), cx);
        }
    }

    pub(super) fn crumb_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let on = self.settings.get(ENABLED, "") != false;
        let (shown, _) = self.crumbs_shown();
        let pane = self.crumbs.pane(self.groups.focused());
        let count = pane.map_or(0, |pane| pane.parts.len());
        let row = self.crumbs.list.as_ref().and_then(|list| list.selected);
        match (id, self.crumbs.at) {
            (TOGGLE, _) => self.set_crumbs(!on, cx),
            (COPY, _) => self.copy_crumbs(cx),
            (PICK | TURN_ON, _) if !on => {
                self.set_crumbs(true, cx);
                self.sync_crumbs(w, cx);
                self.open_crumb(self.last_crumb(), w, cx);
            }
            (PICK, _) if shown => self.open_crumb(self.last_crumb(), w, cx),
            // The key belongs to the editor where no breadcrumbs can be.
            (PICK, _) => {
                if self.crumb_target(self.groups.focused()).is_none() {
                    self.command(&Cmd(REPLACE_NEXT), w, cx);
                }
            }
            (FOCUS, _) if shown => {
                self.close_crumb_list(true, cx);
                self.crumbs.at = Some(self.last_crumb());
                w.focus(&self.crumbs.focus, cx);
            }
            (LEAVE, Some(_)) => self.leave_crumbs(true, w, cx),
            (NEXT | NEXT_LIST | PREVIOUS | PREVIOUS_LIST, Some(at)) => {
                let next = match id {
                    NEXT | NEXT_LIST => (at + 1).min(count.saturating_sub(1)),
                    _ => at.saturating_sub(1),
                };
                if self.crumbs.list.is_none() {
                    self.crumbs.at = Some(next);
                } else if next != at {
                    self.open_crumb(next, w, cx);
                }
            }
            (OPEN, Some(at)) => self.open_crumb(at, w, cx),
            (SHOW, Some(_)) => self.show_crumb(w, cx),
            (SHOW_BESIDE, Some(_)) => {
                if let Some(row) = row {
                    self.choose_crumb_row(row, true, true, w, cx);
                }
            }
            _ => {}
        }
        if let (Some(at), Some(pane)) = (self.crumbs.at, self.crumbs.pane(self.groups.focused())) {
            pane.reveal(at);
        }
        cx.notify();
    }

    fn last_crumb(&self) -> usize {
        let pane = self.crumbs.pane(self.groups.focused());
        pane.map_or(0, |pane| pane.parts.len().saturating_sub(1))
    }

    pub(super) fn crumb_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || self.crumbs.at.is_none() || !self.crumbs.focus.is_focused(w) {
            return false;
        }
        let list = self.crumbs.list.is_some();
        if let Some(id) = shortcut(&event.keystroke, list, cx.platform_info().os) {
            if self.takes_key(id, &event.keystroke, w, cx) {
                return false;
            }
            self.crumb_command(id, w, cx);
            return true;
        }
        self.crumb_list_key(event, w, cx)
    }

    pub(super) fn crumb_list_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.modifiers.modified() && event.keystroke.key_char.is_none() {
            return false;
        }
        let kind = list_commands::List::Crumbs;
        let (typing, stops) = (self.seeks_in(kind), self.stops(kind));
        let Some(list) = &mut self.crumbs.list else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        let at = list.selected;
        match key {
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" => {
                if let Some(row) = tree_find::step(stops, list.len(), at, key) {
                    list.select(row);
                }
            }
            "left" | "right" => {
                let lines = list.lines();
                match at.and_then(|at| tree_keys::sideways(&lines, at, key == "right")) {
                    Some(tree_keys::Step::Focus(row)) => list.select(row),
                    Some(tree_keys::Step::Fold(_)) => self.turn_crumb_row(at.unwrap_or(0)),
                    None => {}
                }
            }
            "enter" => {
                if let Some(row) = at {
                    self.choose_crumb_row(row, false, true, w, cx);
                }
            }
            "space" if !typing => {
                let Some(row) = at else {
                    return true;
                };
                match list.lines().get(row) {
                    Some((_, Some(_))) => self.turn_crumb_row(row),
                    _ => self.choose_crumb_row(row, false, false, w, cx),
                }
            }
            _ => return self.type_to(kind, event, cx),
        }
        cx.notify();
        true
    }

    /// The texts of the rows that a search looks at.
    pub(super) fn crumb_names(&self) -> Vec<Names> {
        let Some(list) = &self.crumbs.list else {
            return vec![];
        };
        match &list.rows {
            Rows::Files { rows, .. } => rows.iter().map(|row| vec![name(&row.path)]).collect(),
            Rows::Symbols { rows, .. } => {
                let Some(pane) = self.crumbs.pane(list.group) else {
                    return vec![];
                };
                let name = |row: &outline::model::Row| pane.tree.item(row.item).symbol.name.clone();
                rows.iter().map(|row| vec![name(row)]).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests;
