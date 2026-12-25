//! One tab with the changes of several files, below each other. A file is
//! read and compared when it comes into sight.
pub(in crate::workbench) mod commands;
pub(in crate::workbench) mod contents;
mod contents_view;
mod live;
mod load;
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;
mod track;
mod view;

use super::*;
use crate::{
    document, host,
    workbench::{
        Tab,
        source_control::{changes::rows::Mode, several::Origin},
    },
};
use gpui::{FocusHandle, Window};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use track::{Bar, Place as Top, Track};

pub(in crate::workbench) const VARIANT: &str = "multiDiffEditor.experimental.variant";

/// Numbers for tabs, files and reads. They are never used again.
fn number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// What is compared. A side that is not there was added or deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(in crate::workbench) struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// What Open File opens, if it is not the modified side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

/// The files of the lists that the host does not know yet. They go there once,
/// for each keystroke can bring another snapshot of the tabs.
pub(in crate::workbench) fn new_lists<'a>(
    tabs: &'a [Tab],
    previous: Option<&Value>,
) -> impl Iterator<Item = Value> + 'a {
    let sent = previous.and_then(|snapshot| snapshot["tabs"].as_array());
    let sent = sent.into_iter().flatten();
    let sent: Vec<_> = sent.filter_map(|tab| tab["listVersion"].as_u64()).collect();
    tabs.iter().filter_map(move |tab| match tab {
        Tab::Changes(page) => page.list.news(&sent),
        _ => None,
    })
}

impl From<host::ChangedFile> for Entry {
    fn from(file: host::ChangedFile) -> Self {
        Self {
            original: file.original,
            modified: file.modified,
            open: file.open,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Added,
    Deleted,
    Renamed,
    Modified,
}

impl Entry {
    pub fn new(original: Option<String>, modified: Option<String>) -> Self {
        Self {
            original,
            modified,
            open: None,
        }
    }

    /// The address that names the file.
    pub fn uri(&self) -> &str {
        let side = self.modified.as_ref().or(self.original.as_ref());
        side.map_or("", String::as_str)
    }

    fn kind(&self) -> Kind {
        match (&self.original, &self.modified) {
            (None, _) => Kind::Added,
            (_, None) => Kind::Deleted,
            (Some(old), Some(new)) if path_of(old) != path_of(new) => Kind::Renamed,
            _ => Kind::Modified,
        }
    }

    fn opens(&self) -> Option<PathBuf> {
        let uri = self.open.as_ref().or(self.modified.as_ref())?;
        super::commands::file_uri(uri)
    }
}

/// The path in an address, whatever its scheme is.
fn path_of(uri: &str) -> &str {
    let rest = uri.split_once(':').map_or(uri, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    match rest.strip_prefix("//") {
        Some(rest) => &rest[rest.find('/').unwrap_or(rest.len())..],
        None => rest,
    }
}

enum Body {
    Unknown,
    Text(Box<DiffEditor>),
    /// Pictures and other data.
    Binary,
    Failed(String),
}

/// The state of a file when it was read.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Seen {
    /// The versions of open documents.
    docs: [Option<u64>; 2],
    /// How often the user or a poll asked to read again.
    asked: u64,
    /// Git can't be read in a folder without trust.
    allowed: bool,
}

pub(in crate::workbench) struct File {
    pub id: u64,
    pub entry: Entry,
    /// The modified side, if it is on the disk.
    path: Option<PathBuf>,
    body: Body,
    collapsed: Cell<bool>,
    /// The number of the read that is not done yet.
    loading: Cell<Option<u64>>,
    seen: Cell<Seen>,
    asked: Cell<u64>,
    /// Which versions Git has behind the addresses.
    mark: Cell<u64>,
    /// The files on the disk when they were read.
    stamps: [Option<document::Stamp>; 2],
    /// The row of the comparison where the cursor would be.
    row: Cell<Option<(usize, Layout)>>,
    /// The height below the header, as it was measured last.
    height: Cell<Option<f32>>,
    /// The part of the width that the original has.
    pub(super) split: Cell<Option<f32>>,
}

impl File {
    fn new(entry: Entry) -> Self {
        let uri = entry.modified.as_deref();
        Self {
            id: number(),
            path: uri.and_then(super::commands::file_uri),
            entry,
            body: Body::Unknown,
            collapsed: Cell::new(false),
            loading: Cell::new(None),
            seen: Cell::default(),
            asked: Cell::new(0),
            mark: Cell::new(0),
            stamps: [None; 2],
            row: Cell::new(None),
            height: Cell::new(None),
            split: Cell::new(None),
        }
    }

    pub fn text(&self) -> Option<&DiffEditor> {
        match &self.body {
            Body::Text(diff) => Some(diff),
            _ => None,
        }
    }

    fn text_mut(&mut self) -> Option<&mut DiffEditor> {
        match &mut self.body {
            Body::Text(diff) => Some(diff),
            _ => None,
        }
    }
}

/// Where to go in a file as soon as it is read.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Goal {
    First,
    Last,
    Change(usize),
    /// A line of the modified text.
    Line(usize),
    /// Only its header.
    Header,
    /// The line that the open viewer has.
    Viewer,
    /// The cursor of the side with the keyboard.
    Cursor,
}

pub(in crate::workbench) struct List {
    /// The files in the order of the list beside them.
    pub files: Vec<File>,
    /// The order in which they came. Extensions and the next start get it.
    given: Vec<Entry>,
    mode: Mode,
    /// Another number when there are other files.
    version: u64,
    /// Another number when they are others, or in another order.
    order: u64,
    track: Rc<Track>,
    active: Cell<Option<u64>>,
    goal: Cell<Option<(u64, Goal)>>,
    /// The keyboard is in the text of the active file, not in the list.
    in_text: Cell<bool>,
    /// The file whose modified side is an editor.
    pub(super) live: Cell<Option<u64>>,
    /// A tab for its unsaved changes comes in a moment.
    keeps: Cell<bool>,
    steady: Rc<steady::Steady>,
    /// The group with the tab.
    group: Cell<u64>,
}

pub(in crate::workbench) struct Page {
    pub id: u64,
    /// The name without the number of files.
    pub label: String,
    title: String,
    /// Which changes these are. A list with the same address uses its tab.
    pub address: String,
    /// The repository, if this shows changes of Git.
    pub git: Option<Origin>,
    pub list: List,
    pub contents: contents::Contents,
    pub focus: FocusHandle,
    /// Whether something looks for changes of the files in sight.
    watching: Cell<bool>,
}

/// How a list comes back after a restart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Saved {
    label: String,
    address: String,
    files: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git: Option<Origin>,
}

/// What to show in a tab.
#[derive(Default)]
pub(in crate::workbench) struct Opening {
    pub label: String,
    pub address: Option<String>,
    pub files: Vec<Entry>,
    /// A file and a line in it to begin with.
    pub reveal: Option<(usize, Option<usize>)>,
    pub git: Option<Origin>,
}

impl Saved {
    pub fn same_list(&self, other: &Self) -> bool {
        self.address == other.address
    }
}

fn title(label: &str, count: usize) -> String {
    let label = if label.is_empty() {
        "Multi Diff Editor"
    } else {
        label
    };
    match count {
        1 => format!("{label} (1 file)"),
        _ => format!("{label} ({count} files)"),
    }
}

impl List {
    fn new(given: Vec<Entry>, mode: Mode) -> Self {
        let files = contents::arranged(&given, mode);
        Self {
            files: files.into_iter().map(File::new).collect(),
            given,
            mode,
            version: number(),
            order: number(),
            track: Rc::default(),
            active: Cell::new(None),
            goal: Cell::new(None),
            in_text: Cell::new(false),
            live: Cell::new(None),
            keeps: Cell::new(false),
            steady: Rc::default(),
            group: Cell::new(0),
        }
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.files.iter().position(|file| file.id == id)
    }

    /// The file that commands work with.
    pub fn active(&self) -> Option<&File> {
        let ix = self.position(self.active.get()?)?;
        self.files.get(ix)
    }

    /// Whether the keys of an editor work in the active file.
    pub fn in_text(&self) -> bool {
        let shows = |file: &File| !file.collapsed.get() && file.text().is_some();
        self.in_text.get() && self.active().is_some_and(shows)
    }

    /// The keyboard goes to the text of a file.
    pub fn enter(&self, version: u64) {
        if let Some(file) = self.file_of(version) {
            self.active.set(Some(file.id));
            self.in_text.set(true);
        }
    }

    /// Scroll to the cursor of a comparison.
    pub fn bring(&self, version: u64) {
        let file = self.file_of(version);
        self.goal.set(file.map(|file| (file.id, Goal::Cursor)));
    }

    pub fn scroll(&self, by: f64) {
        self.track.scroll(by);
    }

    pub fn all_collapsed(&self) -> bool {
        !self.files.is_empty() && self.files.iter().all(|file| file.collapsed.get())
    }

    /// Show other files. Those that were there keep everything.
    pub fn set_files(&mut self, entries: Vec<Entry>) {
        if self.given == entries {
            return;
        }
        self.version = number();
        self.given = entries;
        self.arrange(self.mode);
    }

    /// The file at the upper edge, and how much of it is above.
    pub(super) fn top(&self) -> (usize, f32) {
        let top = self.track.place();
        (top.file, top.down as f32)
    }

    /// Put the files into the order that they have in a list or in a tree.
    fn arrange(&mut self, mode: Mode) {
        let entries = contents::arranged(&self.given, mode);
        self.mode = mode;
        self.order = number();
        // Stay at the file in front, or at the one after it.
        let top = self.track.place();
        let ids = |files: &[File]| files.iter().map(|file| file.id).collect::<Vec<_>>();
        let before = ids(&self.files);
        let mut last = std::mem::take(&mut self.files);
        let mut known = HashMap::<_, Vec<_>>::new();
        for (ix, file) in last.iter().enumerate().rev() {
            known.entry(file.entry.clone()).or_default().push(ix);
        }
        let mut last = last.drain(..).map(Some).collect::<Vec<_>>();
        self.files = (entries.into_iter())
            .map(|entry| {
                let old = known.get_mut(&entry).and_then(Vec::pop);
                let old = old.and_then(|ix| last[ix].take());
                old.unwrap_or_else(|| File::new(entry))
            })
            .collect();
        let now = ids(&self.files);
        let kept = before.iter().skip(top.file).enumerate();
        let mut kept = kept.filter_map(|(ix, id)| Some((ix, now.iter().position(|n| n == id)?)));
        let next = kept
            .next()
            .map_or_else(Top::default, |(skipped, file)| Top {
                file,
                down: if skipped == 0 { top.down } else { 0. },
            });
        self.track.set_place(next);
        if self.active().is_none() {
            // Commands go on with the file that took its place.
            let place = self.active.get().and_then(|id| {
                let ix = before.iter().position(|old| *old == id)?;
                let mut rest = before[ix..].iter().chain(before[..ix].iter().rev());
                rest.find(|id| now.contains(id)).copied()
            });
            self.active.set(place);
        }
    }

    /// The files for the host, unless it has them.
    fn news(&self, sent: &[u64]) -> Option<Value> {
        if sent.contains(&self.version) {
            return None;
        }
        let files = self.given.iter();
        let files: Vec<_> = files.map(|e| [&e.original, &e.modified]).collect();
        Some(json!({"type": "multiDiffList", "version": self.version, "files": files}))
    }

    pub fn comparison(&self, version: u64) -> Option<&DiffEditor> {
        let mut texts = self.files.iter().filter_map(File::text);
        texts.find(|diff| diff.version == version)
    }

    pub fn comparison_mut(&mut self, version: u64) -> Option<&mut DiffEditor> {
        self.comparisons_mut().find(|diff| diff.version == version)
    }

    pub fn comparisons_mut(&mut self) -> impl Iterator<Item = &mut DiffEditor> {
        self.files.iter_mut().filter_map(File::text_mut)
    }
}

impl Page {
    fn new(saved: Saved, mode: Mode, cx: &mut gpui::App) -> Self {
        let Saved {
            label,
            address,
            files,
            git,
        } = saved;
        Self {
            id: number(),
            title: title(&label, files.len()),
            label,
            address,
            git,
            list: List::new(files, mode),
            contents: contents::Contents::new(cx),
            focus: cx.focus_handle().tab_stop(true),
            watching: Cell::new(false),
        }
    }

    /// The text with the cursor for Find, unless it has an editor.
    pub fn searched_text(&self) -> Option<(&DiffEditor, &document::Document)> {
        let file = self.list.active().filter(|_| self.list.in_text())?;
        let diff = file.text().filter(|_| !file.collapsed.get())?;
        Some((diff, diff.searched_text()?))
    }

    /// The files in sight, by the address of their right side.
    pub fn shown_files(&self) -> impl Iterator<Item = (&str, Option<&DiffEditor>)> {
        let shown = self.list.track.shown().into_iter();
        let file = |(ix, _)| self.list.files.get(ix);
        shown
            .filter_map(file)
            .map(|file| (file.entry.uri(), file.text()))
    }

    /// The comparisons of the files that were read.
    pub fn read_files(&self) -> impl Iterator<Item = &DiffEditor> {
        self.list.files.iter().filter_map(File::text)
    }

    /// The compared texts in sight, and whether the user works in them.
    pub fn shown_texts(&self) -> impl Iterator<Item = (&str, &DiffEditor, bool)> {
        let shown = self.list.track.shown().into_iter();
        let files = shown.filter_map(|(ix, _)| self.list.files.get(ix));
        files
            .filter(|file| !file.collapsed.get())
            .filter_map(|file| {
                let is_active = self.list.active.get() == Some(file.id);
                Some((file.entry.uri(), file.text()?, is_active))
            })
    }

    /// The comparisons of the files that were read.
    pub fn comparisons(&self) -> impl Iterator<Item = &DiffEditor> {
        self.list.files.iter().filter_map(File::text)
    }

    /// The address of the file with this comparison.
    pub fn name_of(&self, version: u64) -> Option<&str> {
        let is_it = |file: &&File| file.text().is_some_and(|diff| diff.version == version);
        Some(self.list.files.iter().find(is_it)?.entry.uri())
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn set_files(&mut self, entries: Vec<Entry>) {
        self.list.set_files(entries);
        self.title = title(&self.label, self.list.files.len());
    }

    /// Show what a group of Git has now, and tell whether that is something
    /// else than before. Files with another mark are read again.
    pub fn follow(&mut self, files: Vec<(Entry, u64)>) -> bool {
        let marks: HashMap<_, _> = files.iter().cloned().collect();
        let before = self.list.version;
        self.set_files(files.into_iter().map(|(entry, _)| entry).collect());
        let mut changed = before != self.list.version;
        for file in &self.list.files {
            let mark = marks.get(&file.entry).copied().unwrap_or_default();
            if file.mark.replace(mark) != mark {
                file.ask();
                changed = true;
            }
        }
        changed
    }

    /// The changed files of a group, and whether they are the staged ones.
    pub fn git_files(&self) -> Vec<(PathBuf, bool)> {
        let group = self.git.as_ref().and_then(Origin::group);
        let Some(group) = group else { return vec![] };
        let files = self.list.files.iter();
        files
            .filter_map(|file| super::commands::place(file.entry.uri()))
            .map(|path| {
                (
                    path,
                    group == crate::workbench::source_control::groups::STAGED,
                )
            })
            .collect()
    }

    /// What extensions hear about the tab. The host keeps the list of one of
    /// their groups up to date, by its address.
    pub fn snapshot(&self) -> Value {
        let source = self.git.is_none().then_some(&self.address);
        json!({"kind": "changes", "listVersion": self.list.version, "source": source,
            "address": self.address})
    }

    pub fn saved(&self) -> Saved {
        Saved {
            label: self.label.clone(),
            address: self.address.clone(),
            files: self.list.given.clone(),
            git: self.git.clone(),
        }
    }
}

impl Workbench {
    /// The list in front. The user can be in the editor of one of its files.
    pub(in crate::workbench) fn active_multi_diff(&self) -> Option<&Page> {
        match self.front_tab()? {
            Tab::Changes(page) => Some(page),
            _ => None,
        }
    }

    pub(in crate::workbench) fn multi_diff(&self, id: u64) -> Option<&Page> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Changes(page) if page.id == id => Some(&**page),
            _ => None,
        })
    }

    /// The numbers of the list and of the file with a comparison.
    pub(super) fn listed(&self, version: u64) -> Option<[u64; 2]> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Changes(page) => Some([page.id, page.list.file_of(version)?.id]),
            _ => None,
        })
    }

    fn multi_diff_mut(&mut self, id: u64) -> Option<&mut Page> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Changes(page) if page.id == id => Some(&mut **page),
            _ => None,
        })
    }

    /// Show changes in a tab, or in the one that has them already.
    pub(in crate::workbench) fn show_multi_diff(
        &mut self,
        opening: Opening,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Opening {
            label,
            address,
            files,
            reveal,
            git,
        } = opening;
        let reveal = reveal.map(|(at, line)| (files.get(at).cloned(), line));
        let address = address.unwrap_or_else(|| format!("multi-diff-editor:{}", number()));
        let open = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Changes(page) if page.address == address));
        let ix = match open {
            Some(ix) => {
                if let Tab::Changes(page) = &mut self.tabs[ix] {
                    (page.label, page.git) = (label, git);
                    page.set_files(files);
                }
                ix
            }
            None => {
                let saved = Saved {
                    label,
                    address,
                    files,
                    git,
                };
                self.restore_multi_diff(saved, cx)
            }
        };
        if let Tab::Changes(page) = &self.tabs[ix] {
            let list = &page.list;
            let mut files = list.files.iter();
            let (file, goal) = match reveal {
                Some((entry, line)) => (
                    files.find(|file| Some(&file.entry) == entry.as_ref()),
                    line.map_or(Goal::First, Goal::Line),
                ),
                None if open.is_none() => (files.next(), Goal::First),
                None => (None, Goal::First),
            };
            if let Some(file) = file {
                file.collapsed.set(false);
                list.active.set(Some(file.id));
                list.goal.set(Some((file.id, goal)));
            }
        }
        let ix = self.place_tab(ix, placement, w, cx);
        cx.notify();
        ix
    }

    /// Show what an extension, or a command from outside, asks for.
    pub(in crate::workbench) fn open_multi_diff(
        &mut self,
        request: host::MultiDiff,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = Opening {
            label: request.title,
            address: request.source,
            files: request.files.into_iter().map(Entry::from).collect(),
            reveal: request.reveal,
            git: None,
        };
        self.show_multi_diff(opening, request.placement, w, cx);
        self.reply(request.request_id, true, serde_json::Value::Null);
    }

    /// Follow a group of an extension.
    pub(in crate::workbench) fn multi_diff_files(
        &mut self,
        source: &str,
        files: Vec<host::ChangedFile>,
        cx: &mut Context<Self>,
    ) {
        let entries: Vec<_> = files.into_iter().map(Entry::from).collect();
        for tab in &mut self.tabs {
            if let Tab::Changes(page) = tab
                && page.git.is_none()
                && page.address == source
            {
                page.set_files(entries.clone());
            }
        }
        self.sync_tabs();
        cx.notify();
    }

    /// Whether a tab has this list already.
    pub(in crate::workbench) fn has_multi_diff(&self, saved: &Saved) -> bool {
        let mut tabs = self.tabs.iter();
        tabs.any(|tab| matches!(tab, Tab::Changes(page) if page.address == saved.address))
    }

    /// Add a tab, or the one of the last session.
    pub(in crate::workbench) fn restore_multi_diff(
        &mut self,
        saved: Saved,
        cx: &mut Context<Self>,
    ) -> usize {
        let page = Page::new(saved, self.file_choices(cx).view, cx);
        self.tabs.push(Tab::Changes(Box::new(page)));
        self.tabs.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(original: &str, modified: &str) -> Entry {
        let side = |uri: &str| (!uri.is_empty()).then(|| uri.to_owned());
        Entry {
            original: side(original),
            modified: side(modified),
            open: None,
        }
    }

    #[test]
    fn the_sides_say_what_happened_to_a_file() {
        for (original, modified, kind) in [
            ("", "file:///a/b.rs", Kind::Added),
            ("git:/a/b.rs?ref=HEAD", "", Kind::Deleted),
            ("git:/a/b.rs?ref=HEAD", "file:///a/b.rs", Kind::Modified),
            ("git:/a/b.rs", "file:///a/c.rs", Kind::Renamed),
        ] {
            assert_eq!(entry(original, modified).kind(), kind);
        }
        assert_eq!(path_of("mem://host/a/b?c#d"), "/a/b");
        assert_eq!(path_of("mem://host"), "");
        assert_eq!(path_of("untitled:Untitled-1"), "Untitled-1");
        assert_eq!(entry("git:/a", "").uri(), "git:/a");
        assert_eq!(title("", 1), "Multi Diff Editor (1 file)");
        assert_eq!(title("Changes", 0), "Changes (0 files)");
    }

    #[test]
    fn the_host_hears_of_the_files_of_a_list_once() {
        let files = || vec![entry("was:/a", "mem:/a"), entry("", "mem:/b")];
        let mut list = List::new(files(), Mode::List);
        let news = |list: &List, sent: &[u64]| Some(list.news(sent)?["files"].clone());
        let first = json!([["was:/a", "mem:/a"], [null, "mem:/b"]]);
        assert_eq!(news(&list, &[]), Some(first));
        let sent = [list.version];
        list.set_files(files());
        assert_eq!(news(&list, &sent), None);
        list.set_files(vec![entry("was:/a", "")]);
        assert_eq!(news(&list, &sent), Some(json!([["was:/a", null]])));
    }

    #[test]
    fn files_that_stay_in_the_list_keep_their_state() {
        let entries = |names: &str| {
            let names = names.chars();
            names
                .map(|name| entry("", &format!("file:///{name}")))
                .collect::<Vec<_>>()
        };
        let mut list = List::new(entries("abcd"), Mode::List);
        list.track.set_heights(vec![500.; 4]);
        list.track.set_place(Top { file: 1, down: 30. });
        let ids = list.files.iter().map(|file| file.id).collect::<Vec<_>>();
        list.files[1].collapsed.set(true);
        list.active.set(Some(ids[2]));

        // One file more above it moves nothing.
        list.set_files(entries("0abcd"));
        assert_eq!(list.track.place(), Top { file: 2, down: 30. });
        assert!(list.files[2].collapsed.get() && !list.all_collapsed());
        assert_eq!(list.files[3].id, ids[2]);
        assert_eq!(list.active.get(), Some(ids[2]));

        // The next file takes the place of one that is gone.
        list.set_files(entries("ad"));
        assert_eq!(list.track.place(), Top { file: 1, down: 0. });
        assert_eq!(list.active.get(), Some(ids[3]));
        list.set_files(entries("a"));
        assert_eq!(list.track.place(), Top::default());
        assert_eq!(list.active.get(), Some(ids[0]));
        list.set_files(vec![]);
        assert_eq!(list.active.get(), None);
        assert!(!list.all_collapsed());
    }

    #[test]
    fn a_saved_list_reads_its_own_json() {
        let saved = Saved {
            label: "Changes".into(),
            address: "x:1".into(),
            files: vec![entry("", "file:///a"), entry("git:/b", "")],
            git: None,
        };
        let json = serde_json::to_value(&saved).unwrap();
        assert_eq!(json["files"][1], serde_json::json!({"original": "git:/b"}));
        assert_eq!(serde_json::from_value::<Saved>(json).unwrap(), saved);
    }
}
