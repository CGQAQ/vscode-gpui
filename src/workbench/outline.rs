//! The Outline view in Explorer: the symbols of the active editor as a tree.
pub(super) mod model;
use super::*;
use crate::workbench::locale::Hint;
use diff::sides::subject;
use explorer::sections::Section;
use model::{Row, Sort, Tree, View};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub(super) const FOCUS: &str = "outline.focus";
pub(super) const COLLAPSE: &str = "outline.collapse";
pub(super) const EXPAND: &str = "outline.expand";
pub(super) const FOLLOW: &str = "outline.followCursor";
pub(super) const FILTER: &str = "outline.filterOnType";
pub(super) const BY_POSITION: &str = "outline.sortByPosition";
pub(super) const BY_NAME: &str = "outline.sortByName";
pub(super) const BY_CATEGORY: &str = "outline.sortByKind";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        FOCUS | COLLAPSE | EXPAND | FOLLOW | FILTER | BY_POSITION | BY_NAME | BY_CATEGORY
    )
}

/// Whether these are the keys of one text. A comparison that loads again gives
/// its texts another number.
fn is_same(a: &Path, b: &Path) -> bool {
    a == b || subject(a) != a && subject(b) != b && subject(a) == subject(b)
}

/// The setting that shows each kind of symbol, in the order of the protocol.
pub(super) const KINDS: [&str; 26] = [
    "outline.showFiles",
    "outline.showModules",
    "outline.showNamespaces",
    "outline.showPackages",
    "outline.showClasses",
    "outline.showMethods",
    "outline.showProperties",
    "outline.showFields",
    "outline.showConstructors",
    "outline.showEnums",
    "outline.showInterfaces",
    "outline.showFunctions",
    "outline.showVariables",
    "outline.showConstants",
    "outline.showStrings",
    "outline.showNumbers",
    "outline.showBooleans",
    "outline.showArrays",
    "outline.showObjects",
    "outline.showKeys",
    "outline.showNull",
    "outline.showEnumMembers",
    "outline.showStructs",
    "outline.showEvents",
    "outline.showOperators",
    "outline.showTypeParameters",
];

/// How many documents keep their closed symbols.
const REMEMBERED: usize = 10;

/// What the user chose in the menu. It belongs to the folder.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Memory {
    pub follow_cursor: bool,
    pub filter_on_type: bool,
    pub sort: Sort,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            follow_cursor: false,
            filter_on_type: true,
            sort: Sort::Position,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Options {
    pub icons: bool,
    pub colors: bool,
    pub badges: bool,
    start_open: bool,
    hidden: [bool; KINDS.len()],
    /// In a notebook, other settings choose what is shown.
    cells: Option<notebook::Shown>,
}

impl Options {
    fn read(settings: &settings::Settings, target: &Target) -> Self {
        let (path, language) = (Some(target.path.as_path()), &target.language);
        let book = target.book.is_some();
        let on = |key: &str| settings.at(path, key, language) != false;
        let problems = on("problems.visibility") && on("outline.problems.enabled");
        Self {
            icons: on("outline.icons"),
            colors: problems && on("outline.problems.colors"),
            badges: problems && on("outline.problems.badges"),
            start_open: settings.at(path, "outline.collapseItems", language) != "alwaysCollapse",
            hidden: KINDS.map(|kind| !on(kind)),
            cells: book.then(|| notebook::Shown::read(settings, path)),
        }
    }

    fn hides(&self, kind: u32) -> bool {
        if let Some(cells) = self.cells {
            return cells.hides(kind);
        }
        self.hidden.get(kind as usize).copied().unwrap_or_default()
    }
}

#[derive(Clone, PartialEq)]
struct Target {
    path: PathBuf,
    language: String,
    version: u64,
    /// The notebook that the entries belong to.
    book: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Status {
    /// Nothing in the active editor has symbols.
    Nothing,
    /// Only a slow answer gets a message.
    Loading(bool),
    Ready,
}

/// What belongs to one document.
#[derive(Clone, Default)]
struct State {
    /// Symbols that are not as `outline.collapseItems` starts them.
    turned: HashSet<String>,
    selected: Option<String>,
}

pub(super) struct Find {
    pub input: Entity<InputState>,
    pub open: bool,
    /// As the setting says, until a button changes it.
    pub fuzzy: Option<bool>,
}

pub(super) struct Outline {
    pub memory: Memory,
    target: Option<Target>,
    host: bool,
    session: u64,
    observing: bool,
    task: Option<Task<()>>,
    pub status: Status,
    pub tree: Tree,
    pub rows: Vec<Row>,
    /// A click counts only for the rows it was made for.
    pub revision: u64,
    options: Option<Options>,
    stale: bool,
    state: State,
    states: Vec<(PathBuf, State)>,
    followed: Option<(Pos, u64)>,
    pub typed: type_ahead::TypeAhead,
    searched: String,
    pub find: Find,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

impl Outline {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).hint("Type to search", w, cx));
        cx.subscribe_here(&input, w, |app, _, event: &InputEvent, w, cx| match event {
            InputEvent::Change => {
                app.outline.stale = true;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                w.focus(&app.outline.focus, cx);
            }
            _ => {}
        })
        .detach();
        Self {
            memory: Default::default(),
            target: None,
            host: false,
            session: 0,
            observing: false,
            task: None,
            status: Status::Nothing,
            tree: Default::default(),
            rows: vec![],
            revision: 0,
            options: None,
            stale: false,
            state: Default::default(),
            states: vec![],
            followed: None,
            typed: Default::default(),
            searched: String::new(),
            find: Find {
                input,
                open: false,
                fuzzy: None,
            },
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }

    pub fn options(&self) -> Option<Options> {
        self.options
    }

    pub fn file(&self) -> Option<&Path> {
        self.target.as_ref().map(|target| target.path.as_path())
    }

    /// The notebook that the view shows.
    pub fn book(&self) -> Option<&str> {
        self.target.as_ref()?.book.as_deref()
    }

    /// Settings may have changed.
    pub fn configure(&mut self) {
        self.options = None;
    }

    /// The next host has to hear about the document again.
    pub fn disconnect(&mut self) {
        self.host = false;
        self.observing = false;
    }

    /// Problems may have changed.
    pub fn problems_changed(&mut self) {
        self.stale = true;
    }

    pub fn selected(&self) -> Option<usize> {
        let id = self.state.selected.as_deref()?;
        let is = |row: &Row| self.tree.id(row.item) == id;
        self.rows.iter().position(is)
    }

    pub fn select(&mut self, row: usize) {
        let id = self.rows.get(row).map(|row| self.tree.id(row.item));
        self.state.selected = id.map(str::to_owned);
    }

    /// Whether there is nothing left to close.
    pub fn collapsed(&self) -> bool {
        self.rows.iter().all(|row| row.open != Some(true))
    }

    /// Remember how the symbols of this document look.
    fn leave(&mut self) {
        let state = std::mem::take(&mut self.state);
        let Some(target) = self.target.take() else {
            return;
        };
        let path = subject(&target.path).to_owned();
        self.states.retain(|(known, _)| *known != path);
        self.states.insert(0, (path, state));
        self.states.truncate(REMEMBERED);
        self.tree = Tree::default();
        self.rows.clear();
        self.revision += 1;
    }

    fn enter(&mut self, path: &Path) {
        let known = self.states.iter().find(|(known, _)| known == subject(path));
        self.state = known.map(|(_, state)| state.clone()).unwrap_or_default();
        self.scroll = UniformListScrollHandle::new();
        self.followed = None;
    }

    pub fn turn(&mut self, row: usize, open: bool) {
        let Some(found) = self.rows.get(row).filter(|row| row.open == Some(!open)) else {
            return;
        };
        let id = self.tree.id(found.item).to_owned();
        if !self.state.turned.remove(&id) {
            self.state.turned.insert(id);
        }
        self.stale = true;
    }

    /// Open or close a symbol with all symbols in it.
    fn turn_inside(&mut self, row: usize, open: bool) {
        let Some(top) = self.rows.get(row).map(|row| row.item) else {
            return;
        };
        let usual = self.options.is_none_or(|options| options.start_open);
        let inside = self.tree.inside(top).map(str::to_owned);
        match open == usual {
            true => inside.for_each(|id| {
                self.state.turned.remove(&id);
            }),
            false => self.state.turned.extend(inside),
        }
        self.stale = true;
    }

    fn turn_all(&mut self, open: bool) {
        let usual = self.options.is_none_or(|options| options.start_open);
        self.state.turned = if open == usual {
            HashSet::new()
        } else {
            self.tree.branches().map(str::to_owned).collect()
        };
        self.stale = true;
    }

    fn rebuild(&mut self, options: &Options, query: &str, fuzzy: bool) {
        self.rows = self.tree.rows(&View {
            sort: self.memory.sort,
            query,
            fuzzy,
            filter: self.memory.filter_on_type,
            hidden: &|kind| options.hides(kind),
            turned: &self.state.turned,
            start_open: options.start_open,
        });
        self.revision += 1;
        self.stale = false;
        if self.searched != query {
            self.searched = query.to_owned();
            self.go_to_match();
        }
    }

    /// Stay on a symbol that matches, or go to the next one.
    fn go_to_match(&mut self) {
        let start = self.selected().unwrap_or(0);
        let rows = (start..self.rows.len()).chain(0..start);
        let is_match = |row: &usize| !self.rows[*row].hits.is_empty();
        if let Some(row) = rows.into_iter().find(is_match) {
            self.select(row);
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// The row for the key, counted from the one that has the keyboard. While
    /// a search finds more than one symbol, only those count.
    fn step(&self, key: &str) -> Option<usize> {
        let is_match = |row: &usize| !self.rows[*row].hits.is_empty();
        let matches = (0..self.rows.len()).filter(is_match).collect();
        tree_find::step(matches, self.rows.len(), self.selected(), key)
    }
}

impl Workbench {
    fn outline_target(&self) -> Option<Target> {
        let doc = match self.tabs.get(self.active)? {
            Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) | Tab::Search(_) => {
                self.text_of(self.active)?
            }
            // A comparison shows the symbols of its changed side.
            Tab::Diff(diff, _) => self.modified_doc(diff)?,
            Tab::Notebook(book) => {
                return Some(Target {
                    path: book.outline_path(),
                    language: String::new(),
                    version: book.outline_version(),
                    book: Some(book.id.clone()),
                });
            }
            _ => return None,
        };
        Some(Target {
            path: doc.key()?.to_owned(),
            language: doc.language().to_owned(),
            version: doc.version,
            book: None,
        })
    }

    /// Called for each frame, so that no change of the editor is missed.
    pub(super) fn sync_outline(&mut self, cx: &mut Context<Self>) {
        let target = self
            .section_open(Section::Outline)
            .then(|| self.outline_target())
            .flatten();
        let host = self.host.is_some();
        let fuzzy = self.finds_fuzzy(self.outline.find.fuzzy);
        let view = &mut self.outline;
        if view.target != target || view.host != host {
            let both = view.file().zip(target.as_ref());
            let same = view.host == host && both.is_some_and(|(a, b)| is_same(a, &b.path));
            view.host = host;
            view.options = None;
            if !same {
                view.leave();
                if let Some(target) = &target {
                    view.enter(&target.path);
                }
            }
            view.target = target;
            self.observe_outline(same, cx);
        }
        let view = &mut self.outline;
        let Some(target) = &view.target else {
            return;
        };
        let options = view.options.get_or_insert_with(|| {
            view.stale = true;
            Options::read(&self.settings, target)
        });
        if view.stale {
            let options = *options;
            let query = if view.find.open {
                view.find.input.read(cx).value()
            } else {
                Default::default()
            };
            let problems =
                (self.problems.iter()).filter(|p| matches!(p.severity.as_str(), "error" | "warn"));
            let place = |line, character| Pos { line, character };
            let troubles = if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
                // They belong to the cell, also if it shows its symbols.
                let cell = |p: &host::Problem| Some((book.outline_cell(p)?, p.severity == "error"));
                let cells = problems.filter_map(cell);
                let after = |at: Pos| Pos {
                    character: at.character + 1,
                    ..at
                };
                cells.map(|(at, error)| (at, after(at), error)).collect()
            } else {
                problems
                    .filter(|p| p.path == target.path && p.applies_to_version(target.version))
                    .map(|p| {
                        (
                            place(p.line, p.character),
                            place(p.end_line, p.end_character),
                            p.severity == "error",
                        )
                    })
                    .collect()
            };
            view.tree.set_troubles(troubles);
            view.rebuild(&options, query.trim(), fuzzy);
        }
        self.follow_cursor(cx);
    }

    fn observe_outline(&mut self, same: bool, cx: &mut Context<Self>) {
        let view = &mut self.outline;
        view.session += 1;
        view.task = None;
        let observed = std::mem::take(&mut view.observing);
        if view.book().is_some() {
            if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
                view.tree = Tree::new(book.outline_entries());
            }
            view.status = Status::Ready;
            view.stale = true;
            if observed {
                self.send(json!({"type":"dismissOutline"}));
            }
            return;
        }
        if view.target.is_none() || !view.host {
            view.status = Status::Nothing;
            if observed {
                self.send(json!({"type":"dismissOutline"}));
            }
            return;
        }
        if !same {
            view.status = Status::Loading(false);
        }
        let session = view.session;
        view.task = Some(cx.spawn(async move |this, cx| {
            // Wait until typing pauses, and pass over files on the way.
            let pause = Duration::from_millis(if same { 250 } else { 60 });
            cx.background_executor().timer(pause).await;
            let sent = this.update(cx, |app, _| app.request_outline(session));
            if same || !matches!(sent, Ok(true)) {
                return;
            }
            let slow = Duration::from_millis(100);
            cx.background_executor().timer(slow).await;
            let _ = this.update(cx, |app, cx| {
                if app.outline.session == session && app.outline.status == Status::Loading(false) {
                    app.outline.status = Status::Loading(true);
                    cx.notify();
                }
            });
        }));
    }

    fn request_outline(&mut self, session: u64) -> bool {
        let view = &mut self.outline;
        let Some(target) = view.target.as_ref().filter(|_| view.session == session) else {
            return false;
        };
        view.observing = true;
        let event = json!({"type":"outline", "session":session,
            "path":target.path, "version":target.version});
        self.send(event);
        true
    }

    pub(super) fn receive_outline(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<host::Symbol>,
        cx: &mut Context<Self>,
    ) {
        let view = &mut self.outline;
        let current = |target: &Target| target.path == path && target.version == version;
        if view.session != session || !view.target.as_ref().is_some_and(current) {
            return;
        }
        view.tree = Tree::new(items);
        // These stand for symbols that are gone. The next frame has new ones.
        view.rows.clear();
        view.status = Status::Ready;
        view.stale = true;
        cx.notify();
    }

    fn follow_cursor(&mut self, cx: &mut Context<Self>) {
        let at = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => Some(book.outline_position()),
            tab => {
                let editor = match tab {
                    Some(Tab::Diff(diff, _)) => self.modified_doc(diff).map(|doc| &doc.editor),
                    tab => tab.and_then(Tab::editor),
                };
                editor.map(|editor| {
                    let editor = editor.read(cx);
                    Pos::at(editor.text(), editor.cursor())
                })
            }
        };
        let (true, Some(at)) = (self.outline.memory.follow_cursor, at) else {
            self.outline.followed = None;
            return;
        };
        let view = &mut self.outline;
        if view.followed.replace((at, view.revision)) == Some((at, view.revision)) {
            return;
        }
        if let Some(row) = view.tree.row_at(&view.rows, at) {
            view.select(row);
            view.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn outline_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let fuzzy = self.finds_fuzzy(self.outline.find.fuzzy);
        let view = &mut self.outline;
        let sort = match id {
            BY_POSITION => Some(Sort::Position),
            BY_NAME => Some(Sort::Name),
            BY_CATEGORY => Some(Sort::Category),
            _ => None,
        };
        if let Some(sort) = sort {
            view.memory.sort = sort;
        }
        match id {
            FOCUS => {
                self.open_section(Section::Outline, w, cx);
                w.focus(&self.outline.focus, cx);
            }
            COLLAPSE | EXPAND => view.turn_all(id == EXPAND),
            FOLLOW => view.memory.follow_cursor = !view.memory.follow_cursor,
            FILTER | tree_find::MODE => view.memory.filter_on_type = !view.memory.filter_on_type,
            tree_find::MATCH => view.find.fuzzy = Some(!fuzzy),
            tree_find::FIND => {
                view.find.open = true;
                let input = view.find.input.clone();
                input.update(cx, |input, cx| input.select_all(w, cx));
                w.focus(&input.focus_handle(cx), cx);
            }
            tree_find::CLOSE => {
                view.find.open = false;
                if view.find.input.focus_handle(cx).is_focused(w) {
                    w.focus(&view.focus, cx);
                }
            }
            _ => {}
        }
        self.outline.stale = true;
        cx.notify();
    }

    pub(super) fn turn_symbol(
        &mut self,
        revision: u64,
        row: usize,
        all: bool,
        cx: &mut Context<Self>,
    ) {
        let view = &mut self.outline;
        if view.revision != revision {
            return;
        }
        let Some(open) = view.rows.get(row).and_then(|row| row.open) else {
            return;
        };
        if all {
            view.turn_inside(row, !open);
        } else {
            view.turn(row, !open);
        }
        view.select(row);
        cx.notify();
    }

    /// Show the symbol in the editor. `whole` selects all of its text and
    /// goes there with the keyboard.
    pub(super) fn open_symbol(
        &mut self,
        (revision, row): (u64, usize),
        whole: bool,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = &mut self.outline;
        let (Some(target), Some(found)) = (&view.target, view.rows.get(row)) else {
            return;
        };
        if view.revision != revision {
            return;
        }
        if let Some(book) = target.book.clone() {
            let symbol = view.tree.item(found.item).symbol.clone();
            view.select(row);
            if whole {
                self.keep_preview(self.active, cx);
            }
            return self.show_entry(&book, &symbol, whole, w, cx);
        }
        let path = target.path.clone();
        let symbol = &view.tree.item(found.item).symbol;
        if symbol.is_provider() {
            view.select(row);
            return cx.notify();
        }
        let (start, end) = if whole {
            symbol.extent()
        } else {
            (symbol.start, symbol.start)
        };
        view.select(row);
        if side {
            let placement = host::Placement {
                column: Some(-2),
                preview: Some(false),
                ..Default::default()
            };
            self.open_file_as(&path, Some(start), false, placement, w, cx);
        } else if whole {
            self.keep_preview(self.active, cx);
            self.focus_editor(w, cx);
        }
        if matches!(self.tabs.get(self.active), Some(Tab::Diff(..))) {
            self.select_modified(start, end, cx);
        } else if self.text_of(self.active).and_then(|doc| doc.key()) == Some(&path) {
            self.jump(start, end, cx);
            if let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor) {
                Self::reveal_editor(editor, start, start, 2, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn outline_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || !self.section_open(Section::Outline) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if self.outline.find.input.focus_handle(cx).is_focused(w) {
            match key {
                "escape" => self.outline_command(tree_find::CLOSE, w, cx),
                "down" => w.focus(&self.outline.focus, cx),
                _ => return false,
            }
            return true;
        }
        if !self.outline.focus.is_focused(w) {
            return false;
        }
        let freely = self.types_freely();
        let view = &mut self.outline;
        let current = view.selected();
        match key {
            "enter" if !mods.shift && !mods.alt => {
                if let Some(row) = current {
                    let side = mods.control || mods.platform;
                    let at = (view.revision, row);
                    self.open_symbol(at, false, side, w, cx);
                    self.focus_editor(w, cx);
                }
            }
            "escape" if view.find.open => self.outline_command(tree_find::CLOSE, w, cx),
            "escape" => self.focus_editor(w, cx),
            _ if mods.modified() => return false,
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                if let Some(row) = view.step(key) {
                    view.select(row);
                    view.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            "space" if !view.typed.started() => {
                if let Some(row) = current {
                    self.turn_symbol(self.outline.revision, row, false, cx);
                }
            }
            "left" | "right" => {
                let Some(row) = current else {
                    return true;
                };
                let (open, depth) = (view.rows[row].open, view.rows[row].depth);
                let next = match (key, open) {
                    ("left", Some(true)) | ("right", Some(false)) => {
                        view.turn(row, key == "right");
                        return true;
                    }
                    ("right", Some(true)) => Some(row + 1),
                    ("left", _) => (0..row).rev().find(|ix| view.rows[*ix].depth < depth),
                    _ => None,
                };
                if let Some(next) = next {
                    view.select(next);
                    view.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            }
            _ => {
                let name = |row: &Row| view.tree.item(row.item).symbol.name.clone();
                let names: Vec<_> = view.rows.iter().map(name).collect();
                let Some(found) = view.typed.go(event, &names, current, freely) else {
                    return false;
                };
                if let Some(row) = found {
                    view.select(row);
                    view.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
        }
        true
    }

    /// The menu of the "…" button of the view.
    pub(super) fn outline_menu(
        &self,
        menu: NativeMenu,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let memory = self.outline.memory;
        let sort = |menu: NativeMenu, title: &'static str, sort, id| {
            menu.menu_with_check(title, memory.sort == sort, Box::new(Cmd(id)))
        };
        let menu = menu
            .menu_with_check("Follow Cursor", memory.follow_cursor, Box::new(Cmd(FOLLOW)))
            .menu_with_check(
                "Filter on Type",
                memory.filter_on_type,
                Box::new(Cmd(FILTER)),
            )
            .separator();
        let menu = sort(menu, "Sort By: Position", Sort::Position, BY_POSITION);
        let menu = sort(menu, "Sort By: Name", Sort::Name, BY_NAME);
        sort(menu, "Sort By: Category", Sort::Category, BY_CATEGORY).show(position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_keeps_its_symbols_when_it_loads_again() {
        let same = |a: &str, b: &str| is_same(Path::new(a), Path::new(b));
        assert!(same("/a.rs", "/a.rs"));
        assert!(same("comparison:3:new:/a.rs", "comparison:4:new:/a.rs"));
        assert!(!same("comparison:3:new:/a.rs", "comparison:4:new:/b.rs"));
        // The file itself can have another text.
        assert!(!same("comparison:3:new:/a.rs", "/a.rs"));
    }
}
