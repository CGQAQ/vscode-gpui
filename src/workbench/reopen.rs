//! Reopen reads the current file from disk. Closed entries must never retain
//! an editor entity, an extension handle, or the contents of a discarded draft.
use super::*;
use crate::{disk, remote};
use developer::tool::Kind;
use serde::{Deserialize, Serialize};

const LIMIT: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Slot {
    group: usize,
    index: usize,
    pinned: bool,
    // Only a group's last tab can cause its divider to disappear.
    layout: Option<groups::Layout>,
}

impl Slot {
    fn capture(groups: &groups::Groups, ix: usize) -> Option<Self> {
        let group = groups.group_of(ix)?;
        let tabs = groups.indices(group);
        Some(Self {
            group,
            index: tabs.iter().position(|&i| i == ix)?,
            pinned: groups.is_pinned(ix),
            layout: (groups.split() && tabs.len() == 1 && groups.grid().contains(&group))
                .then(|| groups.layout.clone()),
        })
    }

    /// The group that it goes to, if the groups are the same.
    fn group_now(&self, groups: &groups::Groups) -> usize {
        let last = groups.groups_in(groups::MAIN).end - 1;
        self.group.min(last)
    }

    fn restore(self, groups: &mut groups::Groups, ix: usize) {
        // It opened in the window in front, and its group is of another one.
        let elsewhere = groups
            .group_of(ix)
            .filter(|&group| groups.window_of(group) != groups::MAIN);
        if elsewhere.is_none()
            && let Some(layout) = self.layout
        {
            groups.restore_split(ix, self.group, layout);
        }
        let last = groups.groups_in(groups::MAIN).end - 1;
        let group = elsewhere.unwrap_or(self.group.min(last));
        groups.set_pinned(ix, self.pinned);
        // insert_at takes a gap before removing the source tab.
        let strip = groups.indices(group);
        let offset = strip
            .iter()
            .position(|&i| i == ix)
            .is_some_and(|i| i < self.index);
        let slot = self
            .index
            .saturating_add(usize::from(offset))
            .min(strip.len());
        groups.insert_at(ix, group, slot);
        if let Some(index) = groups.indices(group).iter().position(|&i| i == ix) {
            groups.scroll(group).scroll_to_item(index);
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
enum Editor {
    Text {
        path: PathBuf,
        selection: (Pos, Pos),
        mode: Option<String>,
    },
    Settings,
    Shortcuts,
    Profiles,
    #[serde(skip)]
    Tool(Kind),
    // Re-run the query against current buffers and roots. Search text and
    // results are never persisted in session history.
    #[serde(skip)]
    Search(workspace::search::Query),
    SavedSearch {
        path: PathBuf,
    },
    Image {
        path: PathBuf,
        kind: media::Kind,
        view: media::zoom::View,
    },
    Changes(diff::many::Saved),
    /// The versions, and the editor that showed them.
    #[serde(skip)]
    Comparison(diff::kept::Kept, String),
    /// Another window must not find the pages that were closed in this one.
    #[serde(skip)]
    Browser(Box<browsers::Saved>),
    // Provider-backed views must be opened by a live host, never restored
    // from persisted extension identifiers.
    #[serde(skip)]
    Custom {
        path: PathBuf,
        view_type: String,
    },
    #[serde(skip)]
    Notebook {
        path: PathBuf,
        cell: usize,
        selections: Vec<std::ops::Range<usize>>,
    },
    #[serde(skip)]
    Extension {
        id: String,
        name: String,
        version: String,
        local: bool,
    },
}

impl Editor {
    fn path(&self) -> Option<&Path> {
        match self {
            Self::SavedSearch { path }
            | Self::Image { path, .. }
            | Self::Text { path, .. }
            | Self::Custom { path, .. }
            | Self::Notebook { path, .. } => Some(path),
            _ => None,
        }
    }

    fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Settings, Self::Settings) | (Self::Shortcuts, Self::Shortcuts) => true,
            (Self::Search(a), Self::Search(b)) => a == b,
            (Self::Tool(a), Self::Tool(b)) => a == b,
            (Self::Changes(a), Self::Changes(b)) => a.same_list(b),
            (Self::Comparison(a, _), Self::Comparison(b, _)) => a.is_same(b),
            (Self::Extension { id, .. }, Self::Extension { id: other, .. }) => {
                id.eq_ignore_ascii_case(other)
            }
            _ => self.path().is_some() && self.path() == other.path(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    editor: Editor,
    slot: Slot,
    batch: u64,
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct History {
    entries: VecDeque<Entry>,
    #[serde(skip)]
    batch: Option<u64>,
}

impl History {
    pub(super) fn snapshot(&self) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .filter(|entry| {
                    matches!(
                        entry.editor,
                        Editor::Text { .. }
                            | Editor::SavedSearch { .. }
                            | Editor::Image { .. }
                            | Editor::Settings
                    )
                })
                .cloned()
                .collect(),
            batch: None,
        }
    }

    pub(super) fn remap(&mut self, old: &Path, new: Option<&Path>) {
        self.entries.retain_mut(|entry| {
            let path = match &mut entry.editor {
                Editor::SavedSearch { path }
                | Editor::Image { path, .. }
                | Editor::Text { path, .. }
                | Editor::Notebook { path, .. }
                | Editor::Custom { path, .. } => path,
                // The versions belong to the old name.
                Editor::Comparison(kept, _) => {
                    return !kept.files().any(|path| path.starts_with(old));
                }
                _ => return true,
            };
            let Ok(suffix) = path.strip_prefix(old) else {
                return true;
            };
            let Some(new) = new else { return false };
            *path = if suffix.as_os_str().is_empty() {
                new.to_owned()
            } else {
                new.join(suffix)
            };
            true
        });
    }

    fn next_batch(&self) -> u64 {
        self.entries
            .back()
            .map_or(1, |entry| entry.batch.wrapping_add(1))
    }

    pub(super) fn begin_batch(&mut self) {
        self.batch = Some(self.next_batch());
    }

    pub(super) fn end_batch(&mut self) {
        self.batch = None;
    }

    fn push(&mut self, editor: Editor, slot: Slot) {
        let batch = self.batch.unwrap_or_else(|| self.next_batch());
        self.entries.retain(|entry| !entry.editor.same_as(&editor));
        self.entries.push_back(Entry {
            editor,
            slot,
            batch,
        });
        while self.entries.len() > LIMIT {
            self.entries.pop_front();
        }
    }

    fn pop_batch(&mut self) -> Option<Vec<Entry>> {
        let batch = self.entries.back()?.batch;
        let mut entries = Vec::new();
        while self
            .entries
            .back()
            .is_some_and(|entry| entry.batch == batch)
        {
            entries.push(self.entries.pop_back().unwrap());
        }
        Some(entries)
    }
}

impl Workbench {
    pub(super) fn remember_closed(&mut self, ix: usize, cx: &gpui::App) {
        // Quick Open closes what it only showed.
        if self.quick.preview.active() {
            return;
        }
        let Some(slot) = Slot::capture(&self.groups, ix) else {
            return;
        };
        // The same text can be in other groups, and only texts come back beside
        // their other views.
        if self.sibling_view(ix).is_some() && self.tabs[ix].text().is_none() {
            return;
        }
        let editor = match &self.tabs[ix] {
            Tab::Linked(view) => {
                let model = self.model_index(ix).and_then(|ix| self.tabs[ix].doc());
                let path = view.path.clone().filter(|_| model.is_some());
                let Some(path) = path else { return };
                Editor::Text {
                    path,
                    selection: view.selection,
                    mode: None,
                }
            }
            Tab::Doc(doc) if !doc.preloaded => {
                let Some(path) = doc.path.clone() else { return };
                Editor::Text {
                    path,
                    selection: doc.selection,
                    mode: doc.mode.clone().filter(|_| !doc.guessed),
                }
            }
            Tab::Settings(_) => Editor::Settings,
            Tab::Shortcuts(_) => Editor::Shortcuts,
            Tab::Profiles(_) => Editor::Profiles,
            // The output may not be there any more.
            Tab::Tool(page) if page.kind == Kind::Output => return,
            Tab::Tool(page) => Editor::Tool(page.kind),
            Tab::Search(page) => match page.path() {
                Some(path) => Editor::SavedSearch {
                    path: path.to_owned(),
                },
                None => Editor::Search(page.search.settings(cx)),
            },
            Tab::Image(page) => Editor::Image {
                path: page.path.clone(),
                kind: page.kind,
                view: page.view(),
            },
            Tab::Changes(page) if !refactor::is_preview(page) => Editor::Changes(page.saved()),
            Tab::Diff(..) | Tab::Images(_) => match self.compared_in(ix) {
                Some((kept, editor)) if kept.is_known() => Editor::Comparison(kept, editor),
                _ => return,
            },
            Tab::Browser(page) => Editor::Browser(Box::new(page.saved())),
            Tab::Extension(page) => Editor::Extension {
                id: page.listing.id.clone(),
                name: page.listing.display_name.clone(),
                version: page.listing.version.clone(),
                local: page.local,
            },
            Tab::Notebook(book) if self.host.is_some() => Editor::Notebook {
                path: match &book.path {
                    Some(path) => path.clone(),
                    None => return,
                },
                cell: book.selection.focus,
                selections: book.selection.ranges.clone(),
            },
            Tab::Unopened(page) if self.host.is_some() && self.is_waiting_page(ix) => {
                let Some(kept) = self.kept_editor(ix) else {
                    return;
                };
                Editor::Custom {
                    path: page.path.clone(),
                    view_type: kept.view_type,
                }
            }
            Tab::Custom(custom) if self.host.is_some() => {
                let Some(view_type) = custom.pane.view_type.clone() else {
                    return;
                };
                if custom.is_untitled() {
                    return;
                }
                Editor::Custom {
                    path: custom.path.clone(),
                    view_type,
                }
            }
            _ => return,
        };
        self.closed_editors.push(editor, slot);
    }

    pub(super) fn place_reopened(&mut self, ix: usize, slot: Slot) {
        self.groups.sync(self.tabs.len(), ix);
        slot.restore(&mut self.groups, ix);
        self.sync_panels();
        self.sync_tabs();
    }

    pub(super) fn can_reopen(&self) -> bool {
        self.closed_editors.entries.back().is_some()
    }

    pub(super) fn reopen_closed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Restore a batch in reverse removal order to undo the index shifts
        // caused by earlier removals. Skip missing or already-open editors.
        while let Some(batch) = self.closed_editors.pop_batch() {
            let mut reopened = false;
            for entry in batch {
                reopened |= self.reopen_entry(entry, w, cx);
            }
            if reopened {
                return;
            }
        }
        self.message("info", "No closed editors to reopen.", cx);
    }

    /// Whether the group of a closed editor has its file in a tab, or another
    /// one if it's no text.
    fn is_open_there(&self, entry: &Entry) -> bool {
        let Some(ix) = entry.editor.path().and_then(|path| self.index(path)) else {
            return false;
        };
        let group = entry.slot.group_now(&self.groups);
        let mut tabs = self.groups.indices(group).iter();
        !matches!(entry.editor, Editor::Text { .. })
            || entry.slot.layout.is_some()
            || self.tabs[ix].doc().is_none()
            || tabs.any(|&tab| self.model_index(tab) == Some(ix))
    }

    fn reopen_entry(&mut self, entry: Entry, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_there = |path: &Path| match remote::is(path) {
            true => !disk::is_loaded(path) || disk::metadata(path).is_ok_and(|meta| meta.file),
            false => {
                path.is_absolute()
                    && path.is_file()
                    && workspace::canonicalize(path).as_deref().ok() == Some(path)
            }
        };
        if let Some(path) = entry.editor.path()
            && document::scheme(path).is_none()
            && (!is_there(path)
                || self.is_open_there(&entry)
                || self.notebook_index(path).is_some()
                || self.image_index(path).is_some()
                || self.search_file_index(path).is_some())
        {
            return false;
        }
        if let Some(path) = entry.editor.path().filter(|path| !disk::is_loaded(path)) {
            let (path, limit) = (path.to_owned(), self.most_bytes(path));
            let known = entry.clone();
            if self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                // The one before it takes the place of a file that is gone.
                if !app.reopen_entry(known, w, cx) {
                    app.reopen_closed(w, cx);
                }
            }) {
                return true;
            }
        }
        match entry.editor {
            Editor::Text {
                path,
                selection: (anchor, caret),
                mode,
            } => {
                // Its group may still know more than the selection.
                let known = self.knows_view(&path, self.groups.focused());
                let position = (!known).then_some(caret);
                // Another view of it must stay where it is.
                let beside = self
                    .index(&path)
                    .map(|_| entry.slot.group_now(&self.groups));
                let placement = host::Placement {
                    preview: Some(false),
                    column: beside.map(|group| group as i32),
                    ..Default::default()
                };
                let auto = position.is_none();
                self.open_file_as(&path, position, auto, placement, w, cx);
                if self.tabs.get(self.active).and_then(Tab::path) != Some(&path) {
                    return false;
                }
                if let Some(mode) = mode {
                    self.set_mode(self.active, mode, true, cx);
                }
                if !known {
                    self.set_selection(self.active, anchor, caret, cx);
                }
            }
            Editor::Search(query) => self.reopen_search_editor(query, w, cx),
            Editor::SavedSearch { path } => {
                let Ok(ix) = self.add_search_file(&path, w, cx) else {
                    return false;
                };
                self.place_tab(
                    ix,
                    host::Placement {
                        preview: Some(false),
                        ..Default::default()
                    },
                    w,
                    cx,
                );
            }
            Editor::Image { path, kind, view } => {
                let ix = self.add_media(path, kind, view, w, cx);
                let placement = host::Placement {
                    preview: Some(false),
                    ..Default::default()
                };
                self.place_tab(ix, placement, w, cx);
            }
            Editor::Changes(saved) => {
                if self.has_multi_diff(&saved) {
                    return false;
                }
                let ix = self.restore_multi_diff(saved, cx);
                self.place_tab(ix, host::Placement::default(), w, cx);
            }
            Editor::Comparison(kept, editor) => {
                if self.has_comparison(&kept) {
                    return false;
                }
                let slot = entry.slot;
                let placement = host::Placement {
                    preview: Some(false),
                    ..Default::default()
                };
                // It is in its place as soon as the versions are there.
                let done =
                    move |app: &mut Self, ix: usize, _: &mut Window, cx: &mut Context<Self>| {
                        app.place_reopened(ix, slot);
                        cx.notify();
                    };
                self.open_compared(kept, &editor, placement, done, w, cx);
                return true;
            }
            Editor::Browser(saved) => {
                let Some(ix) = self.restore_browser(*saved, w, cx) else {
                    return false;
                };
                let placement = host::Placement {
                    preview: Some(false),
                    ..Default::default()
                };
                self.place_tab(ix, placement, w, cx);
            }
            Editor::Shortcuts => {
                if self.tabs.iter().any(|tab| matches!(tab, Tab::Shortcuts(_))) {
                    return false;
                }
                self.show_shortcuts(w, cx);
            }
            Editor::Profiles => {
                if self.tabs.iter().any(|tab| matches!(tab, Tab::Profiles(_))) {
                    return false;
                }
                self.show_profiles(None, w, cx);
            }
            Editor::Tool(kind) => {
                if self.tool_page(kind).is_some() {
                    return false;
                }
                match kind {
                    // Their contents are still there.
                    Kind::Disassembly | Kind::Memory => self.show_tool(kind, w, cx),
                    Kind::Notes => self.show_notes_page(w, cx),
                    Kind::Trust => self.manage_trust(w, cx),
                    _ => self.developer_command(kind.command(), w, cx),
                }
            }
            Editor::Settings => {
                if self.tabs.iter().any(|tab| matches!(tab, Tab::Settings(_))) {
                    return false;
                }
                self.show_preferences(w, cx);
            }
            Editor::Extension {
                id,
                name,
                version,
                local,
            } => {
                if self.tabs.iter().any(|tab| matches!(tab, Tab::Extension(_))) {
                    return false;
                }
                if local {
                    self.preview_local(&id, w, cx);
                } else {
                    self.preview_listing(
                        crate::registry::Listing {
                            id,
                            display_name: name,
                            version,
                            description: String::new(),
                            downloads: 0,
                            ..Default::default()
                        },
                        w,
                        cx,
                    );
                }
            }
            Editor::Custom { path, view_type } => {
                if self.host.is_none() {
                    return false;
                }
                self.send(json!({"type":"openEditor", "path":path,"viewType":view_type,"reopen":entry.slot}));
                return true;
            }
            Editor::Notebook {
                path,
                cell,
                selections,
            } => {
                if self.host.is_none() {
                    return false;
                }
                self.send(json!({"type":"notebook","op":"open","path":path,"reopen":entry.slot,"cell":cell,"selections":selections}));
                return true;
            }
        }
        self.place_reopened(self.active, entry.slot);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot() -> Slot {
        Slot {
            group: 0,
            index: 1,
            pinned: false,
            layout: None,
        }
    }

    fn text(path: &str) -> Editor {
        Editor::Text {
            path: path.into(),
            mode: Some("rust".into()),
            selection: (
                Pos {
                    line: 0,
                    character: 3,
                },
                Pos::default(),
            ),
        }
    }

    #[test]
    fn history_is_limited_deduplicated_remapped_and_restored_in_batches() {
        let mut history = History::default();
        for i in 0..LIMIT + 5 {
            history.push(text(&format!("folder/{i}")), slot());
        }
        history.push(text("folder/10"), slot());
        assert_eq!(history.entries.len(), LIMIT);
        assert_eq!(
            history.entries.front().unwrap().editor.path(),
            Some(Path::new("folder/5"))
        );
        history.begin_batch();
        history.push(text("other/x"), slot());
        history.push(text("other/y"), slot());
        history.end_batch();
        history.remap(Path::new("other"), Some(Path::new("new")));
        let batch = history.pop_batch().unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].editor.path(), Some(Path::new("new/y")));
        assert_eq!(batch[1].editor.path(), Some(Path::new("new/x")));
        assert_eq!(
            history.pop_batch().unwrap()[0].editor.path(),
            Some(Path::new("folder/10"))
        );
        history.remap(Path::new("folder"), None);
        assert!(history.pop_batch().is_none());
    }

    #[test]
    fn persistent_entries_only_store_native_locations() {
        let mut history = History::default();
        history.push(text("a"), slot());
        history.push(
            Editor::Custom {
                path: "b".into(),
                view_type: "provider".into(),
            },
            slot(),
        );
        history.push(
            Editor::Notebook {
                path: "c".into(),
                cell: 2,
                selections: vec![],
            },
            slot(),
        );
        history.push(
            Editor::Search(workspace::search::Query {
                term: "private-query".to_owned(),
                ..Default::default()
            }),
            slot(),
        );
        let raw = serde_json::to_string(&history.snapshot()).unwrap();
        assert!(!raw.contains("provider"));
        assert!(!raw.contains("private-query"));
        let mut restored: History = serde_json::from_str(&raw).unwrap();
        assert!(restored.pop_batch().unwrap()[0].editor == text("a"));
        assert!(restored.pop_batch().is_none());
    }

    #[test]
    fn restoring_a_pruned_first_group_preserves_its_divider_and_pins() {
        let mut groups = groups::Groups::default();
        groups.sync(2, 1);
        groups.split_tab(1, true);
        groups.layout.resize(1, 0.4);
        groups.set_pinned(0, true);
        let slot = Slot::capture(&groups, 0).unwrap();
        groups.removed(0);
        groups.sync(2, 1);
        slot.restore(&mut groups, 1);
        assert_eq!(groups.layout.root(), (true, 0.4));
        assert_eq!(groups.indices(0), [1]);
        assert_eq!(groups.indices(1), [0]);
        assert!(groups.is_pinned(1));
        assert_eq!(groups.focused(), 0);
    }

    #[test]
    fn a_page_reopens_in_the_window_in_front() {
        let mut groups = groups::Groups::default();
        groups.sync(2, 1);
        groups.split_tab(1, true);
        groups.sync(3, 2);
        let slot = Slot::capture(&groups, 0).unwrap();
        assert!(slot.layout.is_some());
        groups.removed(0);

        let other = groups.add_window(7);
        assert!(groups.insert_at(1, other, 0));
        groups.sync(3, 2);
        slot.restore(&mut groups, 2);
        assert_eq!(groups.window_of(groups.group_of(2).unwrap()), 7);
        assert_eq!((groups.indices(0), groups.len()), (&[0][..], 2));
    }

    #[test]
    fn restoring_a_middle_tab_respects_current_pins_and_layout() {
        let mut groups = groups::Groups::default();
        groups.sync(4, 1);
        let slot = Slot::capture(&groups, 1).unwrap();
        groups.removed(1);
        groups.set_pinned(0, true);
        groups.set_pinned(1, true);
        groups.sync(4, 3);
        slot.restore(&mut groups, 3);
        assert_eq!(groups.indices(0), [0, 1, 3, 2]);
        assert!(!groups.is_pinned(3));
        groups.split_tab(3, true);
        let slot = Slot::capture(&groups, 3).unwrap();
        groups.removed(3);
        groups.split_tab(2, false);
        groups.sync(4, 3);
        slot.restore(&mut groups, 3);
        assert_eq!(groups.len(), 2);
        assert!(!groups.layout.root().0);
    }
}
