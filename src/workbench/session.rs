//! A workspace's session belongs to one live window. Keep unsaved buffers
//! together with the exact original bytes used by the normal save conflict check.
use super::windows::Next;
use super::*;
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    sync::{Arc, Mutex},
};

mod migration;
mod notebooks;
mod others;
mod working_sets;
pub(super) use migration::SessionMove;
pub(super) use notebooks::{KeptNotebook, is_kept_notebook};
pub(super) use working_sets::WorkingSets;

const LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Draft {
    #[serde(default)]
    crlf: Option<bool>,
    original: SharedString,
    #[serde(default)]
    encoding: document::Encoding,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_encoding: Option<document::TextEncoding>,
    text: SharedString,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
struct Entry {
    #[serde(default)]
    search: bool,
    /// The file is shown as a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<media::zoom::View>,
    /// An extension reads the file again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    notebook: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<super::notebook::Place>,
    /// Or as sound or a video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media: Option<media::Kind>,
    /// The changes of several files. Their texts are read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    changes: Option<diff::many::Saved>,
    /// A comparison, around the text of this entry if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compared: Option<diff::kept::Kept>,
    /// The text is the result of a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merge: Option<source_control::merge::kept::Kept>,
    /// A page of the browser. It loads when somebody sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    browser: Option<browsers::Saved>,
    /// The number of a shell that a window can have again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal: Option<u64>,
    path: Option<PathBuf>,
    // The first saved view of a model carries the draft. Later views point
    // to its (pane, slot), including for untitled editors without a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linked: Option<(usize, usize)>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "placement::Placement::read"
    )]
    detached: Option<placement::Placement>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "detached::Part::read"
    )]
    part: Option<detached::Part>,
    draft: Option<Draft>,
    // Only needed when the backing bytes contain no line break.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_crlf: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback: Option<document::Encoding>,
    mode: Option<String>,
    selection: (Pos, Pos),
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    secondary: Vec<(Pos, Pos)>,
    selected: bool,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    preview: bool,
    /// The other half of a split editor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    half: Option<halves::Saved>,
}

/// The groups of editors, without anything else of the window.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Editors {
    panes: Vec<Vec<Entry>>,
    recent_editors: Vec<Vec<usize>>,
    recent_groups: Vec<usize>,
    empty_groups: Vec<usize>,
    locked_groups: Vec<usize>,
    maximized: bool,
    layout: Option<groups::Layout>,
    focused: usize,
    split: f32,
    stacked: bool,
}

impl Editors {
    /// What has unsaved changes, in one group.
    fn unsaved(self) -> Self {
        let entries = self.panes.into_iter().flatten();
        let mut pane: Vec<_> = entries.filter(Entry::is_unsaved).collect();
        for (ix, entry) in pane.iter_mut().enumerate() {
            entry.selected = ix == 0;
            entry.pinned = false;
            entry.detached = None;
            entry.part = None;
            entry.compared = None;
        }
        Self {
            panes: vec![pane],
            recent_editors: vec![],
            recent_groups: vec![],
            empty_groups: vec![],
            locked_groups: vec![],
            maximized: false,
            layout: None,
            focused: 0,
            split: 0.5,
            stacked: self.stacked,
        }
    }
}

impl Snapshot {
    fn editors(&self) -> Editors {
        Editors {
            panes: self.panes.clone(),
            recent_editors: self.recent_editors.clone(),
            recent_groups: self.recent_groups.clone(),
            empty_groups: self.empty_groups.clone(),
            locked_groups: self.locked_groups.clone(),
            maximized: self.maximized,
            layout: self.layout.clone(),
            focused: self.focused,
            split: self.split,
            stacked: self.stacked,
        }
    }
}

// Store the JSON as text to distinguish setState(null) from no state and
// avoid interpreting user keys as RPC objects. Never checkpoint HTML, local
// resource roots or script privileges. Limit webviews independently of drafts.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct WebviewDraft {
    pub id: String,
    pub view_type: String,
    pub owner: String,
    title: String,
    column: usize,
    active: bool,
    #[serde(default)]
    find: bool,
    pub state: Option<SharedString>,
}

fn bounded_panels(panels: impl Iterator<Item = WebviewDraft>) -> Vec<WebviewDraft> {
    panels
        .filter(|item| {
            !item.id.is_empty()
                && item.id.len() <= 128
                && !item.owner.is_empty()
                && item.owner.len() <= 512
                && !item.view_type.is_empty()
                && item.view_type.len() <= 1024
                && item.title.len() <= 4096
                && item.column < 64
                && item
                    .state
                    .as_ref()
                    .is_none_or(|s| s.len() <= crate::webview::MAX_STATE_BYTES)
        })
        .take(16)
        .collect()
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Snapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    webviews: Vec<WebviewDraft>,
    panes: Vec<Vec<Entry>>,
    // Entries here refer to positions in the saved pane, never live tab IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_editors: Vec<Vec<usize>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_groups: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    empty_groups: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    locked_groups: Vec<usize>,
    /// Editors in other windows.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "others::read"
    )]
    windows: Vec<others::Saved>,
    #[serde(default)]
    maximized: bool,
    #[serde(default)]
    layout: Option<groups::Layout>,
    focused: usize,
    split: f32,
    #[serde(default)]
    stacked: bool,
    #[serde(default)]
    watches: Vec<String>,
    #[serde(default)]
    function_breakpoints: Vec<host::debug::FunctionBreakpoint>,
    #[serde(default)]
    data_breakpoints: Vec<host::debug::DataBreakpoint>,
    #[serde(default)]
    exception_settings: Vec<host::debug::ExceptionSetting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    launch: Option<host::debug::Launch>,
    #[serde(default)]
    closed_editors: reopen::History,
    /// Files that Quick Open lists first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_files: Vec<PathBuf>,
    /// The suggestions that were accepted here.
    #[serde(default, skip_serializing_if = "completions::Memory::is_empty")]
    suggestions: completions::Memory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    explorer: Option<workspace::tree::Memory>,
    #[serde(default)]
    sections: explorer::sections::Memory,
    #[serde(default, skip_serializing_if = "gallery::shelves::Memory::is_empty")]
    extensions: gallery::shelves::Memory,
    #[serde(default)]
    testing: test_results::Memory,
    #[serde(default, skip_serializing_if = "comment_threads::Memory::is_empty")]
    comments: comment_threads::Memory,
    #[serde(default, skip_serializing_if = "find_view::Memory::is_empty")]
    search: find_view::Memory,
    #[serde(default)]
    find: finder::Memory,
    #[serde(default)]
    outline: outline::Memory,
    #[serde(default)]
    changes: source_control::changes::Memory,
    #[serde(default, skip_serializing_if = "problems::Memory::is_empty")]
    problems: problems::Memory,
    #[serde(default)]
    refactor_by_type: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository_order: Option<source_control::repositories::Order>,
    #[serde(
        default,
        skip_serializing_if = "source_control::finding::Memory::is_empty"
    )]
    repositories: source_control::finding::Memory,
    #[serde(default)]
    output: output::Memory,
    #[serde(default, skip_serializing_if = "view_states::Memory::is_empty")]
    view_states: view_states::Memory,
    #[serde(default, skip_serializing_if = "view_states::Memory::is_empty")]
    notebook_views: view_states::Books,
    #[serde(default)]
    graph: source_control::graph::Memory,
    #[serde(default, skip_serializing_if = "WorkingSets::is_empty")]
    working_sets: WorkingSets,
    sidebar: bool,
    primary_width: f32,
    #[serde(default)]
    centered: centered::Mode,
    /// The command on the button that runs a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_run: Option<String>,
    #[serde(default)]
    zen: bool,
    /// The zoom of this window, when it differs from the setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zoom: Option<f64>,
    #[serde(default)]
    view_locations: view_locations::Snapshot,
    #[serde(default, skip_serializing_if = "arrangement::named::Memory::is_empty")]
    named_layout: arrangement::named::Memory,
    secondary_width: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    secondary_maximized: bool,
    /// The widths of the list of terminals, if they are not the usual ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal_list: Option<terminals::list::Widths>,
    panel_height: f32,
    #[serde(default)]
    panel_placement: panel_position::Placement,
    #[serde(default)]
    visible_panel: Option<Bottom>,
    wrap: bool,
}

// Filtering and failed file opens leave holes. Take each mapping once so
// duplicate, missing and out-of-range references cannot displace survivors.
fn remap_recent(order: &[usize], slots: &mut [Option<usize>]) -> Vec<usize> {
    order
        .iter()
        .filter_map(|&i| slots.get_mut(i)?.take())
        .collect()
}

pub(super) struct Store {
    path: PathBuf,
    // One checkpoint task and quit listener follow this window across moves.
    monitor: Arc<()>,
    writer: Mutex<Writer>,
}

struct Writer {
    lock: Option<crate::profile_lock::ProfileLock>,
    // A background checkpoint may be waiting when the user discards changes.
    // Never allow an earlier checkpoint to overwrite the final decision.
    finished: bool,
}

/// Windows without a folder that hold unsaved text. This removes the recovery
/// files of the others, unless a running window owns them.
pub(super) fn windows_with_drafts(known: &[String]) -> Result<Vec<String>> {
    let Some(dir) = crate::installed::without_folder()?
        .parent()
        .map(Path::to_owned)
    else {
        return Ok(vec![]);
    };
    if !dir.is_dir() {
        return Ok(vec![]);
    }
    let mut found = vec![];
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        let Some(id) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("empty-window-")?.strip_suffix(".session"))
            .map(str::to_owned)
        else {
            continue;
        };
        // An unreadable file may still hold text. Leave it alone.
        let Ok((store, snapshot)) = Store::open(&path) else {
            continue;
        };
        let drafts = snapshot
            .is_some_and(|snapshot| snapshot.panes.iter().flatten().any(Entry::is_unsaved))
            || !store.custom_drafts().is_ok_and(|drafts| drafts.is_empty())
            || store.has_notebooks();
        if drafts {
            found.push(id);
        } else if !known.contains(&id) {
            drop(store);
            fs::remove_dir_all(&path)?;
            trust::forget_window(&path)?;
        }
    }
    Ok(found)
}

impl Store {
    fn open(dir: &Path) -> Result<(Self, Option<Snapshot>)> {
        fs::create_dir_all(dir)?;
        let lock = crate::profile_lock::ProfileLock::acquire(
            dir.join("session.lock"),
            "Another window owns this folder's recovery file",
        )?;
        let path = dir.join("session.json");
        let previous = if path.try_exists()? {
            let file = File::open(&path)?;
            ensure!(file.metadata()?.len() <= LIMIT, "Session exceeds 256 MiB");
            Some(serde_json::from_slice(&fs::read(&path)?).context("Unreadable session file")?)
        } else {
            None
        };
        Ok((
            Self {
                path,
                monitor: Arc::new(()),
                writer: Mutex::new(Writer {
                    lock: Some(lock),
                    finished: false,
                }),
            },
            previous,
        ))
    }

    fn write(&self, snapshot: &Snapshot, last: bool) -> Result<()> {
        self.write_final(snapshot, last, &[])
    }

    fn write_final(&self, snapshot: &Snapshot, last: bool, discard: &[&Path]) -> Result<()> {
        let mut writer = self.writer.lock().expect("session write lock");
        if writer.finished {
            return Ok(());
        }
        crate::document::replace(self.stage(snapshot)?, &self.path)?;
        if !discard.is_empty() {
            self.write_custom(discard, None)?;
        }
        writer.finished = last;
        Ok(())
    }

    /// Another file of the session, before the last snapshot.
    pub(super) fn write_beside(&self, name: &str, value: &impl Serialize) -> Result<()> {
        let writer = self.writer.lock().expect("session write lock");
        if writer.finished {
            return Ok(());
        }
        crate::document::replace(self.stage(value)?, &self.path.with_file_name(name))?;
        Ok(())
    }

    pub(super) fn remove_beside(&self, name: &str) -> Result<()> {
        match fs::remove_file(self.path.with_file_name(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Read a file and remove it, so that nothing in it happens twice.
    pub(super) fn take_beside<T: serde::de::DeserializeOwned>(
        &self,
        name: &str,
    ) -> Result<Option<T>> {
        let path = self.path.with_file_name(name);
        if !path.try_exists()? {
            return Ok(None);
        }
        let size = fs::metadata(&path)?.len();
        let bytes = (size <= LIMIT).then(|| fs::read(&path)).transpose()?;
        self.remove_beside(name)?;
        let bytes = bytes.context("The file is too large")?;
        Ok(Some(serde_json::from_slice(&bytes)?))
    }

    fn stage(&self, snapshot: &impl Serialize) -> Result<tempfile::NamedTempFile> {
        let mut file = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        {
            let mut out = BufWriter::new(file.as_file_mut());
            serde_json::to_writer(&mut out, snapshot)?;
            out.flush()?;
        }
        ensure!(
            file.as_file().metadata()?.len() <= LIMIT,
            "Session exceeds 256 MiB"
        );
        file.as_file().sync_all()?;
        Ok(file)
    }
}

impl Store {
    /// The names and kinds of what has a draft in the recovery files.
    pub(super) fn backups(&self) -> Vec<(String, &'static str)> {
        let snapshot: Option<Snapshot> =
            (fs::read(&self.path).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let entries = snapshot.iter().flat_map(|all| all.panes.iter().flatten());
        let drafts = (entries.filter(|entry| entry.is_unsaved())).map(|entry| match &entry.path {
            Some(path) => (path.display().to_string(), "files"),
            None => ("Untitled".to_owned(), "untitled"),
        });
        let custom = self.custom_drafts().unwrap_or_default();
        let custom = custom
            .iter()
            .map(|d| (d.path.display().to_string(), "custom"));
        let books = self.kept_notebooks();
        let books = books.iter().map(|kept| match &kept.path {
            Some(path) => (path.display().to_string(), "notebook"),
            None => (kept.title(), "notebook"),
        });
        drafts.chain(custom).chain(books).collect()
    }
}

// Provider IDs can contain private data. Never put them in the workspace,
// tab history, or ordinary session snapshots. Reuse the exclusive session
// lock and commit each checkpoint before the provider retires its old copy.
impl Store {
    pub(super) fn custom_drafts(&self) -> Result<Vec<host::CustomDraft>> {
        let path = self.path.with_file_name("custom-backups.json");
        if !path.try_exists()? {
            return Ok(Vec::new());
        }
        let meta = fs::symlink_metadata(&path)?;
        ensure!(
            meta.is_file() && meta.len() <= 4 * 1024 * 1024,
            "Invalid custom editor recovery file"
        );
        let drafts: Vec<host::CustomDraft> = serde_json::from_slice(&fs::read(path)?)?;
        let mut paths = std::collections::HashSet::new();
        ensure!(
            drafts.len() <= 256
                && drafts.iter().all(|d| {
                    d.path.is_absolute()
                        && paths.insert(&d.path)
                        && !d.backup_id.is_empty()
                        && d.backup_id.len() <= 65536
                        && !d.view_type.is_empty()
                        && !d.extension.is_empty()
                }),
            "Invalid custom editor recovery entry"
        );
        Ok(drafts)
    }

    pub(super) fn update_custom(
        &self,
        remove: &[&Path],
        draft: Option<host::CustomDraft>,
    ) -> Result<()> {
        let writer = self.writer.lock().expect("session write lock");
        ensure!(!writer.finished, "Session already closed");
        self.write_custom(remove, draft)
    }

    // Never clear an opaque provider ID or a newer checkpoint in response
    // to a missing-file report from a previous restore.
    pub(super) fn remove_missing_custom(&self, draft: &host::CustomDraft) -> Result<bool> {
        let writer = self.writer.lock().expect("session write lock");
        ensure!(!writer.finished, "Session already closed");
        let mut drafts = self.custom_drafts()?;
        let Some(index) = drafts
            .iter()
            .position(|saved| saved.local && saved == draft)
        else {
            return Ok(false);
        };
        drafts.remove(index);
        self.persist_custom(&drafts)?;
        Ok(true)
    }

    fn write_custom(&self, remove: &[&Path], draft: Option<host::CustomDraft>) -> Result<()> {
        let mut drafts = self.custom_drafts()?;
        let before = drafts.len();
        drafts.retain(|d| !remove.contains(&d.path.as_path()));
        if let Some(new) = draft {
            for old in &drafts {
                ensure!(
                    old.path != new.path
                        || (old.extension == new.extension && old.view_type == new.view_type),
                    "Another custom editor owns a recovery copy"
                );
            }
            drafts.retain(|d| d.path != new.path);
            drafts.push(new);
        } else if before == drafts.len() {
            return Ok(());
        }
        self.persist_custom(&drafts)
    }

    fn persist_custom(&self, drafts: &[host::CustomDraft]) -> Result<()> {
        let bytes = serde_json::to_vec(drafts)?;
        ensure!(
            drafts.len() <= 256 && bytes.len() <= 4 * 1024 * 1024,
            "Custom editor recovery file is too large"
        );
        let mut file = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        crate::document::replace(file, &self.path.with_file_name("custom-backups.json"))?;
        Ok(())
    }
}

impl Entry {
    /// Whether the entry has text that is nowhere else.
    fn is_unsaved(&self) -> bool {
        self.draft.is_some() && self.merge.as_ref().is_none_or(|merge| merge.changed)
    }

    fn contents(&self) -> Result<(document::FileContents, bool)> {
        let disk = self
            .path
            .as_deref()
            .map(|path| document::read_as(path, None, self.fallback.unwrap_or_default()))
            .transpose();
        if let Some(draft) = &self.draft {
            let mut base =
                document::FileContents::from_disk(draft.original.to_string(), draft.encoding, None);
            if let Ok(Some(current)) = disk {
                if current.same_bytes(&base) {
                    return Ok((current, false));
                }
                base.stamp = current.stamp;
            }
            // A save can complete after the last checkpoint. Only treat it
            // as completed when the serialized draft matches the disk exactly.
            let format = draft.output_encoding.unwrap_or_else(|| base.format());
            if let Some(path) = &self.path
                && let Ok(current) =
                    document::read_as(path, Some(format.encoding), Default::default())
                && current.format() == format
                && current.original.as_ref()
                    == document::serialized(
                        &draft.text,
                        &base,
                        draft.crlf.unwrap_or(base.crlf),
                        format,
                    )
            {
                return Ok((current, false));
            }
            return Ok((base, self.path.is_some()));
        }
        Ok((disk?.unwrap_or_default(), false))
    }
}

impl Workbench {
    pub(super) fn webview_drafts(&self) -> Vec<WebviewDraft> {
        let live = self.tabs.iter().enumerate().filter_map(|(ix, tab)| {
            let Tab::Web(view) = tab else { return None };
            // The provisional panel can already talk to its serializer, but
            // only replace the old snapshot after deserialization succeeds.
            if view.restoring {
                return None;
            }
            Some(WebviewDraft {
                id: view.id.clone(),
                owner: view.serializer.clone()?,
                view_type: view.view_type.clone()?,
                title: view.title.clone(),
                column: self.groups.group_of(ix).unwrap_or_default(),
                active: self.active == ix,
                find: view.searchable,
                state: view.panel.state(),
            })
        });
        bounded_panels(live.chain(self.pending_webviews.iter().cloned()))
    }

    #[cfg(feature = "smoke")]
    pub(super) fn assert_recovery_draft(&self, path: &Path, draft: Option<&str>) {
        let snap = self.snapshot_session(false);
        let entries = snap
            .panes
            .iter()
            .flatten()
            .filter(|e| e.path.as_deref() == Some(path))
            .collect::<Vec<_>>();
        let views = self
            .tabs
            .iter()
            .filter(|tab| tab.path() == Some(path))
            .count();
        assert_eq!(entries.len(), views);
        assert!(entries[0].linked.is_none());
        assert!(
            entries[1..]
                .iter()
                .all(|e| e.linked.is_some() && e.draft.is_none())
        );
        assert_eq!(entries[0].draft.as_ref().map(|d| d.text.as_ref()), draft);
    }

    #[cfg(feature = "smoke")]
    pub(super) fn saved_session(&self) -> Value {
        serde_json::to_value(self.snapshot_session(false)).unwrap()
    }

    /// Close all editors and open them again like after a restart.
    #[cfg(feature = "smoke")]
    pub(super) fn restart_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let saved: Snapshot = serde_json::from_value(self.saved_session()).unwrap();
        while let Some(last) = self.tabs.len().checked_sub(1) {
            self.remove(last, w, cx);
        }
        self.restore_editors(saved.editors(), vec![], w, cx);
    }

    fn snapshot_session(&self, discard: bool) -> Snapshot {
        let mut slots = vec![None; self.tabs.len()];
        let mut models = vec![None; self.tabs.len()];
        // Unsaved files above the others come back beside them.
        let above = self.groups.above().map(|group| self.groups.indices(group));
        let unsaved = (above.into_iter().flatten())
            .filter(|&&ix| self.unsaved_document(ix))
            .collect::<Vec<_>>();
        let main = self.groups.main_plan();
        let (panes, recent_editors) = (main.groups.clone())
            .map(|group| {
                let mut next = 0;
                let own = self.groups.indices(group).iter();
                // A changed file of a list comes back in a tab.
                let listed = own.clone().filter_map(|&ix| self.groups.inner(ix));
                let listed = listed.filter(|&inner| {
                    let outer = &self.tabs[self.groups.outer(inner)];
                    matches!(outer, Tab::Changes(_)) && self.unsaved_inside(inner)
                });
                let listed = listed.collect::<Vec<_>>();
                let unsaved = unsaved.iter().filter(|_| group == main.focused);
                let pane = own
                    .chain(&listed)
                    .chain(unsaved.copied())
                    .enumerate()
                    .filter_map(|(slot, &ix)| {
                        // Its comparison comes back around a changed file.
                        let own = self.groups.text_tab(ix);
                        let inner = own != ix
                            && !discard
                            && matches!(self.tabs[ix], Tab::Diff(..))
                            && self.unsaved_inside(own);
                        let tab = self.tabs.get(if inner { own } else { ix })?;
                        // Only an explicitly saved search's path is persisted.
                        // Never store query text or matching source lines here.
                        // What is not saved in a notebook has files of its own.
                        let search = matches!(tab, Tab::Search(_));
                        if discard && tab.is_dirty_window() {
                            return None;
                        }
                        let path = match tab {
                            Tab::Search(page) => Some(page.path()?),
                            Tab::Twin(_) => self.tabs[self.own_index(ix)?].notebook_path(),
                            tab => tab.notebook_path(),
                        };
                        if let Some(path) = path {
                            if discard && is_kept_notebook(path) {
                                return None;
                            }
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(Entry {
                                path: Some(path.to_owned()),
                                search,
                                notebook: !search,
                                place: tab.last_place(),
                                selected: self.groups.selected(group) == Some(ix),
                                pinned: slot < self.groups.pinned_count(group),
                                preview: self.groups.preview(group) == Some(ix),
                                ..Default::default()
                            });
                        }
                        if let Some(entry) = self.saved_media(group, slot, ix) {
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(entry);
                        }
                        if let Tab::Changes(page) = tab {
                            if refactor::is_preview(page) {
                                return None;
                            }
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(Entry {
                                changes: Some(page.saved()),
                                selected: self.groups.selected(group) == Some(ix),
                                pinned: slot < self.groups.pinned_count(group),
                                ..Default::default()
                            });
                        }
                        if let Tab::Browser(page) = tab {
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(Entry {
                                browser: Some(page.saved()),
                                selected: self.groups.selected(group) == Some(ix),
                                pinned: slot < self.groups.pinned_count(group),
                                ..Default::default()
                            });
                        }
                        let compared = match self.tabs.get(ix)? {
                            Tab::Diff(diff, _) => diff.kept(),
                            _ => None,
                        };
                        if !inner && compared.is_some() {
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(Entry {
                                compared,
                                selected: self.groups.selected(group) == Some(ix),
                                pinned: slot < self.groups.pinned_count(group),
                                preview: self.groups.preview(group) == Some(ix),
                                ..Default::default()
                            });
                        }
                        if let Tab::Terminal(_) = tab {
                            let entry = self.saved_terminal(group, slot, ix)?;
                            slots[ix] = Some(next);
                            next += 1;
                            return Some(entry);
                        }
                        let shown = if inner { own } else { ix };
                        let model = self.model_index(shown).unwrap_or(shown);
                        let doc = self.tabs.get(model)?.doc()?;
                        if discard && doc.path.is_none() {
                            return None;
                        }
                        // The writable editor can live in a later pane. Save
                        // its model at the first view so links point backwards.
                        let linked = models[model];
                        models[model].get_or_insert((group, next));
                        let (selection, secondary) = match tab {
                            Tab::Linked(view) => (view.selection, view.secondary.clone()),
                            _ => (doc.selection, doc.secondary.clone()),
                        };
                        slots[ix] = Some(next);
                        next += 1;
                        let (detached, part) = self.detached_placement(ix).unzip();
                        let merge = self.kept_merge(doc);
                        let has_draft = doc.dirty() || merge.is_some();
                        Some(Entry {
                            search: false,
                            image: None,
                            notebook: false,
                            place: None,
                            media: None,
                            changes: None,
                            compared,
                            merge: merge.filter(|_| linked.is_none()),
                            browser: None,
                            terminal: None,
                            path: doc.path.clone(),
                            linked,
                            detached,
                            part,
                            fallback: linked
                                .is_none()
                                .then(|| doc.saved.format().fallback())
                                .filter(|e| *e != document::Encoding::Utf8),
                            saved_crlf: (linked.is_none() && !doc.saved.text.contains('\n'))
                                .then_some(doc.saved.crlf),
                            draft: (linked.is_none() && !discard && has_draft).then(|| Draft {
                                crlf: Some(doc.crlf),
                                original: doc.saved.original.clone(),
                                encoding: doc.saved.encoding,
                                output_encoding: doc.output_encoding,
                                text: doc.text.clone(),
                            }),
                            selected: self.groups.selected(group) == Some(ix),
                            pinned: slot < self.groups.pinned_count(group),
                            preview: self.groups.preview(group) == Some(ix),
                            half: self.saved_half(ix),
                            selection,
                            secondary,
                            mode: if linked.is_none() && !doc.guessed {
                                doc.mode.clone()
                            } else {
                                None
                            },
                        })
                    })
                    .collect::<Vec<_>>();
                let order = remap_recent(self.groups.recent_editors(group), &mut slots);
                (pane, order)
            })
            .unzip();
        let (view_states, notebook_views) = self.stored_views();
        Snapshot {
            webviews: self.webview_drafts(),
            panes,
            recent_editors,
            recent_groups: main.recent,
            empty_groups: main.empty,
            locked_groups: main.locked,
            windows: self.saved_windows(),
            maximized: main.maximized,
            focused: main.focused,
            split: main.layout.root().1,
            layout: Some(main.layout),
            stacked: main.stacked,
            closed_editors: self.closed_editors.snapshot(),
            recent_files: self.quick.opened.files(),
            suggestions: self.completion.memory.clone(),
            function_breakpoints: self.debug.functions.clone(),
            data_breakpoints: self.debug.persisted_data(),
            exception_settings: self.debug.exception_settings.clone(),
            launch: self.debug.launch.clone(),
            watches: self
                .debug
                .watches
                .iter()
                .map(|watch| watch.name.clone())
                .collect(),
            explorer: Some(self.workspace.memory()),
            sections: self.sections.memory(),
            extensions: self.shelves_memory(),
            testing: self.results.memory.clone(),
            comments: self.comments.memory.clone(),
            search: self.search_memory(),
            find: self.saved_find(),
            outline: self.outline.memory,
            changes: self.changes.memory(),
            problems: self.problem_memory(),
            repository_order: self.repositories.order,
            repositories: self.repositories.finding.memory.clone(),
            output: self.output_memory(),
            view_states,
            notebook_views,
            last_run: self.last_run().map(str::to_owned),
            graph: self.graph.memory.clone(),
            working_sets: self.working_sets.clone(),
            sidebar: (self.zen.before).map_or(self.usual_parts().sidebar, |s| s.sidebar),
            secondary_maximized: self.secondary.before.is_some(),
            primary_width: self.sidebar_width,
            centered: centered::Mode {
                enabled: self
                    .zen
                    .before
                    .map_or(self.centered.enabled, |s| s.centered),
                ..self.centered
            },
            zen: self.zen_option("restore"),
            zoom: self.frame.own_zoom(),
            view_locations: self.snapshot_views(),
            named_layout: self.layout_memory(),
            secondary_width: self.secondary.width,
            terminal_list: self.terminal_list_widths(),
            panel_height: self.bottom_height,
            panel_placement: self.panel_placement,
            visible_panel: self
                .zen
                .before
                .map_or(self.usual_parts().bottom, |before| before.bottom)
                .then_some(self.bottom)
                .and_then(|panel| match panel {
                    // Runs aren't kept, so that it would be empty.
                    Bottom::TestResults => None,
                    // `view_locations` knows whether these were open.
                    Bottom::Views => None,
                    Bottom::RefactorPreview => {
                        let before = self.refactor.panel_before();
                        before.filter(|panel| *panel != Bottom::Views)
                    }
                    _ => Some(panel),
                }),
            refactor_by_type: self.refactor.by_type,
            wrap: self.wrap,
        }
    }

    fn restore_document(
        &mut self,
        entry: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, bool)> {
        if let Some(path) = &entry.path
            && (!path.is_absolute() || self.index(path).is_some())
        {
            return None;
        }
        let (mut base, conflict) = entry.contents().ok()?;
        if entry.path.is_none() {
            self.untitled += 1;
        }
        if !base.text.contains('\n') {
            base.crlf = entry.saved_crlf.unwrap_or_else(|| {
                self.settings.default_crlf(
                    entry.path.as_deref(),
                    entry
                        .path
                        .as_deref()
                        .map(document::language)
                        .unwrap_or("plaintext"),
                )
            });
        }
        let mut initial = base.clone();
        if let Some(draft) = &entry.draft {
            initial.text = draft.text.clone();
        }
        let ix = self.add_doc(entry.path.clone(), initial, w, cx);
        let doc = self.tabs[ix].doc_mut().unwrap();
        doc.crlf = entry
            .draft
            .as_ref()
            .and_then(|draft| draft.crlf)
            .unwrap_or(base.crlf);
        doc.output_encoding = entry
            .draft
            .as_ref()
            .and_then(|draft| draft.output_encoding)
            .filter(|format| *format != base.format());
        doc.saved = base;
        doc.disk_warning = conflict;
        if let Some(mode) = &entry.mode {
            doc.mode = Some(mode.clone());
            let grammar = doc.highlighter().to_owned();
            (doc.editor).update(cx, |s, cx| s.set_highlighter(grammar, cx));
            doc.configure_editor(&self.settings, None, cx);
        }
        super::multi_cursor::set(&doc.editor, entry.selection, &entry.secondary, cx);
        doc.capture_selections(cx);
        Some((ix, conflict))
    }

    fn restore_session(&mut self, state: Snapshot, w: &mut Window, cx: &mut Context<Self>) {
        let mut editors = state.editors();
        if self.settings.get("workbench.editor.restoreEditors", "") == false {
            editors = editors.unsaved();
        } else {
            self.pending_webviews = bounded_panels(state.webviews.into_iter());
            self.view_states.stored = Some((state.view_states, state.notebook_views));
        }
        self.wrap = state.wrap;
        self.debug.restore_watches(state.watches);
        self.debug.restore_functions(state.function_breakpoints);
        self.debug.restore_data(state.data_breakpoints);
        self.debug.exception_settings = state.exception_settings;
        self.debug.launch = state.launch;
        self.closed_editors = state.closed_editors;
        self.quick.opened.recall(state.recent_files);
        self.completion.memory = state.suggestions;
        if let Some(memory) = state.explorer {
            let key = "explorer.expandSingleFolderWorkspaces";
            let open_only = self.settings.get(key, "") != false;
            self.workspace.recall(memory, open_only);
        }
        self.sections.recall(state.sections);
        self.recall_shelves(state.extensions, w, cx);
        self.coverage.order = state.testing.coverage_order;
        self.results.memory = state.testing;
        self.set_test_filter(&self.results.memory.filter.clone(), w, cx);
        self.recall_comments(state.comments, w, cx);
        self.recall_search(state.search);
        self.finders.restore(state.find);
        self.outline.memory = state.outline;
        self.changes.recall(state.changes);
        self.repositories.order = state.repository_order;
        self.recall_repositories(state.repositories, cx);
        self.graph.memory = state.graph;
        self.working_sets = state.working_sets;
        self.fill_message(w, cx);
        self.recall_problems(state.problems, w, cx);
        self.refactor.by_type = state.refactor_by_type;
        self.recall_output(state.output, w, cx);
        self.sidebar_visible = state.sidebar;
        self.centered = state.centered;
        self.set_last_run(state.last_run);
        self.frame.restore_zoom(state.zoom);
        self.sidebar_width = state.primary_width.clamp(120., 1200.);
        self.secondary.width = state.secondary_width.clamp(160., 1200.);
        self.secondary.first = (state.secondary_maximized)
            .then_some(maximized::First::MAXIMIZED)
            .or(self.secondary.first.take());
        self.restore_terminal_list(state.terminal_list);
        self.restore_views(state.view_locations);
        self.bottom_height = state.panel_height.clamp(panel_position::MIN_HEIGHT, 8192.);
        // Opening the editors below would bring them in front of the panel.
        let mut placement = state.panel_placement.validated();
        let maximized = std::mem::take(&mut placement.maximized);
        self.panel_placement = placement;
        if let Some(panel) = state.visible_panel {
            // Restore the surface without running the command that opens it,
            // which could start another shell.
            self.bottom = panel;
            let hides = match self.terminal_setting("hideOnStartup").as_str() {
                Some("whenEmpty") => !self.has_earlier_shells(),
                hides => hides == Some("always"),
            };
            self.bottom_visible = panel != Bottom::Terminal || !hides;
        }
        // Another folder may have moved some of these since.
        self.rearrange_views(w, cx);
        self.restore_editors(editors, vec![], w, cx);
        if self.settings.get("workbench.editor.restoreEditors", "") != false {
            self.restore_windows(state.windows, w, cx);
        }
        self.panel_placement.maximized = maximized;
        if self.panel_maximized() {
            self.focus_editor(w, cx);
        }
        self.recall_layout(state.named_layout, w, cx);
    }

    /// Tabs that stayed open and are in no group yet take their place too.
    fn restore_editors(
        &mut self,
        state: Editors,
        kept: Vec<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Older snapshots stored one divider. Build the full grid first so
        // files reopen in their original columns, including after empty ones.
        let count = state.panes.len();
        let layout = state
            .layout
            .filter(|l| l.count() == count)
            .unwrap_or_else(|| {
                let mut layout = groups::Layout::Leaf;
                for i in 1..count {
                    layout.divide(i - 1, state.stacked);
                }
                layout.resize(1, state.split);
                layout
            });
        self.groups.apply_layout(layout, state.stacked);
        self.recall_views();
        let (mut known, others): (Vec<_>, Vec<_>) = kept.into_iter().partition(|&ix| {
            let path = self.tabs[ix].path();
            path.is_some()
                && state
                    .panes
                    .iter()
                    .flatten()
                    .any(|e| e.path.as_deref() == path)
        });
        let mut group_ids = vec![None; count];
        let mut models = BTreeMap::<(usize, usize), usize>::new();
        let mut panes = Vec::with_capacity(count);
        let mut conflicts = 0;
        let mut recovered = 0;
        for (group, pane) in state.panes.into_iter().enumerate() {
            let mut tabs = vec![None; pane.len()];
            let mut linked = std::collections::HashSet::new();
            let mut selected = None;
            for (slot, entry) in pane.into_iter().enumerate() {
                let here = known.iter().position(|&ix| {
                    entry.linked.is_none() && self.tabs[ix].path() == entry.path.as_deref()
                });
                let mut inside = None;
                let (ix, model) = if let Some(here) = here {
                    let ix = known.remove(here);
                    models.insert((group, slot), ix);
                    (ix, ix)
                } else if let Some(page) = entry.browser {
                    let Some(ix) = self.restore_browser(page, w, cx) else {
                        continue;
                    };
                    (ix, ix)
                } else if let Some(changes) = entry.changes {
                    let ix = self.restore_multi_diff(changes, cx);
                    (ix, ix)
                } else if let Some(kept) = entry.compared.clone()
                    && let Some(ix) = self.add_kept(kept)
                {
                    // A text that is not saved is in its comparison again.
                    let draft = entry.draft.as_ref();
                    let own = draft.and_then(|_| self.restore_document(&entry, w, cx));
                    if let Some((own, conflict)) = own {
                        recovered += 1;
                        conflicts += usize::from(conflict);
                        models.insert((group, slot), own);
                        inside = Some(own);
                    }
                    (ix, inside.unwrap_or(ix))
                } else if entry.compared.is_some() && entry.draft.is_none() {
                    continue;
                } else if entry.search {
                    let Some(path) = entry.path.as_deref() else {
                        continue;
                    };
                    if entry.draft.is_some()
                        || entry.linked.is_some()
                        || workspace::canonicalize(path).as_deref().ok() != Some(path)
                    {
                        continue;
                    }
                    let Ok(ix) = self.add_search_file(path, w, cx) else {
                        continue;
                    };
                    (ix, ix)
                } else if let Some(shell) = entry.terminal {
                    let Some(ix) = self.recall_terminal_editor(shell) else {
                        continue;
                    };
                    (ix, ix)
                } else if entry.image.is_some() {
                    let Some(ix) = self.recall_media(&entry, w, cx) else {
                        continue;
                    };
                    (ix, ix)
                } else if let Some(path) = entry.path.as_deref()
                    && entry.notebook
                    && let Some(page) = self.page_of_draft(path).or_else(|| {
                        let restores = self.can_restore_notebook(path);
                        restores.then(|| path.to_owned())
                    })
                {
                    let why = unopened::Why::Notebook(None);
                    let ix = self.add_unopened(page, why, w, cx);
                    self.keep_place(ix, entry.place);
                    (ix, ix)
                } else if let Some(path) = entry.path.as_deref()
                    && entry.notebook
                    && let Some(ix) = self.add_waiting_page(path)
                {
                    self.keep_place(ix, entry.place);
                    (ix, ix)
                } else if entry.path.as_deref().is_some_and(is_kept_notebook) {
                    // Without its extension, nothing can show it.
                    continue;
                } else if let Some(source) = entry.linked {
                    // Refer to saved slots, not compacted pane or tab indices.
                    // A missing file leaves a hole for all of its views.
                    let Some(&owner) = models.get(&source) else {
                        continue;
                    };
                    // A joined group can contain a local view and the
                    // placeholder for the same file in a separate window.
                    let detached = entry.detached.is_some()
                        && self.tabs[owner].doc().is_some_and(|doc| !doc.disk_warning);
                    if entry.draft.is_some()
                        || self.tabs[owner].path() != entry.path.as_deref()
                        || (!detached && linked.contains(&owner))
                    {
                        continue;
                    }
                    let ix = self.add_linked_view(owner, w, cx);
                    let Tab::Linked(view) = &mut self.tabs[ix] else {
                        unreachable!()
                    };
                    super::multi_cursor::set(&view.editor, entry.selection, &entry.secondary, cx);
                    (view.selection, view.secondary) = document::selections(view.editor.read(cx));
                    (ix, owner)
                } else {
                    let Some((ix, conflict)) = self.restore_document(&entry, w, cx) else {
                        continue;
                    };
                    recovered += usize::from(entry.is_unsaved());
                    conflicts += usize::from(conflict);
                    models.insert((group, slot), ix);
                    if let Some(kept) = entry.merge.clone() {
                        self.await_merge(ix, kept);
                    }
                    (ix, ix)
                };
                if let Some(half) = &entry.half {
                    self.restore_half(ix, half, w, cx);
                }
                if !entry.search
                    && self.tabs[model].doc().is_some_and(|doc| !doc.disk_warning)
                    && let Some(placement) = entry.detached
                {
                    self.detached.restoring.push(detached::Saved {
                        tab: self.tabs[ix].tab_id(),
                        placement,
                        part: entry.part.unwrap_or_default(),
                    });
                } else {
                    linked.insert(model);
                }
                self.groups.restore_tab(group, ix);
                if let Some(own) = inside {
                    self.groups.restore_inside(own, ix);
                }
                if entry.pinned {
                    self.groups.set_pinned(ix, true);
                } else if entry.preview
                    && !self.tabs[model].dirty()
                    && self.settings.at(
                        self.tabs[model].path(),
                        "workbench.editor.enablePreview",
                        "",
                    ) != false
                {
                    self.groups.preview_tab(ix);
                }
                tabs[slot] = Some(ix);
                if entry.selected {
                    selected = Some(ix);
                }
            }
            if group == state.focused.min(count - 1) {
                for &ix in &others {
                    self.groups.restore_tab(group, ix);
                    tabs.push(Some(ix));
                }
            }
            let first = tabs.iter().copied().flatten().next();
            if first.is_none() && !state.empty_groups.contains(&group) {
                continue;
            }
            let order = state
                .recent_editors
                .get(group)
                .map(|order| remap_recent(order, &mut tabs))
                .unwrap_or_default();
            group_ids[group] = Some(panes.len());
            panes.push((selected.or_else(|| order.first().copied()).or(first), order));
        }
        // Prune panes which only held transient tabs or missing files.
        // Explicitly empty layout slots survive even in a blank workspace.
        for (group, id) in group_ids.iter().enumerate().rev() {
            if id.is_none() {
                self.groups.close_empty(group);
            }
        }
        for ix in panes.iter().filter_map(|(selected, _)| *selected) {
            self.groups.sync(self.tabs.len(), ix);
        }
        for &group in &state.locked_groups {
            if let Some(group) = group_ids.get(group).copied().flatten() {
                self.groups.set_locked(group, true);
            }
        }
        let focused = group_ids.get(state.focused).copied().flatten();
        let recent_groups = remap_recent(&state.recent_groups, &mut group_ids);
        if let Some(group) = focused
            .or_else(|| recent_groups.first().copied())
            .or_else(|| panes.iter().position(|(selected, _)| selected.is_some()))
        {
            if let Some(ix) = panes[group].0 {
                self.activate(ix, w, cx);
            } else {
                self.focus_group_at(group, w, cx);
            }
        }
        // Activating each saved selection updates recency. Replay the real
        // visit order only after keyboard focus has been restored.
        for (group, (_, order)) in panes.into_iter().enumerate() {
            if !order.is_empty() {
                self.groups.restore_recent_editors(group, &order);
            }
        }
        if !recent_groups.is_empty() {
            self.groups.restore_recent_groups(&recent_groups);
        }
        self.groups
            .set_maximized(state.maximized && self.groups.grid_len() == count);
        if !self.detached.restoring.is_empty() {
            self.restore_detached(w, cx);
        }
        if conflicts > 0 {
            self.message("warn", format!("Recovered {conflicts} drafts with changed or missing files. Use Save As to keep both versions."), cx);
        } else if recovered > 0 {
            self.message(
                "info",
                if recovered == 1 {
                    "Restored 1 unsaved editor.".into()
                } else {
                    format!("Restored {recovered} unsaved editors.")
                },
                cx,
            );
        }
    }

    pub(super) fn start_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (store, previous) = match self
            .workspace
            .project
            .session()
            .and_then(|dir| Store::open(&dir))
        {
            Ok(pair) => pair,
            Err(e) => {
                self.message("warn", format!("Session recovery disabled. {e:#}"), cx);
                self.recall_shells(None, w, cx);
                self.place_shells();
                return;
            }
        };
        self.start_secondary(previous.is_some());
        self.recall_shells(Some(&store), w, cx);
        store.drop_unfinished_notebooks();
        self.find_drafts(&store);
        if let Some(previous) = previous {
            let zen = previous.zen && self.settings.get("zenMode.restore", "") != false;
            self.restore_session(previous, w, cx);
            if zen {
                self.set_zen(true, w, cx);
            }
        }
        self.recall_drafts(w, cx);
        self.place_shells();
        self.attach_session(store, cx);
    }

    fn attach_session(&mut self, mut store: Store, cx: &mut Context<Self>) {
        if let Some(current) = &self.session {
            store.monitor = current.monitor.clone();
            self.session = Some(Arc::new(store));
            return;
        }
        let monitor = store.monitor.clone();
        self.session = Some(Arc::new(store));
        let attached = move |app: &Self| {
            app.session
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(&s.monitor, &monitor))
        };
        let quitting = attached.clone();
        cx.on_app_quit(move |this, cx| {
            this.drop_ready_updates();
            if quitting(this) {
                this.remember_shells(&Next::Close, true, cx);
                if let Err(e) = this.finish_session(false) {
                    eprintln!("Could not save session: {e:#}");
                }
            }
            async {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut previous = None;
            let mut last = std::sync::Weak::new();
            let mut reported = false;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                let Ok(Some((target, snapshot))) = this.update(cx, |app, _| {
                    if !attached(app) {
                        return None;
                    }
                    app.check_drafts();
                    Some((app.session.clone()?, app.snapshot_session(false)))
                }) else {
                    break;
                };
                let current = Arc::downgrade(&target);
                if !last.ptr_eq(&current) {
                    last = current;
                    previous = None;
                    reported = false;
                }
                if previous.as_ref() == Some(&snapshot) {
                    continue;
                }
                let (snapshot, result) = cx
                    .background_spawn(async move {
                        let result = target.write(&snapshot, false);
                        (snapshot, result)
                    })
                    .await;
                match result {
                    Ok(()) => {
                        previous = Some(snapshot);
                        reported = false;
                    }
                    Err(e) if !reported => {
                        let _ = this.update(cx, |app, cx| {
                            if app
                                .session
                                .as_ref()
                                .is_some_and(|s| last.ptr_eq(&Arc::downgrade(s)))
                            {
                                app.message(
                                    "error",
                                    format!("Cannot back up unsaved changes. {e}"),
                                    cx,
                                );
                            }
                        });
                        reported = true;
                    }
                    Err(_) => {}
                }
            }
        })
        .detach();
    }

    pub(super) fn finish_session(&self, discard: bool) -> Result<()> {
        self.finish_session_with_focus(discard, self.detached.focused())
    }

    /// `focused` is the editor window that had the keyboard.
    pub(super) fn finish_session_with_focus(
        &self,
        discard: bool,
        focused: Option<u64>,
    ) -> Result<()> {
        if let Err(error) = self.keep_layout() {
            eprintln!("Could not save the layout: {error:#}");
        }
        if let Some(store) = &self.session {
            let paths: Vec<_> = self
                .tabs
                .iter()
                .filter_map(Tab::binary)
                .filter(|editor| discard && editor.dirty)
                .map(|editor| editor.path.as_path())
                .collect();
            let mut snapshot = self.snapshot_session(discard);
            for entry in snapshot.panes.iter_mut().flatten() {
                if let (Some(place), Some(part)) = (&mut entry.detached, &entry.part) {
                    place.focused = focused == Some(part.window);
                }
            }
            self.store_shells(store);
            store.write_final(&snapshot, true, &paths)?;
            self.drop_drafts(discard);
            if discard {
                self.drop_dirty_windows();
            }
            if !paths.is_empty() {
                for (ix, tab) in self.tabs.iter().enumerate() {
                    if tab.binary().is_some_and(|editor| editor.dirty)
                        && self.own_index(ix) == Some(ix)
                    {
                        self.binary_action(ix, "discard", false);
                    }
                }
            }
        }
        Ok(())
    }

    fn unsaved_document(&self, ix: usize) -> bool {
        self.has_own_changes(ix) && self.tabs[self.groups.text_tab(ix)].doc().is_some()
    }

    fn dirty_models(&self) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(|tab| tab.followed().is_none() && tab.dirty())
    }

    fn can_keep_drafts(&self) -> bool {
        self.session.is_some()
            && self.dirty_models().all(|tab| {
                tab.doc().is_some()
                    || tab.is_kept()
                    || self.takes_draft(tab)
                    || tab.binary().is_some_and(|editor| editor.backed_up)
            })
    }

    pub(super) fn should_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.debug_exit_question().is_some()
            || self.confirms(&Next::Close, w, cx)
            || self.asks_to_save_workspace(&Next::Close, w, cx)
            || self.leaves_untitled(&Next::Close, w, cx)
        {
            self.leave(Next::Close, w, cx);
            return false;
        }
        self.ready_to_leave(&Next::Close, w, cx)
    }

    /// Whether the window may go right now. Otherwise this asks what to do with
    /// unsaved text, and goes on by itself after the answer.
    pub(super) fn ready_to_leave(
        &mut self,
        next: &Next,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.saves_before_leaving(next, w, cx) || self.asks_about_terminals(next, w, cx) {
            return false;
        }
        if !self.prepare_detached_quit(w, cx) {
            windows::stay(cx);
            return false;
        }
        if !matches!(next, Next::Close) && self.cli_wait.is_some() {
            self.message(
                "info",
                "A command waits for this window. Close it instead.",
                cx,
            );
            return false;
        }
        if self
            .tabs
            .iter()
            .any(|tab| matches!(tab, Tab::Virtual(doc) if doc.saving()))
        {
            self.message(
                "info",
                "Wait for provider saves to finish before closing the window.",
                cx,
            );
            windows::stay(cx);
            return false;
        }
        self.sync_window(w, cx);
        self.remember_shells(next, windows::ends(w, cx), cx);
        let (possible, silent) = self.keeps_drafts(next, w, cx);
        if possible && self.waits_for_drafts(next, silent, w, cx) {
            return false;
        }
        let can_keep = possible && self.can_keep_drafts();
        if self.dirty_models().next().is_none() || (can_keep && silent) {
            if let Err(e) = self.finish_session(false) {
                self.message("error", format!("Cannot save window state. {e}"), cx);
                windows::stay(cx);
                return false;
            }
            self.finish_cli_wait();
            return true;
        }
        crate::workbench::front::bring(w, cx);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        {
            self.routes.closing = true;
        }
        let detached = self.detached_quit_token();
        // Opening the owner's modal can deactivate the detached window.
        let focused = self.detached.focused();
        let folder = !self.workspace.project.is_empty();
        let ask = if can_keep {
            w.ask(
                PromptLevel::Warning,
                "Keep unsaved changes for the next session?",
                Some(if folder {
                    "Reopen this folder with the same extensions to recover your edits. Files on disk will stay unchanged."
                } else {
                    "This window opens again at the next start, with your edits. Files on disk will stay unchanged."
                }),
                &[
                    match next {
                        Next::Close => "Keep and Close",
                        _ => "Keep and Continue",
                    },
                    "Cancel",
                    "Discard Changes",
                ],
                cx,
            )
        } else {
            w.ask(
                PromptLevel::Warning,
                match next {
                    Next::Close => "Close this window and discard unsaved changes?",
                    Next::Open { .. } => "Leave this window's editors and discard unsaved changes?",
                    Next::Reload { .. } => "Reload this window and discard unsaved changes?",
                },
                Some("Cancel to return and save your files."),
                &["Cancel", "Discard Changes"],
                cx,
            )
        };
        let next = next.clone();
        cx.spawn_in(w, async move |this, cx| {
            let answer = ask.await;
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            let _ = this.update(cx, |app, _| app.routes.closing = false);
            let left = this.update_here(cx, |app, w, cx| {
                let Ok(answer) = answer else { return false };
                let discard = answer == if can_keep { 2 } else { 1 };
                if !(discard || (can_keep && answer == 0))
                    || app.detached_quit_token() != detached
                    || !app.prepare_detached_quit(w, cx)
                    || app.detached_quit_token() != detached
                    || (!discard && !app.can_keep_drafts())
                {
                    return false;
                }
                app.sync_window(w, cx);
                app.remember_shells(&next, windows::ends(w, cx), cx);
                match app.finish_session_with_focus(discard, focused) {
                    Ok(()) => {
                        if discard {
                            app.forget_drafts(w, cx);
                            if let Some(saved) = &mut app.saved_as {
                                saved.discard = true;
                            }
                        }
                        app.finish_cli_wait();
                        app.go(next, w, cx);
                        true
                    }
                    Err(e) => {
                        app.message("error", format!("Could not save the session. {e}"), cx);
                        false
                    }
                }
            });
            if !left.unwrap_or(false) {
                let _ = cx.update(|_, cx| windows::stay(cx));
            }
        })
        .detach();
        false
    }

    pub(super) fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave(Next::Close, w, cx);
    }

    /// Show another project in this window, with the editors it has now.
    pub(super) fn move_to(
        &mut self,
        project: workspace::Project,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saved_as = None;
        let movable = self.can_keep_drafts()
            && (self.dirty_models()).all(|tab| tab.doc().is_some() || tab.is_drafted())
            && self.cli_wait.is_none();
        match self.prepare_session_move(&project, false) {
            Ok(next) if movable && self.prepare_detached_quit(w, cx) => {
                self.apply_session_move(next, cx);
                self.finish_cli_wait();
                // The same work goes on, and so do its shells.
                self.keep_shells_here();
                self.go(Next::open(project), w, cx);
            }
            _ => self.leave_now(Next::open(project), w, cx),
        }
    }
}

#[cfg(feature = "smoke")]
pub(super) fn exercise_restore(w: &mut Window, cx: &mut gpui::App) {
    let project = tempfile::tempdir().unwrap();
    let root = workspace::canonicalize(project.path())
        .unwrap()
        .join("session-test");
    fs::create_dir(&root).unwrap();
    let zen_test = std::env::var_os("CODE_GPUI_ZEN_PROBE").is_some();
    let panel_test = std::env::var_os("CODE_GPUI_PANEL_POSITION_PROBE").is_some();
    if zen_test {
        fs::create_dir(root.join(".vscode")).unwrap();
        fs::write(
            root.join(".vscode/settings.json"),
            r#"{"zenMode.fullScreen":false}"#,
        )
        .unwrap();
    }
    let closed = root.join("closed.txt");
    fs::write(&closed, "restore from disk").unwrap();
    let file = root.join("session.txt");
    fs::write(&file, "before\r\n").unwrap();
    let launch = || Launch {
        project: crate::workspace::Project::single(root.clone()),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    };
    // No open documents, and an outer row containing a single column split.
    let empty = cx.new(|cx| Workbench::new(launch(), w, cx));
    empty.update(cx, |app, _| {
        let mut columns = groups::Layout::Leaf;
        columns.divide(0, false);
        app.groups.apply_layout(columns, true);
        app.finish_session(false).unwrap();
        app.session.take();
    });
    drop(empty);
    let first = cx.new(|cx| Workbench::new(launch(), w, cx));
    first.update(cx, |app, cx| {
        assert!(app.tabs.is_empty() && app.groups.root_stacked());
        assert!(!app.groups.layout.root().0);
        assert_eq!(app.groups.reserved_empty_groups(), [0, 1]);
        app.groups.merge();
        assert!(app.open_file(&closed, Some(Pos::default()), w, cx));
        app.close(app.active, w, cx);
        assert!(app.open_file(&file, None, w, cx));
        for id in [
            "workbench.action.newGroupBelow",
            "workbench.action.newGroupRight",
        ] {
            app.move_editor_command(id, &Value::Null, w, cx);
            app.new_file(w, cx);
        }
        app.groups.layout.resize(2, 0.42);
        app.sidebar_width = 290.;
        app.centered.enabled = true;
        app.centered.state = centered::Widths {
            left: 120.,
            editor: 660.,
            right: 220.,
        }
        .remember();
        app.groups.layout.resize(1, 0.6);
        let mut layout = app.groups.layout.clone();
        layout.divide(2, true);
        app.groups.apply_layout(layout, true);
        app.debug.restore_watches(vec!["count".into()]);
        app.debug
            .exception_settings
            .push(host::debug::ExceptionSetting {
                debug_type: "inline".into(),
                filter: "raised".into(),
                enabled: false,
                condition: Some("TypeError".into()),
                mode: None,
            });
        app.debug.functions.push(host::debug::FunctionBreakpoint {
            id: "saved".into(),
            function_name: "print".into(),
            enabled: true,
            verified: Some(true),
            hit_condition: Some("2".into()),
            ..Default::default()
        });
        app.pin_tab(1, true, cx);
        for (ix, text) in ["changed\n", "draft 😀", "third draft"]
            .into_iter()
            .enumerate()
        {
            let editor = app.tabs[ix].doc().unwrap().editor.clone();
            editor.update(cx, |s, cx| s.replace_all(text, w, cx));
            app.changed(ix, w, cx);
        }
        app.change_eol(0, false, w, cx);
        app.groups.set_maximized(true);
        if panel_test {
            app.position_panel(panel_position::LEFT, cx);
            app.resize_panel_by(32., w);
            app.bottom_height = 226.;
            app.layout_command(arrangement::MAXIMIZE, w, cx);
            assert!(app.bottom_visible && app.active_terminal().is_none());
        }
        if zen_test {
            assert_eq!(app.settings.get("zenMode.fullScreen", ""), false);
            app.set_zen(true, w, cx);
            assert!(app.snapshot_session(false).zen);
            assert!(app.snapshot_session(false).sidebar);
        }
        app.refactor.by_type = true;
        app.finish_session(false).unwrap();
        app.session.take();
    });
    drop(first);
    fs::write(&file, "external").unwrap();
    let recent = root.join("recent.txt");
    let missing = root.join("missing.txt");
    let second = cx.new(|cx| Workbench::new(launch(), w, cx));
    second.update(cx, |app, cx| {
        assert!(app.refactor.by_type);
        if panel_test {
            assert_eq!(app.panel_position(), panel_position::Position::Left);
            assert!(app.panel_maximized());
            app.layout_command(arrangement::MAXIMIZE, w, cx);
            assert_eq!(app.panel_layout(w).panel[0], 382.);
            assert_eq!(app.bottom_height, 226.);
            assert!(app.bottom_visible && app.active_terminal().is_none());
            assert_eq!(app.bottom, Bottom::Terminal);
            let key = "terminal.integrated.hideOnStartup";
            app.set_preference(true, key, json!("whenEmpty"), cx);
        }
        if zen_test {
            assert!(app.zen_active() && !app.sidebar_visible);
            app.set_preference(true, "zenMode.restore", json!(false), cx);
            assert!(!app.snapshot_session(false).zen);
            app.set_zen(false, w, cx);
            assert!(app.sidebar_visible && app.centered.enabled);
        }
        assert!(app.groups.maximized());
        assert_eq!(app.groups.reserved_empty_groups(), [3]);
        assert!(app.groups.close_empty(3));
        assert!(!app.groups.maximized());
        assert!(app.groups.len() == 3 && app.active == 2);
        assert_eq!(app.tabs[2].doc().unwrap().text.as_ref(), "third draft");
        let groups::Layout::Split { children, .. } = &app.groups.layout else {
            panic!("missing layout")
        };
        assert_eq!(children[1].root(), (false, 0.42));
        assert_eq!(app.sidebar_width, 290.);
        assert!(app.centered.enabled);
        assert_eq!(app.centered.state.layout(1000., 190., false).right, 220.);
        assert!(app.centered_widths(1000.).is_none());
        assert_eq!(app.groups.layout.root(), (true, 0.6));
        assert_eq!(app.debug.watches[0].name, "count");
        assert_eq!(app.debug.exception_settings[0].debug_type, "inline");
        assert_eq!(
            app.debug.exception_settings[0].condition.as_deref(),
            Some("TypeError")
        );
        assert!(app.debug.exceptions.is_empty());
        assert_eq!(app.debug.functions[0].function_name, "print");
        assert_eq!(app.debug.functions[0].hit_condition.as_deref(), Some("2"));
        assert_eq!(app.debug.functions[0].verified, None);
        assert!(app.groups.is_pinned(1) && !app.groups.is_pinned(0));
        assert!(app.tabs.iter().all(Tab::dirty));
        assert_eq!(app.tabs[0].doc().unwrap().text.as_ref(), "changed\n");
        assert_eq!(app.tabs[1].doc().unwrap().text.as_ref(), "draft 😀");
        let restored = app.tabs[0].doc().unwrap();
        assert!(restored.disk_warning && restored.saved.crlf && !restored.crlf);
        assert!(app.save(0, None, w, cx).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "external");
        app.reopen_closed(w, cx);
        assert_eq!(app.active_path(), Some(closed.as_path()));

        // Discard drops the untitled drafts and all of pane 1. The selected
        // file will also disappear before the next window reads the session.
        app.groups.merge();
        for path in [&recent, &missing] {
            fs::write(path, "saved").unwrap();
            assert!(app.open_file(path, Some(Pos::default()), w, cx));
        }
        for path in [&file, &recent, &closed, &missing] {
            app.activate(app.index(path).unwrap(), w, cx);
        }
        assert!(app.groups.add_empty_after(0, true));
        app.focus_group_at(1, w, cx);
        app.new_file(w, cx);
        assert!(app.groups.add_empty_after(1, false));
        assert!(app.groups.add_empty_after(2, false));
        app.focus_group_at(0, w, cx);
        assert_eq!(app.groups.recent_groups(), [0, 3, 2, 1]);
        app.finish_session(true).unwrap();
        app.session.take();
    });
    drop(second);
    fs::remove_file(&missing).unwrap();
    let at = |character| Pos { line: 0, character };
    let left_selection = (at(5), at(2));
    let extra = (at(8), at(8));
    let right_selection = (at(10), at(10));
    let third = cx.new(|cx| Workbench::new(launch(), w, cx));
    third.update(cx, |app, cx| {
        if panel_test {
            assert_eq!(app.bottom, Bottom::Terminal);
            assert!(!app.bottom_visible);
        }
        assert_eq!(app.active_path(), Some(closed.as_path()));
        assert_eq!(app.groups.recent_groups(), [0, 2, 1]);
        assert_eq!(app.groups.reserved_empty_groups(), [1, 2]);
        assert_eq!(
            app.groups.recent_editors(0),
            [&closed, &recent, &file].map(|path| app.index(path).unwrap())
        );

        // The writable view will be in the later pane. The earlier one
        // retains its own reversed selection, extra cursor and pin.
        assert!(app.groups.close_empty(2));
        assert!(app.groups.close_empty(1));
        let left = app.index(&file).unwrap();
        app.activate(left, w, cx);
        let editor = app.tabs[left].editor().unwrap().clone();
        editor.update(cx, |s, cx| s.replace_all("shared draft\n", w, cx));
        app.changed(left, w, cx);
        super::multi_cursor::set(&editor, left_selection, &[extra], cx);
        app.tabs[left].doc_mut().unwrap().capture_selections(cx);
        app.group_command("split", w, cx);
        let right = app.active;
        assert_ne!(left, right);
        assert_eq!(app.model_index(left), Some(right));
        super::multi_cursor::set(&editor, right_selection, &[], cx);
        app.tabs[right].doc_mut().unwrap().capture_selections(cx);

        // Link the clean file that will be missing and a second shared
        // model without any path. A lost slot must not redirect either link.
        let clean = app.index(&recent).unwrap();
        let clean_copy = app.add_linked_view(clean, w, cx);
        app.groups.restore_tab(1, clean_copy);
        app.new_file(w, cx);
        let draft = app.active;
        app.tabs[draft]
            .editor()
            .unwrap()
            .update(cx, |s, cx| s.replace_all("shared untitled", w, cx));
        app.changed(draft, w, cx);
        let copy = app.add_linked_view(draft, w, cx);
        app.groups.restore_tab(0, copy);
        app.pin_tab(left, true, cx);
        app.pin_tab(draft, true, cx);
        app.activate(right, w, cx);
        assert!(app.can_keep_drafts());
        let saved = app.snapshot_session(false);
        assert_eq!(
            saved
                .panes
                .iter()
                .flatten()
                .filter(|e| e.draft.is_some())
                .count(),
            2
        );
        assert_eq!(
            saved.panes[1].iter().filter(|e| e.linked.is_some()).count(),
            3
        );
        let discarded = app.snapshot_session(true);
        assert!(
            discarded
                .panes
                .iter()
                .flatten()
                .all(|e| e.path.is_some() && e.draft.is_none())
        );
        app.finish_session(false).unwrap();
        app.session.take();
    });
    drop(third);
    fs::remove_file(&file).unwrap();
    fs::remove_file(&recent).unwrap();
    let fourth = cx.new(|cx| Workbench::new(launch(), w, cx));
    fourth.update(cx, |app, cx| {
        assert_eq!(app.groups.recent_groups(), [1, 0]);
        assert_eq!(app.tabs.len(), 5);
        assert!(app.index(&recent).is_none());
        let left = app.groups.selected(0).unwrap();
        let right = app.groups.selected(1).unwrap();
        assert_eq!(app.active, right);
        assert_eq!(app.model_index(left), Some(right));
        let doc = app.tabs[right].doc().unwrap();
        assert!(doc.disk_warning && doc.dirty());
        assert_eq!(doc.text.as_ref(), "shared draft\n");
        assert_eq!(
            document::selections(doc.editor.read(cx)),
            (right_selection, vec![])
        );
        let Tab::Linked(view) = &app.tabs[left] else {
            panic!("missing linked view")
        };
        assert_eq!(
            document::selections(view.editor.read(cx)),
            (left_selection, vec![extra])
        );
        let copy = app.groups.indices(0)[2];
        let draft = app.groups.indices(1)[0];
        let owner = app.model_index(draft).unwrap();
        assert_eq!(app.model_index(copy), Some(owner));
        assert_eq!(
            app.tabs[owner].doc().unwrap().text.as_ref(),
            "shared untitled"
        );
        assert_eq!(
            app.groups.recent_editors(0),
            [left, app.index(&closed).unwrap(), copy]
        );
        assert_eq!(app.groups.recent_editors(1), [right, draft]);
        assert!(app.groups.is_pinned(left) && !app.groups.is_pinned(right));
        assert!(app.groups.is_pinned(draft) && !app.groups.is_pinned(copy));
        assert_eq!(app.dirty_models().count(), 2);
        assert!(app.can_keep_drafts());

        // Save through the passive view. A second operation in the same
        // frame must see both tabs under the new path with clean state.
        let saved = root.join("recovered.txt");
        app.save(left, Some(saved.clone()), w, cx).unwrap();
        for ix in [left, right] {
            assert_eq!(app.tabs[ix].path(), Some(saved.as_path()));
            assert!(!app.tabs[ix].dirty());
        }
        app.exercise_rename(saved, "renamed.md", w, cx);
        let renamed = root.join("renamed.md");
        for ix in [left, right] {
            assert_eq!(app.tabs[ix].path(), Some(renamed.as_path()));
            assert_eq!(app.tabs[ix].title(), "renamed.md");
        }
        // Put the owner first in the tab list. Removing that one alone
        // would otherwise leave a promoted view of the deleted file.
        app.activate(left, w, cx);
        fs::remove_file(&renamed).unwrap();
        app.remap_entry(&renamed, None, w, cx);
        assert!(app.index(&renamed).is_none());
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.dirty_models().count(), 1);
        app.finish_session(true).unwrap();
    });
    println!(
        "Verified shared and independent drafts, split selections, pins, recent editors and external change protection."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_order_ignores_missing_duplicate_and_invalid_references() {
        let mut slots = [Some(4), None, Some(0), Some(2)];
        assert_eq!(
            remap_recent(&[1, usize::MAX, 3, 3, 4, 0, 0, 2], &mut slots),
            [2, 4, 0]
        );
    }

    fn draft(path: Option<PathBuf>) -> Entry {
        Entry {
            search: false,
            path,
            notebook: false,
            place: None,
            linked: None,
            detached: None,
            part: None,
            fallback: None,
            saved_crlf: None,
            draft: Some(Draft {
                crlf: Some(true),
                original: "\u{feff}a\r\n".into(),
                encoding: Default::default(),
                output_encoding: None,
                text: "b\n".into(),
            }),
            mode: None,
            selection: Default::default(),
            secondary: Vec::new(),
            selected: true,
            pinned: true,
            preview: false,
            browser: None,
            image: None,
            media: None,
            changes: None,
            compared: None,
            merge: None,
            half: None,
            terminal: None,
        }
    }

    #[test]
    fn a_file_beside_the_session_is_read_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, _) = Store::open(dir.path())?;
        assert_eq!(store.take_beside::<Vec<u8>>("more.json")?, None);
        store.write_beside("more.json", &vec![1, 2])?;
        assert_eq!(store.take_beside("more.json")?, Some(vec![1, 2]));
        assert_eq!(store.take_beside::<Vec<u8>>("more.json")?, None);
        // A broken one is gone after the first try as well.
        fs::write(dir.path().join("more.json"), "x")?;
        assert!(store.take_beside::<Vec<u8>>("more.json").is_err());
        store.remove_beside("more.json")?;
        // Nothing follows the last snapshot.
        store.write(&dirty_snapshot(), true)?;
        store.write_beside("more.json", &vec![3])?;
        assert_eq!(store.take_beside::<Vec<u8>>("more.json")?, None);
        Ok(())
    }

    #[test]
    fn a_shell_in_an_editor_keeps_its_place() {
        let mut entry = draft(None);
        let value = serde_json::to_value(&entry).unwrap();
        assert!(value.get("terminal").is_none());
        entry.terminal = Some(7);
        let value = serde_json::to_value(&entry).unwrap();
        assert!(serde_json::from_value::<Entry>(value).unwrap() == entry);
    }

    #[test]
    fn invalid_detached_geometry_leaves_the_draft_in_the_main_window() {
        let entry = draft(Some(PathBuf::from("/workspace/file.txt")));
        let mut value = serde_json::to_value(&entry).unwrap();
        for geometry in [
            json!(0),
            json!({"frame":[0,3]}),
            json!({"display":"x".repeat(80),"frame":[0,1,2,3],"focused":true}),
        ] {
            value["detached"] = geometry;
            let read: Entry = serde_json::from_value(value.clone()).unwrap();
            assert!(read == entry);
        }
    }

    #[test]
    fn a_session_knows_the_window_of_an_editor() {
        let mut entry = draft(None);
        entry.part = Some(detached::Part {
            window: 7,
            shown: true,
            compact: true,
        });
        let mut value = serde_json::to_value(&entry).unwrap();
        let read = |value: &Value| serde_json::from_value::<Entry>(value.clone()).unwrap();
        assert!(read(&value) == entry);
        value["part"] = json!({"window":7});
        assert_eq!(read(&value).part.unwrap().window, 7);
        // Earlier sessions have no such entry. A broken one is not a reason to
        // lose the text.
        entry.part = None;
        value["part"] = json!(["x"]);
        assert!(read(&value) == entry);
        value.as_object_mut().unwrap().remove("part");
        assert!(read(&value) == entry);
    }

    #[test]
    fn eol_drafts_check_the_disk_format_alongside_normalized_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lines.txt");
        let entry = draft(Some(path.clone()));
        fs::write(&path, "\u{feff}b\n").unwrap();
        let (saved, conflict) = entry.contents().unwrap();
        assert!(conflict && saved.crlf);
        fs::write(&path, "\u{feff}b\r\n").unwrap();
        assert!(!entry.contents().unwrap().1);
        let old: Draft = serde_json::from_value(json!({"original":"old","text":"draft"})).unwrap();
        assert_eq!(old.crlf, None);
    }

    #[test]
    fn draft_restores_byte_order_and_reads_legacy_recovery_data() {
        use document::Encoding;
        let legacy: Draft = serde_json::from_value(json!({"original":"old","text":"new"})).unwrap();
        assert_eq!(legacy.encoding, Encoding::Utf8);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes");
        let mut entry = draft(Some(path.clone()));
        entry.draft.as_mut().unwrap().encoding = Encoding::Utf16Be;
        let raw = "\u{feff}a\r\n";
        let entry: Entry = serde_json::from_value(serde_json::to_value(entry).unwrap()).unwrap();
        fs::write(&path, Encoding::Utf16Le.encode(raw).unwrap()).unwrap();
        assert!(entry.contents().unwrap().1);
        fs::write(&path, Encoding::Utf16Be.encode(raw).unwrap()).unwrap();
        let (base, conflict) = entry.contents().unwrap();
        assert!(!conflict);
        assert_eq!(base.encoding, Encoding::Utf16Be);
    }

    #[test]
    fn pending_conversion_keeps_guard_and_recognizes_only_the_exact_output() -> Result<()> {
        use document::{Encoding, TextEncoding};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("legacy.txt");
        let mut entry = draft(Some(path.clone()));
        entry.fallback = Some(Encoding::Windows1252);
        let draft = entry.draft.as_mut().unwrap();
        draft.original = "€\r\n".into();
        draft.encoding = Encoding::Windows1252;
        draft.text = "€\nx\n".into();
        draft.crlf = Some(false);
        draft.output_encoding = Some(TextEncoding::default());
        let entry: Entry = serde_json::from_value(serde_json::to_value(entry)?)?;
        fs::write(&path, b"\x80\r\n")?;
        let (base, conflict) = entry.contents()?;
        assert!(!conflict && base.encoding == Encoding::Windows1252);
        assert_eq!(
            entry.draft.as_ref().unwrap().output_encoding,
            Some(TextEncoding::default())
        );
        fs::write(&path, "€\r\nx\n")?;
        assert!(entry.contents()?.1);
        fs::write(&path, "€\nx\n")?;
        let (saved, conflict) = entry.contents()?;
        assert!(!conflict && saved.encoding == Encoding::Utf8);
        Ok(())
    }

    #[test]
    fn missing_or_replaced_files_still_have_their_original_save_guard() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes");
        let entry = draft(Some(path.clone()));
        let (base, conflict) = entry.contents().unwrap();
        assert!(conflict && base.bom && base.crlf);
        assert!(document::save(&path, "b\n", &base, false).is_err());
        fs::write(&path, "external").unwrap();
        let (base, conflict) = entry.contents().unwrap();
        assert!(conflict);
        assert!(document::save(&path, "b\n", &base, false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        fs::write(&path, "\u{feff}a\r\n").unwrap();
        let (base, conflict) = entry.contents().unwrap();
        assert!(!conflict);
        document::save(&path, "b\n", &base, false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}b\r\n");
        let (base, conflict) = entry.contents().unwrap();
        assert!(!conflict && base.text.as_ref() == "b\n");
    }

    #[test]
    fn custom_backups_survive_restart_and_do_not_cross_profiles_or_providers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let workspace = dir.path().join("first");
        let path = workspace.join("sample.bytegrid");
        let (store, _) = Store::open(&workspace)?;
        let mut saved = host::CustomDraft {
            path: path.clone(),
            view_type: "sample.hex".into(),
            extension: "sample.owner".into(),
            backup_id: "opaque-id".into(),
            stamp: "unchanged".into(),
            local: false,
        };
        store.update_custom(&[], Some(saved.clone()))?;
        assert!(Store::open(&workspace).is_err());
        let (other, _) = Store::open(&dir.path().join("second"))?;
        assert!(other.custom_drafts()?.is_empty());
        drop(store);
        let (store, _) = Store::open(&workspace)?;
        assert!(!store.remove_missing_custom(&saved)?);
        saved.extension = "another.provider".into();
        assert!(store.update_custom(&[], Some(saved)).is_err());
        assert_eq!(store.custom_drafts()?[0].backup_id, "opaque-id");
        let mut stale = store.custom_drafts()?.remove(0);
        stale.local = true;
        stale.backup_id = "first".into();
        store.update_custom(&[], Some(stale.clone()))?;
        let mut newer = stale.clone();
        newer.backup_id = "second".into();
        store.update_custom(&[], Some(newer.clone()))?;
        assert!(!store.remove_missing_custom(&stale)?);
        assert!(store.remove_missing_custom(&newer)?);
        assert!(store.custom_drafts()?.is_empty());
        store.update_custom(&[], Some(newer))?;
        store.update_custom(&[&path], None)?;
        assert!(store.custom_drafts()?.is_empty());
        let file = workspace.join("custom-backups.json");
        fs::write(&file, "broken")?;
        assert!(store.update_custom(&[&path], None).is_err());
        assert_eq!(fs::read_to_string(file)?, "broken");
        Ok(())
    }

    pub(super) fn dirty_snapshot() -> Snapshot {
        Snapshot {
            windows: vec![],
            named_layout: Default::default(),
            webviews: vec![WebviewDraft {
                id: "panel".into(),
                view_type: "test.view".into(),
                owner: "test.ext".into(),
                title: "Panel".into(),
                column: 1,
                active: false,
                find: true,
                state: Some("null".into()),
            }],
            panes: vec![vec![draft(None)], vec![]],
            recent_editors: vec![],
            recent_groups: vec![],
            empty_groups: vec![],
            locked_groups: vec![],
            maximized: false,
            layout: None,
            focused: 0,
            split: 0.6,
            stacked: false,
            watches: vec![],
            function_breakpoints: vec![],
            data_breakpoints: vec![],
            exception_settings: vec![],
            launch: None,
            closed_editors: Default::default(),
            recent_files: vec![],
            suggestions: Default::default(),
            explorer: None,
            sections: Default::default(),
            extensions: Default::default(),
            testing: Default::default(),
            comments: Default::default(),
            search: Default::default(),
            find: Default::default(),
            outline: Default::default(),
            changes: Default::default(),
            problems: Default::default(),
            refactor_by_type: false,
            repository_order: None,
            repositories: Default::default(),
            output: Default::default(),
            graph: Default::default(),
            working_sets: Default::default(),
            sidebar: true,
            primary_width: 280.,
            centered: Default::default(),
            last_run: None,
            zen: false,
            zoom: None,
            secondary_width: 390.,
            secondary_maximized: false,
            terminal_list: Some([200., 46.]),
            view_locations: Default::default(),
            view_states: Default::default(),
            notebook_views: Default::default(),
            panel_height: 100.,
            panel_placement: Default::default(),
            visible_panel: None,
            wrap: true,
        }
    }

    #[test]
    fn view_placement_survives_session_recovery_and_legacy_sessions_open() {
        let mut snap = dirty_snapshot();
        let mut legacy = serde_json::to_value(&snap).unwrap();
        legacy.as_object_mut().unwrap().remove("view_locations");
        assert!(serde_json::from_value::<Snapshot>(legacy).unwrap() == snap);
        let view = json!({"owner":"demo.extension","id":"files","tree":true});
        snap.view_locations = serde_json::from_value(json!({
            "moved":[{"key":view, "side":"Secondary"}],
            "primary":null,"secondary":view,"secondary_open":true,"last":view,
        }))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::open(dir.path()).unwrap();
        store.write(&snap, false).unwrap();
        drop(store);
        assert!(Store::open(dir.path()).unwrap().1.unwrap() == snap);
    }

    #[test]
    fn panel_session_roundtrip_and_legacy_bottom_panel() {
        let mut snap = dirty_snapshot();
        let mut legacy = serde_json::to_value(&snap).unwrap();
        legacy.as_object_mut().unwrap().remove("panel_placement");
        legacy.as_object_mut().unwrap().remove("visible_panel");
        assert!(serde_json::from_value::<Snapshot>(legacy).unwrap() == snap);

        snap.panel_height = 182.;
        snap.visible_panel = Some(Bottom::Tasks);
        snap.panel_placement =
            serde_json::from_value(json!({"position":"right","width":403})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::open(dir.path()).unwrap();
        store.write(&snap, false).unwrap();
        drop(store);
        assert!(Store::open(dir.path()).unwrap().1.unwrap() == snap);
    }

    #[test]
    fn recovery_is_atomic_and_discard_wins_over_late_writes() {
        let dir = tempfile::tempdir().unwrap();
        let (store, previous) = Store::open(dir.path()).unwrap();
        assert!(previous.is_none());
        assert!(Store::open(dir.path()).is_err());
        let dirty = dirty_snapshot();
        store.write(&dirty, false).unwrap();
        drop(store);
        let (store, previous) = Store::open(dir.path()).unwrap();
        assert!(previous.as_ref() == Some(&dirty));
        let mut discarded = dirty.clone();
        discarded.panes[0].clear();
        store.write(&discarded, true).unwrap();
        store.write(&dirty, false).unwrap();
        drop(store);
        assert!(Store::open(dir.path()).unwrap().1 == Some(discarded));
    }
}
