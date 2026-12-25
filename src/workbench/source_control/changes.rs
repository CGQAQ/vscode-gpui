//! The list of changes in Source Control: its rows, the one that is selected,
//! the message for the next commit, and the keys and commands for them.
use super::*;
use commits::After;
use gpui_kit::component::input::TextareaState;
use groups::{CHANGES, MERGE, STAGED, UNTRACKED, Untracked};
use messages::Messages;
use repositories::Id;
pub(in crate::workbench) use rows::{Item, Key, Row};
pub(super) use rows::{Look, Mode, Sort, parts, rows};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use together::beside_fields;
use tree_find::{Names, Query};

mod messages;
pub(in crate::workbench) mod rows;
pub(in crate::workbench) mod together;

pub(in crate::workbench) const LIST: &str = "workbench.scm.action.setListViewMode";
pub(in crate::workbench) const TREE: &str = "workbench.scm.action.setTreeViewMode";
pub(in crate::workbench) const LIST_TOO: &str = "workbench.scm.action.setListViewModeNavigation";
pub(in crate::workbench) const TREE_TOO: &str = "workbench.scm.action.setTreeViewModeNavigation";
pub(in crate::workbench) const BY_NAME: &str = "workbench.scm.action.setSortKey.name";
pub(in crate::workbench) const BY_PATH: &str = "workbench.scm.action.setSortKey.path";
pub(in crate::workbench) const BY_STATUS: &str = "workbench.scm.action.setSortKey.status";
pub(in crate::workbench) const COLLAPSE: &str = "workbench.scm.action.collapseAll";
pub(in crate::workbench) const NEXT_INPUT: &str = "workbench.scm.action.focusNextInput";
pub(in crate::workbench) const PREVIOUS_INPUT: &str = "workbench.scm.action.focusPreviousInput";
pub(in crate::workbench) const NEXT_GROUP: &str = "workbench.scm.action.focusNextResourceGroup";
pub(in crate::workbench) const PREVIOUS_GROUP: &str =
    "workbench.scm.action.focusPreviousResourceGroup";
pub(in crate::workbench) const ACCEPT: &str = "scm.acceptInput";
pub(in crate::workbench) const CLEAR: &str = "scm.clearInput";
pub(in crate::workbench) const HIDE_NOTE: &str = "scm.clearValidation";
pub(in crate::workbench) const NEXT: &str = "scm.viewNextCommit";
pub(in crate::workbench) const PREVIOUS: &str = "scm.viewPreviousCommit";
pub(in crate::workbench) const FORCE_NEXT: &str = "scm.forceViewNextCommit";
pub(in crate::workbench) const FORCE_PREVIOUS: &str = "scm.forceViewPreviousCommit";

/// Work in the field for the message.
pub fn in_message(id: &str) -> bool {
    matches!(
        id,
        ACCEPT | CLEAR | HIDE_NOTE | NEXT | PREVIOUS | FORCE_NEXT | FORCE_PREVIOUS
    )
}

pub fn handles(id: &str) -> bool {
    in_message(id)
        || together::handles(id)
        || matches!(
            id,
            LIST | TREE | LIST_TOO | TREE_TOO | BY_NAME | BY_PATH | BY_STATUS | COLLAPSE
        )
        || matches!(
            id,
            NEXT_INPUT | PREVIOUS_INPUT | NEXT_GROUP | PREVIOUS_GROUP
        )
}

/// What the window remembers for its folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    mode: Option<Mode>,
    sort: Option<Sort>,
    messages: Vec<(String, PathBuf, Vec<String>)>,
    /// What to do after a commit in each folder.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    after: Vec<(PathBuf, After)>,
    #[serde(skip_serializing_if = "together::Choice::is_empty")]
    repositories: together::Choice,
}

/// What the rows were made of.
#[derive(PartialEq)]
enum Source {
    Git(PathBuf, Vec<Change>),
    Provider(usize, u64),
}

impl Source {
    fn same_place(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Git(one, _), Self::Git(other, _)) => one == other,
            (Self::Provider(one, _), Self::Provider(other, _)) => one == other,
            _ => false,
        }
    }
}

/// The provider, and the folder that it looks after.
type Place = (String, PathBuf);

pub(in crate::workbench) struct Changes {
    mode: Option<Mode>,
    sort: Option<Sort>,
    messages: BTreeMap<Place, Messages>,
    after: BTreeMap<PathBuf, After>,
    look: Look,
    /// How the settings of Git group its changes.
    grouped: (Untracked, bool),
    lines: (usize, usize),
    source: Option<Source>,
    /// Closed groups and folders of each repository.
    closed: BTreeMap<Option<Id>, BTreeSet<Key>>,
    pub together: together::Together,
    pub rows: Vec<Row>,
    pub selected: Option<Key>,
    pub scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
    /// What rows need to have, while a search hides the others.
    pub wanted: Option<Query>,
    /// The file in the active editor, once the list followed it.
    followed: Option<Option<(PathBuf, bool)>>,
}

impl Changes {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            mode: None,
            sort: None,
            messages: BTreeMap::new(),
            after: BTreeMap::new(),
            look: Look::default(),
            grouped: Default::default(),
            lines: (1, 10),
            source: None,
            closed: BTreeMap::new(),
            together: Default::default(),
            rows: vec![],
            selected: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            wanted: None,
            followed: None,
        }
    }

    pub fn recall(&mut self, memory: Memory) {
        (self.mode, self.sort) = (memory.mode, memory.sort);
        for (label, root, all) in memory.messages {
            self.messages.insert((label, root), Messages::new(all));
        }
        self.after.extend(memory.after);
        self.together.choice = memory.repositories;
    }

    pub fn memory(&self) -> Memory {
        let messages = self.messages.iter().filter_map(|((label, root), all)| {
            // Without a folder nothing tells which messages are whose.
            let known = !root.as_os_str().is_empty();
            Some((label.clone(), root.clone(), all.saved().filter(|_| known)?))
        });
        Memory {
            mode: self.mode,
            sort: self.sort,
            messages: messages.collect(),
            after: self.after.clone().into_iter().collect(),
            repositories: self.together.choice.clone(),
        }
    }

    pub(super) fn after_commit(&self, root: &Path) -> Option<After> {
        self.after.get(root).copied()
    }

    pub(super) fn remember_after(&mut self, root: PathBuf, after: Option<After>) {
        match after {
            Some(after) => self.after.insert(root, after),
            None => self.after.remove(&root),
        };
    }

    pub fn is_tree(&self) -> bool {
        self.look.mode == Mode::Tree
    }

    pub fn position(&self) -> Option<usize> {
        self.rows.iter().position(|row| self.is_selected(row))
    }

    /// Select a row, wherever it is.
    pub fn mark(&mut self, row: usize) {
        if let Some(row) = self.rows.get(row) {
            self.selected = Some(row.key.clone());
            (self.together.at, self.together.enters) = (row.repo, row.repo);
        }
    }

    pub fn select(&mut self, row: usize) {
        let row = self.near(row);
        self.mark(row);
        self.scroll
            .scroll_to_item(row, gpui::ScrollStrategy::Nearest);
    }

    /// A folder is another one now, with other groups and files.
    pub fn forget(&mut self, provider: Option<usize>) {
        let several = self.together.on;
        self.closed.retain(|id, _| match (id, provider) {
            (Some(Id::Provider(handle)), Some(gone)) => *handle != gone,
            (Some(Id::Git(_)) | None, None) => several,
            _ => true,
        });
        self.source = None;
    }
}

/// How VS Code calls the state of a file.
pub(in crate::workbench) fn word(change: &Change) -> &'static str {
    if change.conflict {
        return match change.status.as_str() {
            "DD" => "Conflict: Both Deleted",
            "AU" => "Conflict: Added By Us",
            "UD" => "Conflict: Deleted By Them",
            "UA" => "Conflict: Added By Them",
            "DU" => "Conflict: Deleted By Us",
            "AA" => "Conflict: Both Added",
            _ => "Conflict: Both Modified",
        };
    }
    match (change.status.as_str(), change.staged) {
        ("M", true) => "Index Modified",
        ("A", true) => "Index Added",
        ("D", true) => "Index Deleted",
        ("R", true) => "Index Renamed",
        ("C", true) => "Index Copied",
        ("R", _) => "Intent to Rename",
        ("U", _) => "Untracked",
        ("D", _) => "Deleted",
        ("A", _) => "Intent to Add",
        ("T", _) => "Type Changed",
        _ => "Modified",
    }
}

fn lines(settings: &settings::Settings) -> (usize, usize) {
    let read = |key, default| {
        let count = settings.get(key, "").as_f64().unwrap_or(default);
        count.clamp(1., 50.) as usize
    };
    let most = read("scm.inputMaxLineCount", 10.);
    // The upper limit wins.
    (read("scm.inputMinLineCount", 1.).min(most), most)
}

impl Workbench {
    fn change_look(&self) -> Look {
        let text = |key| self.settings.get(key, "");
        let mode =
            self.changes
                .mode
                .unwrap_or_else(|| match text("scm.defaultViewMode").as_str() {
                    Some("tree") => Mode::Tree,
                    _ => Mode::List,
                });
        let sort =
            self.changes
                .sort
                .unwrap_or_else(|| match text("scm.defaultViewSortKey").as_str() {
                    Some("name") => Sort::Name,
                    Some("status") => Sort::Status,
                    _ => Sort::Path,
                });
        Look {
            mode,
            sort: if mode == Mode::Tree { Sort::Path } else { sort },
            compact: text("scm.compactFolders") != false,
        }
    }

    pub(in crate::workbench) fn change_list_context(&self) -> [(&'static str, &'static str); 2] {
        let look = self.change_look();
        let mode = match look.mode {
            Mode::List => "list",
            Mode::Tree => "tree",
        };
        let sort = match look.sort {
            Sort::Path => "path",
            Sort::Name => "name",
            Sort::Status => "status",
        };
        [("scmViewMode", mode), ("scmViewSortKey", sort)]
    }

    fn change_rows(&self) -> Vec<Row> {
        let none = BTreeSet::new();
        let closed = self.changes.closed.get(&self.shown_repository());
        let closed = closed.unwrap_or(&none);
        if let Some(query) = &self.changes.wanted {
            let rows = self.change_rows_with(&none);
            return rows::found(rows, query, closed, |row| self.change_names(row));
        }
        self.change_rows_with(closed)
    }

    fn change_rows_with(&self, closed: &BTreeSet<Key>) -> Vec<Row> {
        let look = self.changes.look;
        let Some(handle) = self.scm.active else {
            let changes = &self.git.changes;
            let grouping = self.grouping();
            let groups = groups::ORDER.map(|group| {
                let items = changes.iter().enumerate();
                let items = items.filter(|(_, change)| grouping(change) == Some(group));
                let items = items.map(|(ix, change)| Item {
                    ix,
                    path: &change.path,
                    status: word(change),
                });
                (group, items.collect::<Vec<_>>())
            });
            let mut groups = Vec::from(groups);
            groups.retain(|(group, items)| !items.is_empty() || self.shows_empty(*group));
            return rows::rows(self.git_root(), &groups, look, closed);
        };
        let Some(entry) = self.scm.entries.get(&handle) else {
            return vec![];
        };
        let groups = entry.model.groups.iter().map(|group| {
            let items = group.resources.iter().enumerate();
            let items = items.map(|(ix, resource)| Item {
                ix,
                path: &resource.path,
                status: resource
                    .tooltip
                    .split_once('\n')
                    .map_or("", |(_, text)| text),
            });
            (group.handle, items.collect())
        });
        let root = entry.model.root.as_deref().unwrap_or(Path::new("/"));
        rows::rows(root, &groups.collect::<Vec<_>>(), look, closed)
    }

    /// Called for each frame, so that no change is missed.
    pub(in crate::workbench) fn sync_changes(&mut self, cx: &mut Context<Self>) {
        self.sync_message_lines(cx);
        if !self.side_visible(Sidebar::Git) || !self.trust.trusted {
            self.changes.followed = None;
            return;
        }
        let look = self.change_look();
        let (same, mut moved) = if self.changes.together.on {
            let (other, moved) = self.look_at_all();
            (!other, moved)
        } else {
            self.look_at_one()
        };
        moved |= self.changes.followed.is_none();
        let grouped = (self.untracked(), self.shows_empty(STAGED));
        if !same || self.changes.look != look || self.changes.grouped != grouped {
            self.changes.look = look;
            self.changes.grouped = grouped;
            self.build_changes();
            // The file can be in the list only now.
            moved |= self.changes.position().is_none();
        }
        let file = self.changed_file();
        if moved || self.changes.followed.as_ref() != Some(&file) {
            // Another file opens its groups and folders, another list does not.
            let expand = !moved;
            self.changes.followed = Some(file);
            self.reveal_change(expand, cx);
        }
    }

    pub(in crate::workbench) fn build_changes(&mut self) {
        self.changes.rows = if self.changes.together.on {
            self.all_rows()
        } else {
            self.change_rows()
        };
    }

    /// Whether the list is still right, and whether it is about another
    /// repository now.
    fn look_at_one(&mut self) -> (bool, bool) {
        let same = match (&self.changes.source, self.scm.active) {
            (Some(Source::Git(root, changes)), None) => {
                root == self.git_root() && *changes == self.git.changes
            }
            (Some(Source::Provider(handle, serial)), Some(active)) => {
                let entry = self.scm.entries.get(&active);
                *handle == active && entry.is_some_and(|entry| entry.serial == *serial)
            }
            _ => false,
        };
        let mut moved = false;
        if !same {
            let source = match self.scm.active {
                None => Source::Git(self.git_root().to_owned(), self.git.changes.clone()),
                Some(handle) => {
                    let entry = self.scm.entries.get(&handle);
                    Source::Provider(handle, entry.map_or(0, |entry| entry.serial))
                }
            };
            let old = self.changes.source.replace(source);
            let new = self.changes.source.as_ref();
            moved = !old.is_some_and(|old| new.is_some_and(|new| new.same_place(&old)));
        }
        (same, moved)
    }

    fn sync_message_lines(&mut self, cx: &mut Context<Self>) {
        let (least, most) = lines(&self.settings);
        if self.changes.lines == (least, most) {
            return;
        }
        self.changes.lines = (least, most);
        let entries = self.scm.entries.values().map(|entry| entry.input.clone());
        let inputs = entries.chain(self.git_commit_inputs()).collect::<Vec<_>>();
        for input in inputs {
            input.update(cx, |input, cx| input.set_auto_grow(least, most, cx));
        }
    }

    pub(super) fn message_field(
        &self,
        place: &Place,
        placeholder: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        let (least, most) = self.changes.lines;
        let typed = self.changes.messages.get(place).map(Messages::typed);
        let typed = typed.unwrap_or_default().to_owned();
        cx.new(|cx| {
            let mut state = TextareaState::new(w, cx)
                .auto_grow(least, most)
                .placeholder(placeholder.to_owned());
            if !typed.is_empty() {
                state.set_value(typed, w, cx);
            }
            state
        })
    }

    /// The message for Git that the last session left.
    pub(in crate::workbench) fn fill_message(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (least, most) = self.changes.lines;
        let place = self.git_place();
        let typed = self.changes.messages.get(&place).map(Messages::typed);
        let typed = typed.unwrap_or_default().to_owned();
        self.git_commit.input.clone().update(cx, |input, cx| {
            input.set_auto_grow(least, most, cx);
            if input.text().len() == 0 && !typed.is_empty() {
                input.set_value(typed, w, cx);
            }
        });
    }

    /// The file in the active editor, and whether it shows the staged one.
    pub(super) fn changed_file(&self) -> Option<(PathBuf, bool)> {
        match self.front_tab()? {
            Tab::Diff(editor, _) => match &editor.git {
                Some((path, staged)) => Some((path.clone(), *staged)),
                None => {
                    let uri = url::Url::parse(&editor.modified).ok()?;
                    Some((uri.to_file_path().ok()?, false))
                }
            },
            Tab::Images(pair) => (pair.origin.git.clone()).or_else(|| Some((pair.file()?, false))),
            tab => Some((tab.path()?.to_owned(), false)),
        }
    }

    fn reveal_change(&mut self, expand: bool, cx: &mut Context<Self>) {
        let Some(Some((path, staged))) = self.changes.followed.clone() else {
            return;
        };
        if self.settings.get("scm.autoReveal", "") == false {
            return;
        }
        let git = self.scm.active.is_none();
        let shown = self.shown_repository();
        let owner = shown.filter(|_| self.changes.together.on);
        // The staged side of a comparison is no file of its own.
        let fits = |group: usize| !(git && staged) || group == STAGED;
        let list = &mut self.changes;
        if let Some(Key::File(group, selected)) = &list.selected
            && *selected == path
            && fits(*group)
            && (owner.is_none() || list.together.at == owner)
            && list.position().is_some()
        {
            return;
        }
        if let Some(owner) = owner {
            match list.together.is_open(owner) {
                Some(true) => {}
                Some(false) if expand => {
                    self.fold_repository(owner, false);
                }
                _ => return,
            }
        }
        let groups: Vec<usize> = match self.scm.active {
            // From the last choice to the first.
            None => vec![STAGED, MERGE, UNTRACKED, CHANGES],
            Some(handle) => self.scm.entries.get(&handle).map_or(vec![], |entry| {
                entry
                    .model
                    .groups
                    .iter()
                    .map(|group| group.handle)
                    .collect()
            }),
        };
        for group in groups.into_iter().rev().filter(|group| fits(*group)) {
            if !self.has_change(group, &path) {
                continue;
            }
            let key = Key::File(group, path.clone());
            let closed = self.changes.closed.entry(shown).or_default();
            let around = rows::around(&key, closed);
            if !around.is_empty() {
                if !expand {
                    continue;
                }
                closed.retain(|key| !around.contains(key));
                self.build_changes();
            }
            self.changes.selected = Some(key);
            self.changes.together.at = owner;
            if let Some(row) = self.changes.position() {
                self.changes.select(row);
            }
            cx.notify();
            return;
        }
    }

    fn has_change(&self, group: usize, path: &Path) -> bool {
        match self.scm.active.and_then(|id| self.scm.entries.get(&id)) {
            None => {
                let grouping = self.grouping();
                let mut changes = self.git.changes.iter();
                changes.any(|change| change.path == path && grouping(change) == Some(group))
            }
            Some(entry) => (entry.model.groups.iter())
                .filter(|other| other.handle == group)
                .any(|group| group.resources.iter().any(|item| item.path == path)),
        }
    }

    /// Open or close a group or a folder.
    pub(in crate::workbench) fn turn_changes(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(Row {
            repo,
            key,
            open: Some(open),
            ..
        }) = self.changes.rows.get(row)
        else {
            return;
        };
        let (repo, key, open) = (*repo, key.clone(), *open);
        if let (Key::Repository, Some(repo)) = (&key, repo) {
            self.fold_repository(repo, open);
            return cx.notify();
        }
        let owner = repo.or(self.shown_repository());
        let closed = self.changes.closed.entry(owner).or_default();
        if open {
            closed.insert(key);
        } else {
            closed.remove(&key);
        }
        self.build_changes();
        cx.notify();
    }

    /// Open or close a group or a folder with all folders in it. Other rows
    /// do the same as always.
    pub(in crate::workbench) fn turn_change_rows(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.changes.rows.get(row);
        let Some((top, Some(open))) = found
            .filter(|row| matches!(row.key, Key::Group(_) | Key::Folder(..)))
            .map(|row| (row.key.clone(), row.open))
        else {
            return self.open_change_row(row, true, w, cx);
        };
        if !self.enter_row(row, w, cx) {
            return;
        }
        self.changes.mark(row);
        w.focus(&self.changes.focus, cx);
        let is_inside = |key: &Key| match (&top, key) {
            (Key::Group(own), Key::Folder(group, _)) => own == group,
            (Key::Folder(own, path), Key::Folder(group, inner)) => {
                own == group && inner.starts_with(path)
            }
            _ => *key == top,
        };
        // Folders in closed folders have no row.
        let rows = self.change_rows_with(&BTreeSet::new()).into_iter();
        let inside: Vec<_> = rows.map(|row| row.key).filter(is_inside).collect();
        let owner = self.shown_repository();
        let closed = self.changes.closed.entry(owner).or_default();
        match open {
            true => closed.extend(inside),
            false => closed.retain(|key| !inside.contains(key)),
        }
        self.build_changes();
        cx.notify();
    }

    /// A click on a row leaves the keys in the list, Enter moves them to the
    /// editor.
    pub(in crate::workbench) fn open_change_row(
        &mut self,
        row: usize,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(found) = self.changes.rows.get(row).cloned() else {
            return;
        };
        if matches!(found.key, Key::Message(_)) || !self.enter_row(row, w, cx) {
            return;
        }
        self.changes.mark(row);
        w.focus(&self.changes.focus, cx);
        let Key::File(group, _) = found.key else {
            return self.turn_changes(row, cx);
        };
        match self.scm.active {
            None => {
                let Some(change) = self.git.changes.get(found.item).cloned() else {
                    return;
                };
                if self.git_setting_on("openDiffOnClick") || change.status == "D" {
                    self.compare_change(change, keeps_focus, w, cx);
                } else {
                    self.open_change(&change, w, cx);
                }
            }
            Some(handle) => {
                if let Some(resource) = self.provided_resource(row) {
                    self.scm_resource(handle, group, resource, keeps_focus, cx);
                }
            }
        }
        cx.notify();
    }

    /// What an extension calls the file of a row.
    pub(super) fn provided_resource(&self, row: usize) -> Option<usize> {
        let found = self.changes.rows.get(row)?;
        let entry = self.scm.entries.get(&self.scm.active?)?;
        let mut groups = entry.model.groups.iter();
        let group = groups.find(|group| group.handle == found.key.group())?;
        Some(group.resources.get(found.item)?.handle)
    }

    pub(in crate::workbench) fn changes_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || !self.changes.focus.is_focused(w) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let typing = self.seeks_in(list_commands::List::Changes);
        let stops = self.stops(list_commands::List::Changes);
        let list = &mut self.changes;
        let current = list.position();
        match key {
            _ if mods.modified() => return false,
            "enter" => {
                if let Some(row) = current {
                    self.open_change_row(row, false, w, cx);
                }
            }
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                if let Some(row) = list.step(stops, current, key) {
                    list.select(row);
                }
            }
            "space" if !typing => {
                if let Some(row) = current {
                    self.turn_changes(row, cx);
                }
            }
            "left" | "right" => {
                let Some(row) = current else {
                    return true;
                };
                let (open, depth) = (list.rows[row].open, list.rows[row].depth);
                let next = match (key, open) {
                    ("left", Some(true)) | ("right", Some(false)) => {
                        self.turn_changes(row, cx);
                        return true;
                    }
                    ("right", Some(true)) => {
                        let next = beside_fields(&list.rows, row + 1, false);
                        next.filter(|next| list.rows[*next].depth > depth)
                    }
                    ("left", _) => (0..row).rev().find(|ix| list.rows[*ix].depth < depth),
                    _ => None,
                };
                if let Some(next) = next {
                    list.select(next);
                }
            }
            _ => return self.type_to(list_commands::List::Changes, event, cx),
        }
        cx.notify();
        true
    }

    pub(in crate::workbench) fn change_name(&self, row: usize) -> String {
        let row = &self.changes.rows[row];
        match &row.key {
            Key::Group(group) => {
                let owner = row.repo.or(self.shown_repository());
                self.group_title(owner, *group)
            }
            Key::Repository | Key::Folder(..) => row.names.clone(),
            Key::Message(_) => String::new(),
            Key::File(_, path) => name(path),
        }
    }

    /// The texts of a row that a search looks at. A list finds files by their
    /// folders, too.
    pub(in crate::workbench) fn change_names(&self, row: &Row) -> Names {
        match &row.key {
            Key::Repository | Key::Message(_) => vec![],
            Key::Group(group) => {
                let owner = row.repo.or(self.shown_repository());
                vec![self.group_title(owner, *group)]
            }
            Key::Folder(..) => vec![row.names.clone()],
            Key::File(_, path) => {
                let name = name(path);
                if self.changes.is_tree() {
                    return vec![name];
                }
                let root = match row.repo.or(self.shown_repository()) {
                    Some(Id::Provider(handle)) => {
                        let entry = self.scm.entries.get(&handle);
                        entry.and_then(|entry| entry.model.root.as_deref())
                    }
                    Some(Id::Git(id)) => {
                        let known = self.repositories.get(id);
                        known.map(|known| &*known.place.root)
                    }
                    None => Some(self.git_root()),
                };
                let whole = root.and_then(|root| path.strip_prefix(root).ok());
                vec![name, whole.unwrap_or(path).display().to_string()]
            }
        }
    }

    fn group_title(&self, owner: Option<Id>, group: usize) -> String {
        let Some(Id::Provider(handle)) = owner else {
            return groups::title(group).into();
        };
        let entry = self.scm.entries.get(&handle);
        let mut groups = entry.iter().flat_map(|entry| &entry.model.groups);
        let found = groups.find(|other| other.handle == group);
        found.map_or_else(String::new, |group| group.label.clone())
    }

    /// Title of a group and how many changes are in it.
    pub(in crate::workbench) fn change_group(&self, group: usize) -> (String, usize) {
        let Some(entry) = self.scm.active.and_then(|id| self.scm.entries.get(&id)) else {
            let grouping = self.grouping();
            let changes = self.git.changes.iter();
            let count = changes.filter(|change| grouping(change) == Some(group));
            return (groups::title(group).into(), count.count());
        };
        let found = entry
            .model
            .groups
            .iter()
            .find(|other| other.handle == group);
        found.map_or_else(Default::default, |group| {
            (group.label.clone(), group.resources.len())
        })
    }

    /// The field of the repository that is shown.
    fn message_input(&self) -> Option<&Entity<TextareaState>> {
        match self.scm.active {
            None => self.shows_message().then_some(&self.git_commit.input),
            Some(handle) => {
                let entry = self.scm.entries.get(&handle)?;
                entry.model.input.visible.then_some(&entry.input)
            }
        }
    }

    /// Whether there is a field for the next commit.
    pub(in crate::workbench) fn shows_message(&self) -> bool {
        !self.git.branch.is_empty() && self.git_setting_on("showCommitInput")
    }

    fn message_place(&self) -> Place {
        let Some(entry) = self.scm.active.and_then(|id| self.scm.entries.get(&id)) else {
            return self.git_place();
        };
        (
            entry.model.label.clone(),
            entry.model.root.clone().unwrap_or_default(),
        )
    }

    pub(super) fn git_place(&self) -> Place {
        ("Git".into(), self.git_root().to_owned())
    }

    pub(in crate::workbench) fn message_context(
        &self,
        w: &Window,
        cx: &gpui::App,
    ) -> [(&'static str, bool); 4] {
        let input = self.message_input();
        let input = input.filter(|input| input.focus_handle(cx).is_focused(w));
        let state = input.map(|input| input.read(cx));
        [
            ("scmRepository", state.is_some()),
            (
                "scmInputIsInFirstPosition",
                state.is_some_and(|state| state.cursor() == 0),
            ),
            (
                "scmInputIsInLastPosition",
                state.is_some_and(|state| state.cursor() == state.text().len()),
            ),
            (
                "scmInputHasValidationMessage",
                state.is_some() && self.has_message_note(cx),
            ),
        ]
    }

    fn has_message_note(&self, cx: &gpui::App) -> bool {
        match self.scm.active {
            None => self.message_note(cx).is_some(),
            Some(handle) => (self.scm.entries.get(&handle))
                .is_some_and(|entry| entry.model.input.validation.is_some()),
        }
    }

    /// Whether a key means something else in the field right now.
    pub(in crate::workbench) fn message_refuses(
        &self,
        id: &str,
        w: &Window,
        cx: &gpui::App,
    ) -> bool {
        if !in_message(id) {
            return false;
        }
        let input = self.message_input();
        let Some(input) = input.filter(|input| input.focus_handle(cx).is_focused(w)) else {
            return true;
        };
        let state = input.read(cx);
        let note = self.has_message_note(cx);
        state.is_composing()
            || match id {
                PREVIOUS => state.cursor() > 0,
                NEXT => state.cursor() < state.text().len(),
                HIDE_NOTE => !note,
                CLEAR => note || !state.selected_range().is_empty() || state.text().len() == 0,
                _ => false,
            }
    }

    fn show_message(&mut self, text: String, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.message_input().cloned() else {
            return;
        };
        input.update(cx, |state, cx| {
            if state.value().as_ref() != text {
                state.replace_all(text.clone(), w, cx);
            }
            let at = if back { 0 } else { text.len() };
            state.set_selected_range(at..at, cx);
        });
    }

    fn select_group(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let is_focused = self.changes.focus.is_focused(w);
        self.show_side(Sidebar::Git, w, cx);
        self.sync_changes(cx);
        let owner = self.shown_repository();
        let list = &mut self.changes;
        let key = |row: &Row| match row.key {
            Key::Group(group) if row.repo.is_none() || row.repo == owner => Some(group),
            _ => None,
        };
        let groups: Vec<_> = list.rows.iter().filter_map(key).collect();
        let current = match list.selected {
            Some(Key::Group(group)) if is_focused => Some(group),
            _ => None,
        };
        if let Some(group) = rows::next_group(&groups, current, back) {
            list.selected = Some(Key::Group(group));
            list.together.at = owner;
            if let Some(row) = list.position() {
                list.select(row);
            }
            let focus = list.focus.clone();
            w.focus(&focus, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn changes_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if in_message(id) {
            return self.message_command(id, w, cx);
        }
        match id {
            NEXT_GROUP | PREVIOUS_GROUP => return self.select_group(id == PREVIOUS_GROUP, w, cx),
            NEXT_INPUT | PREVIOUS_INPUT => return self.focus_message(id == PREVIOUS_INPUT, w, cx),
            together::SINGLE | together::MULTIPLE => return self.together_command(id, cx),
            _ if !self.side_visible(Sidebar::Git) => return,
            LIST | LIST_TOO => self.changes.mode = Some(Mode::List),
            TREE | TREE_TOO => self.changes.mode = Some(Mode::Tree),
            BY_NAME | BY_PATH | BY_STATUS if !self.changes.is_tree() => {
                self.changes.sort = Some(match id {
                    BY_NAME => Sort::Name,
                    BY_STATUS => Sort::Status,
                    _ => Sort::Path,
                });
            }
            COLLAPSE if self.enter_selected(w, cx) => self.close_folders(),
            _ if together::handles(id) => self.together_command(id, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Close every folder in the group of the selected row.
    fn close_folders(&mut self) {
        let group = self.changes.selected.as_ref().map(Key::group);
        let Some(group) = group.filter(|group| *group != usize::MAX) else {
            return;
        };
        let owner = self.shown_repository();
        // Folders in closed folders have no row, and a search hides others.
        let rows = self.change_rows_with(&BTreeSet::new());
        let rows = rows.into_iter().map(|row| row.key);
        let folders = rows.filter(|key| matches!(key, Key::Folder(other, _) if *other == group));
        let folders: Vec<_> = folders.collect();
        let closed = self.changes.closed.entry(owner).or_default();
        closed.extend(folders);
        self.changes.selected = Some(Key::Group(group));
        self.build_changes();
    }

    fn message_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.message_refuses(id, w, cx) {
            return;
        }
        let Some(input) = self.message_input().cloned() else {
            return;
        };
        match id {
            ACCEPT => match self.scm.active {
                None => self.git_command(commits::COMMIT, w, cx),
                Some(handle) => self.scm_input(handle, true, cx),
            },
            HIDE_NOTE => {
                match self.scm.active {
                    None => self.git_commit.hides_note = Some(input.read(cx).value()),
                    Some(handle) => {
                        if let Some(entry) = self.scm.entries.get_mut(&handle) {
                            entry.model.input.validation = None;
                        }
                    }
                }
                cx.notify();
            }
            CLEAR => self.show_message(String::new(), false, w, cx),
            _ => {
                let back = matches!(id, PREVIOUS | FORCE_PREVIOUS);
                let shown = input.read(cx).value();
                let messages = self.changes.messages.entry(self.message_place());
                let text = messages.or_default().step(&shown, back).to_owned();
                self.show_message(text, back, w, cx);
            }
        }
    }

    /// Remember what someone types, for the next session.
    pub(super) fn note_message(&mut self, place: Place, text: &str) {
        self.changes.messages.entry(place).or_default().note(text);
    }

    /// A commit or an extension put another text into the field.
    pub(super) fn message_replaced(&mut self, place: Place, before: &str, after: &str) {
        let messages = self.changes.messages.entry(place).or_default();
        messages.replaced(before, after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_know_where_they_work() {
        assert!(in_message(PREVIOUS) && handles(PREVIOUS));
        assert!(handles(BY_STATUS) && !in_message(BY_STATUS));
        assert!(!handles("workbench.scm.action.toggleShowStructuralDiff"));
    }

    #[test]
    fn a_session_keeps_the_view_and_the_messages() {
        let text = r#"{"mode":"tree","sort":null,"messages":[["Git","/a",["One","Two"]]]}"#;
        let memory: Memory = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&memory).unwrap(), text);
        let memory: Memory = serde_json::from_str("{}").unwrap();
        assert!(memory.mode.is_none() && memory.messages.is_empty());
        let text = r#"{"mode":null,"sort":null,"messages":[],"after":[["/a","push"]]}"#;
        let memory: Memory = serde_json::from_str(text).unwrap();
        assert_eq!(memory.after, [("/a".into(), After::Push)]);
        assert_eq!(serde_json::to_string(&memory).unwrap(), text);
    }
}
