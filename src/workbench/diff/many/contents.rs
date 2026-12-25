//! The files of the tab as a list beside their changes: by name or in folders,
//! at the right or at the left. The choices count in all windows of a profile.
use super::*;
use crate::workbench::{
    list_commands::List as Lists,
    source_control::changes::rows::{self, Item, Key, Look, Row, Sort},
    tree_find::{self, Names, Query},
    tree_keys,
};
use anyhow::Result;
use gpui::{ClickEvent, Global, KeyDownEvent};
use std::collections::BTreeSet;

pub(in crate::workbench) const TOGGLE: &str = "multiDiffEditor.toggleFileList";
pub(in crate::workbench) const FOCUS: &str = "multiDiffEditor.focusFileList";
pub(in crate::workbench) const AS_LIST: &str = "multiDiffEditor.viewFileListAsList";
pub(in crate::workbench) const AS_TREE: &str = "multiDiffEditor.viewFileListAsTree";
pub(in crate::workbench) const LEFT: &str = "multiDiffEditor.positionFileListLeft";
pub(in crate::workbench) const RIGHT: &str = "multiDiffEditor.positionFileListRight";

pub(super) const ALL: [&str; 6] = [TOGGLE, FOCUS, AS_LIST, AS_TREE, LEFT, RIGHT];

const FILE: &str = "multi-diff-files.json";
const WIDTH: f32 = 260.;
const LEAST: f32 = 160.;
/// The changes keep this width as long as the list has its own.
const CHANGES: f32 = 400.;

/// The palette leaves out what the menu of the button has.
pub(super) fn in_menu(id: &str) -> bool {
    matches!(id, AS_LIST | AS_TREE | LEFT | RIGHT)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Choices {
    pub hidden: bool,
    pub view: Mode,
    pub left: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
}

impl Choices {
    fn read(dir: &Path) -> Self {
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Another window can have changed the rest.
    fn change(dir: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut choices = Self::read(dir);
        change(&mut choices);
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file_mut(), &choices)?;
        document::replace(file, &dir.join(FILE))?;
        Ok(choices)
    }

    /// How wide the list is in a tab of this width.
    pub fn width(&self, room: f32) -> f32 {
        let changes = CHANGES.min((room - LEAST).max(0.));
        let width = self.width.unwrap_or(WIDTH).min(room - changes);
        width.max(LEAST).min(room.max(0.))
    }
}

/// What the windows know, by the folder of a profile.
#[derive(Default)]
struct Known(RefCell<HashMap<PathBuf, Choices>>);

impl Global for Known {}

/// The edge of the list, while the mouse moves it.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    pub start: f32,
    pub origin: f32,
    pub room: f32,
}

/// What a row is about, while others come and go.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Place {
    File(u64),
    Folder(PathBuf),
}

#[derive(Default)]
struct State {
    rows: Rc<Vec<Row>>,
    /// What the rows were made from: the order of the files, how they are
    /// shown, and how many folders are open in the window.
    made: Option<(u64, Mode, usize)>,
    closed: BTreeSet<Key>,
    /// What rows need to have, while a search hides the others.
    wanted: Option<Query>,
    cursor: Option<Place>,
    /// The file that the user looks at, in this order of the files.
    current: Option<(u64, Mode, Option<u64>)>,
}

/// The state of the list in one tab.
pub(in crate::workbench) struct Contents {
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// Whether the tab shows it.
    pub shown: Cell<bool>,
    state: RefCell<State>,
}

/// How a row of a file looks.
pub(super) struct Label {
    pub path: PathBuf,
    pub folder: String,
    pub letter: &'static str,
    pub word: &'static str,
    pub tint: u32,
    pub gone: bool,
    pub tip: String,
}

fn path(uri: &str) -> PathBuf {
    super::super::commands::place(uri).unwrap_or_else(|| PathBuf::from(path_of(uri)))
}

/// The deepest folder that has all of these files.
fn common(paths: &[PathBuf]) -> PathBuf {
    let mut folders = paths.iter().filter_map(|path| path.parent());
    let Some(mut common) = folders.next() else {
        return PathBuf::new();
    };
    for folder in folders {
        while !folder.starts_with(common) {
            match common.parent() {
                Some(above) => common = above,
                None => return PathBuf::new(),
            }
        }
    }
    common.to_owned()
}

fn rows_of(paths: &[PathBuf], root: &Path, mode: Mode, closed: &BTreeSet<Key>) -> Vec<Row> {
    let look = Look {
        mode,
        sort: Sort::Path,
        compact: true,
    };
    let items = paths.iter().enumerate();
    let items = items.map(|(ix, path)| Item {
        ix,
        path,
        status: "",
    });
    let rows = rows::rows(root, &[(0, items.collect())], look, closed);
    // The first one is the title of all changes, which is not here.
    let inside = rows.into_iter().skip(1);
    let up = |row: Row| Row {
        depth: row.depth - 1,
        ..row
    };
    inside.map(up).collect()
}

/// The files in the order of their list, in which their changes stand, too.
pub(super) fn arranged(entries: &[Entry], mode: Mode) -> Vec<Entry> {
    let paths: Vec<_> = entries.iter().map(|entry| path(entry.uri())).collect();
    let rows = rows_of(&paths, &common(&paths), mode, &BTreeSet::new());
    let files = rows.iter().filter(|row| row.open.is_none());
    files.map(|row| entries[row.item].clone()).collect()
}

impl Kind {
    pub(super) fn letter(self) -> (&'static str, &'static str) {
        match self {
            Self::Added => ("A", "Added"),
            Self::Deleted => ("D", "Deleted"),
            Self::Renamed => ("R", "Renamed"),
            Self::Modified => ("M", "Modified"),
        }
    }
}

impl List {
    /// The file that commands work with while it is in sight, otherwise the
    /// one at the top.
    fn in_front(&self) -> Option<u64> {
        let shown = self.track.shown();
        let shown: Vec<_> = (shown.iter())
            .filter_map(|(ix, _)| Some(self.files.get(*ix)?.id))
            .collect();
        let active = self.active.get();
        let active = active.filter(|id| shown.is_empty() || shown.contains(id));
        active.or(shown.first().copied())
    }
}

impl Contents {
    pub fn new(cx: &mut gpui::App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            shown: Cell::new(false),
            state: RefCell::default(),
        }
    }
}

impl Page {
    pub fn place_of(&self, row: &Row) -> Option<Place> {
        match &row.key {
            Key::Folder(_, path) => Some(Place::Folder(path.clone())),
            _ => Some(Place::File(self.list.files.get(row.item)?.id)),
        }
    }

    pub fn row_of(&self, rows: &[Row], place: &Place) -> Option<usize> {
        let mut rows = rows.iter();
        rows.position(|row| self.place_of(row).as_ref() == Some(place))
    }

    fn contents_cursor(&self, rows: &[Row]) -> Option<usize> {
        let cursor = self.contents.state.borrow().cursor.clone();
        self.row_of(rows, &cursor?)
    }

    pub fn has_cursor(&self, place: &Place) -> bool {
        self.contents.state.borrow().cursor.as_ref() == Some(place)
    }

    /// Whether the user looks at the changes of this file.
    pub fn is_current(&self, place: &Place) -> bool {
        let current = self.contents.state.borrow().current;
        let current = current.and_then(|(.., file)| file);
        current.is_some_and(|file| *place == Place::File(file))
    }
}

pub(in crate::workbench) fn init(cx: &mut gpui::App) {
    cx.default_global::<Known>();
}

impl Workbench {
    pub(in crate::workbench) fn file_choices(&self, cx: &gpui::App) -> Choices {
        let known = cx.try_global::<Known>();
        let (Ok(dir), Some(known)) = (self.profiles.folder(), known) else {
            return Choices::default();
        };
        let mut known = known.0.borrow_mut();
        *(known.entry(dir)).or_insert_with_key(|dir| Choices::read(dir))
    }

    fn know_files(&self, choices: Choices, cx: &mut Context<Self>) {
        if let Ok(dir) = self.profiles.folder() {
            let known = cx.default_global::<Known>().0.get_mut();
            known.insert(dir, choices);
        }
    }

    /// Every window with this profile follows.
    fn change_files(&mut self, change: impl Fn(&mut Choices), cx: &mut Context<Self>) {
        let mut choices = self.file_choices(cx);
        change(&mut choices);
        let dir = self.profiles.folder();
        match dir.and_then(|dir| Choices::change(&dir, &change)) {
            Ok(stored) => choices = stored,
            Err(error) => {
                self.log(format!("Could not keep how files are listed: {error:#}"));
            }
        }
        self.know_files(choices, cx);
        self.arrange_files(cx);
        cx.refresh_windows();
    }

    /// The changes of all tabs follow the order of their lists.
    pub(super) fn arrange_files(&mut self, cx: &mut Context<Self>) {
        let mode = self.file_choices(cx).view;
        for tab in &mut self.tabs {
            if let Tab::Changes(page) = tab
                && page.list.mode != mode
            {
                page.list.arrange(mode);
            }
        }
        cx.notify();
    }

    /// The tab whose list has the keyboard.
    pub(in crate::workbench) fn focused_contents(&self, w: &Window) -> Option<&Page> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Changes(page) if page.contents.focus.is_focused(w) => Some(&**page),
            _ => None,
        })
    }

    pub(in crate::workbench) fn contents_rows(&self, page: &Page) -> Rc<Vec<Row>> {
        let list = &page.list;
        let folders = &self.workspace.project.folders;
        let made = (list.order, list.mode, folders.len());
        let mut state = page.contents.state.borrow_mut();
        if state.made != Some(made) {
            let paths = list.files.iter().map(|file| path(file.entry.uri()));
            let paths: Vec<_> = paths.collect();
            let common = common(&paths);
            let root = self.workspace.project.folder(&common);
            let root = root.map_or(&*common, |root| &*root.path);
            state.rows = Rc::new(match &state.wanted {
                Some(query) => {
                    let rows = rows_of(&paths, root, list.mode, &BTreeSet::new());
                    let names = |row: &Row| self.contents_names(page, row);
                    rows::found(rows, query, &state.closed, names)
                }
                None => rows_of(&paths, root, list.mode, &state.closed),
            });
            state.made = Some(made);
        }
        state.rows.clone()
    }

    pub(in crate::workbench) fn sift_contents(&self, page: u64, wanted: Option<Query>) {
        if let Some(page) = self.multi_diff(page) {
            let mut state = page.contents.state.borrow_mut();
            (state.wanted, state.made) = (wanted, None);
        }
    }

    /// The rows with their depth and whether they are open, and the cursor.
    pub(in crate::workbench) fn contents_lines(
        &self,
        page: u64,
    ) -> (Vec<(usize, Option<bool>)>, Option<usize>) {
        let Some(page) = self.multi_diff(page) else {
            return (vec![], None);
        };
        let rows = self.contents_rows(page);
        let lines = rows.iter().map(|row| (row.depth, row.open)).collect();
        (lines, page.contents_cursor(&rows))
    }

    /// The cursor of the list goes along with the changes in sight.
    pub(in crate::workbench) fn follow_contents(&self, page: &Page) {
        let list = &page.list;
        let current = (list.order, list.mode, list.in_front());
        if page.contents.state.borrow().current == Some(current) {
            return;
        }
        let place = current.2.map(Place::File);
        {
            let mut state = page.contents.state.borrow_mut();
            state.current = Some(current);
            state.cursor.clone_from(&place);
        }
        let Some(place) = place else { return };
        let ix = current.2.and_then(|id| list.position(id));
        let file = ix.map(|ix| path(list.files[ix].entry.uri()));
        {
            // Its folders open.
            let mut state = page.contents.state.borrow_mut();
            let key = file.map(|path| Key::File(0, path));
            let around = key.map(|key| rows::around(&key, &state.closed));
            for key in around.into_iter().flatten() {
                state.closed.remove(&key);
                state.made = None;
            }
        }
        let rows = self.contents_rows(page);
        if let Some(row) = page.row_of(&rows, &place) {
            let scroll = &page.contents.scroll;
            scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn contents_label(&self, page: &Page, row: &Row, cx: &gpui::App) -> Option<Label> {
        let entry = &page.list.files.get(row.item)?.entry;
        let kind = entry.kind();
        let (path, folder) = self.change_label(entry.uri());
        let (letter, word) = kind.letter();
        let name = |uri: &str| {
            let (path, folder) = self.change_label(uri);
            let path = Path::new(&folder).join(document::name(&path));
            path.display().to_string()
        };
        let tip = match &entry.original {
            Some(old) if kind == Kind::Renamed => {
                format!("{} (renamed from {})", name(entry.uri()), name(old))
            }
            _ => path.display().to_string(),
        };
        Some(Label {
            path,
            folder,
            letter,
            word,
            tint: kind.tint(cx),
            gone: kind == Kind::Deleted,
            tip,
        })
    }

    pub(in crate::workbench) fn go_in_contents(&self, page: u64, row: usize) {
        if let Some(page) = self.multi_diff(page) {
            let rows = self.contents_rows(page);
            let place = rows.get(row).and_then(|row| page.place_of(row));
            page.contents.state.borrow_mut().cursor = place;
        }
    }

    /// Open or close a folder.
    pub(in crate::workbench) fn turn_contents(
        &mut self,
        page: u64,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.multi_diff(page) else {
            return;
        };
        let rows = self.contents_rows(page);
        let Some(row) = rows.get(row).filter(|row| row.open.is_some()) else {
            return;
        };
        let mut state = page.contents.state.borrow_mut();
        if !state.closed.remove(&row.key) {
            state.closed.insert(row.key.clone());
        }
        state.made = None;
        drop(state);
        cx.notify();
    }

    /// Bring the changes of a file into sight. The list keeps the keyboard, or
    /// the lines get it.
    fn open_contents(
        &mut self,
        page: u64,
        id: u64,
        enter: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.multi_diff(page) else {
            return;
        };
        let list = &page.list;
        let Some(file) = list.position(id).map(|ix| &list.files[ix]) else {
            return;
        };
        list.active.set(Some(id));
        list.goal.set(Some((id, Goal::Header)));
        list.in_text.set(enter);
        cx.notify();
        if !enter {
            return;
        }
        file.collapsed.set(false);
        w.focus(&page.focus, cx);
        // A file that is not read yet gets its cursor with the first key.
        if let Some(diff) = file.text() {
            diff.state.side.set(Side::New);
            let version = diff.version;
            self.make_compared_texts(version, w, cx);
        }
    }

    pub(in crate::workbench) fn click_contents(
        &mut self,
        id: u64,
        row: usize,
        event: &ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.multi_diff(id) else {
            return;
        };
        w.focus(&page.contents.focus, cx);
        let place = self.contents_rows(page).get(row).cloned();
        let place = place.and_then(|row| page.place_of(&row));
        self.go_to_line(Lists::Listed(id), row);
        match place {
            Some(Place::Folder(_)) if self.click_expands(event) => self.turn_contents(id, row, cx),
            Some(Place::File(file)) if self.click_opens(event) => {
                self.open_contents(id, file, event.click_count() == 2, w, cx);
            }
            _ => cx.notify(),
        }
    }

    pub(in crate::workbench) fn contents_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || event.keystroke.modifiers.modified() {
            return false;
        }
        let Some(page) = self.focused_contents(w) else {
            return false;
        };
        let (id, rows) = (page.id, self.contents_rows(page));
        let list = Lists::Listed(id);
        let at = page.contents_cursor(&rows);
        let place = at.and_then(|at| page.place_of(&rows[at]));
        match (event.keystroke.key.as_str(), place) {
            (key @ ("up" | "down" | "home" | "end" | "pageup" | "pagedown"), _) => {
                if let Some(row) = tree_find::step(self.stops(list), rows.len(), at, key) {
                    self.go_to_line(list, row);
                }
            }
            (key @ ("left" | "right"), _) => {
                let lines: Vec<_> = rows.iter().map(|row| (row.depth, row.open)).collect();
                match at.and_then(|at| tree_keys::sideways(&lines, at, key == "right")) {
                    Some(tree_keys::Step::Fold(_)) => {
                        self.turn_contents(id, at.unwrap_or_default(), cx);
                    }
                    Some(tree_keys::Step::Focus(row)) => self.go_to_line(list, row),
                    None => {}
                }
            }
            ("enter", Some(Place::File(file))) => self.open_contents(id, file, true, w, cx),
            ("enter", Some(Place::Folder(_))) => {
                if !self.waits_to_expand() {
                    self.turn_contents(id, at.unwrap_or_default(), cx);
                }
            }
            ("space", place) if !self.seeks_in(list) => match place {
                Some(Place::File(file)) => self.open_contents(id, file, false, w, cx),
                Some(_) => self.turn_contents(id, at.unwrap_or_default(), cx),
                None => {}
            },
            _ => return self.type_to(list, event, cx),
        }
        cx.notify();
        true
    }

    /// The texts of a row that a search looks at.
    pub(in crate::workbench) fn contents_names(&self, page: &Page, row: &Row) -> Names {
        vec![self.contents_name(page, row)]
    }

    fn contents_name(&self, page: &Page, row: &Row) -> String {
        match row.open {
            Some(_) => row.names.clone(),
            None => (page.list.files.get(row.item))
                .map(|file| document::name(&path(file.entry.uri())))
                .unwrap_or_default(),
        }
    }

    /// How many letters each row has.
    pub(in crate::workbench) fn contents_widths(&self, page: &Page) -> Vec<usize> {
        let long = |text: &str| text.chars().count();
        let rows = self.contents_rows(page);
        let folder = |row: &Row| {
            let file = page.list.files.get(row.item);
            let file = file.filter(|_| page.list.mode == Mode::List);
            file.map_or(0, |file| long(&self.change_label(file.entry.uri()).1))
        };
        let rows = rows.iter();
        rows.map(|row| long(&self.contents_name(page, row)) + folder(row))
            .collect()
    }

    pub(super) fn contents_command(
        &mut self,
        id: &str,
        page: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.file_choices(cx).hidden;
        match id {
            TOGGLE => {
                self.change_files(|choices| choices.hidden = !hidden, cx);
                // Nothing would have the keyboard.
                if let Some(page) = self.focused_contents(w).filter(|_| !hidden) {
                    w.focus(&page.focus, cx);
                }
            }
            FOCUS => {
                if hidden {
                    self.change_files(|choices| choices.hidden = false, cx);
                }
                let Some(page) = self.multi_diff(page) else {
                    return;
                };
                w.focus(&page.contents.focus, cx);
                let rows = self.contents_rows(page);
                if page.contents_cursor(&rows).is_none() {
                    self.go_to_line(Lists::Listed(page.id), 0);
                }
            }
            AS_LIST => self.change_files(|choices| choices.view = Mode::List, cx),
            AS_TREE => self.change_files(|choices| choices.view = Mode::Tree, cx),
            LEFT | RIGHT => self.change_files(|choices| choices.left = id == LEFT, cx),
            _ => {}
        }
        cx.notify();
    }

    /// What conditions can ask about the list, apart from yes and no.
    pub(in crate::workbench) fn contents_context(
        &self,
        cx: &gpui::App,
    ) -> [(&'static str, &'static str); 2] {
        let choices = self.file_choices(cx);
        let view = match choices.view {
            Mode::List => "list",
            Mode::Tree => "tree",
        };
        let side = if choices.left { "left" } else { "right" };
        [
            ("multiDiffEditorFileListViewMode", view),
            ("multiDiffEditorFileListPosition", side),
        ]
    }

    pub(in crate::workbench) fn drag_contents(
        &self,
        drag: Drag,
        x: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        let mut choices = self.file_choices(cx);
        let by = f32::from(x) - drag.origin;
        choices.width = Some(drag.start + if choices.left { by } else { -by });
        choices.width = Some(choices.width(drag.room));
        self.know_files(choices, cx);
        cx.refresh_windows();
    }

    /// Store the width when the mouse lets go, or take the usual one again.
    pub(in crate::workbench) fn keep_contents_width(
        &mut self,
        usual: bool,
        cx: &mut Context<Self>,
    ) {
        let width = self.file_choices(cx).width.filter(|_| !usual);
        self.change_files(|choices| choices.width = width, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(uri: &str) -> Entry {
        Entry::new(None, Some(uri.into()))
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(Entry::uri).collect()
    }

    #[test]
    fn changes_stand_in_the_order_of_their_list() {
        let files = [
            "m:/a/z.rs",
            "m:/a/b/c.rs",
            "m:/a/b10",
            "m:/a/B9",
            "m:/a/z.rs",
        ];
        let entries = files.map(entry);
        let list = arranged(&entries, Mode::List);
        let first = ["m:/a/B9", "m:/a/b10", "m:/a/z.rs", "m:/a/z.rs"];
        assert_eq!(names(&list)[..4], first);
        assert_eq!(names(&list)[4], "m:/a/b/c.rs");
        let tree = arranged(&entries, Mode::Tree);
        assert_eq!(names(&tree)[0], "m:/a/b/c.rs");
        assert_eq!(names(&tree)[1..], first);
        assert!(arranged(&[], Mode::Tree).is_empty());
    }

    #[test]
    fn a_deleted_file_can_have_the_name_of_a_new_folder() {
        let entries = [entry("m:/a/x/y"), Entry::new(Some("m:/a/x".into()), None)];
        for mode in [Mode::List, Mode::Tree] {
            assert_eq!(arranged(&entries, mode).len(), 2);
        }
    }

    #[test]
    fn a_tree_begins_at_the_folder_that_all_files_share() {
        let common = |paths: &[&str]| {
            let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
            common(&paths).to_string_lossy().replace('\\', "/")
        };
        assert_eq!(common(&["/a/b/c", "/a/b/d/e", "/a/b/d/f"]), "/a/b");
        assert_eq!(common(&["/a/b/c"]), "/a/b");
        assert_eq!(common(&["/a/b", "/ab/c"]), "/");
        assert_eq!(common(&[]), "");
        let paths = ["/a/b/c/x", "/a/b/c/y", "/a/z"].map(PathBuf::from);
        let show = |closed: &BTreeSet<Key>| {
            let rows = rows_of(&paths, Path::new("/a"), Mode::Tree, closed);
            let row = |row: &Row| (row.depth, row.names.replace('\\', "/"), row.item);
            (rows.iter().map(row).collect::<Vec<_>>(), rows)
        };
        let (shown, rows) = show(&BTreeSet::new());
        let folder = (0, "b/c".to_owned(), 0);
        let file = |depth, item| (depth, String::new(), item);
        assert_eq!(shown, [folder.clone(), file(1, 0), file(1, 1), file(0, 2)]);
        let closed = BTreeSet::from([rows[0].key.clone()]);
        assert_eq!(show(&closed).0, [folder, file(0, 2)]);
    }

    #[test]
    fn the_list_gives_way_to_the_changes() {
        let mut choices = Choices::default();
        let widths = [1200., 600., 500., 200., 100.];
        assert_eq!(
            widths.map(|room| choices.width(room)),
            [260., 200., 160., 160., 100.]
        );
        choices.width = Some(900.);
        assert_eq!(choices.width(1200.), 800.);
        choices.width = Some(10.);
        assert_eq!(choices.width(1200.), 160.);
    }

    #[test]
    fn choices_are_stored_and_keep_what_others_changed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path().join("profile");
        assert_eq!(Choices::read(&dir), Choices::default());
        Choices::change(&dir, |choices| choices.view = Mode::Tree)?;
        let all = Choices::change(&dir, |choices| choices.left = true)?;
        assert_eq!(Choices::read(&dir), all);
        assert!(all.left && all.view == Mode::Tree && !all.hidden);
        let text = std::fs::read_to_string(dir.join(FILE))?;
        assert_eq!(text, r#"{"hidden":false,"view":"tree","left":true}"#);
        std::fs::write(dir.join(FILE), "broken")?;
        assert_eq!(Choices::read(&dir), Choices::default());
        Ok(())
    }
}
