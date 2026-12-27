//! Comparisons after a restart. The window keeps where both texts are, and
//! they are read again when somebody looks at the comparison.
use super::{kept_pair::Shown, *};
use crate::document::{Encoding, TextEncoding};
use crate::workbench::{
    Tab,
    bound::{Here as _, UpdateHere as _},
    comparing, host,
    media::{pair::Origin, viewer::Source},
    review::LocalSource,
    source_control::{
        Change,
        versions::{Content, Version},
    },
};
use crate::{address, remote};
use anyhow::{Context as _, Result, ensure};
use gpui::{App, Task, Window};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Kept {
    pub title: String,
    pub original: String,
    pub modified: String,
    /// The file that has changed for Git, and whether this is staged.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "side")]
    git: Option<(PathBuf, bool)>,
    /// The file for its timeline.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "remote::written::maybe"
    )]
    about: Option<PathBuf>,
}

/// A file of another computer has its address there.
mod side {
    use super::*;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Side(#[serde(with = "remote::written")] PathBuf, bool);

    pub fn serialize<S: Serializer>(
        side: &Option<(PathBuf, bool)>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        let side = side.clone().map(|(path, staged)| Side(path, staged));
        side.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<(PathBuf, bool)>, D::Error> {
        let side = Option::<Side>::deserialize(from)?;
        Ok(side.map(|Side(path, staged)| (path, staged)))
    }
}

/// A comparison without its texts so far.
pub(super) struct Waiting {
    kept: Kept,
    task: Option<Task<()>>,
    /// Why there are no texts.
    trouble: Option<String>,
    /// These are pictures, sounds or videos.
    pictures: bool,
}

/// Where a text is.
#[derive(Debug, PartialEq)]
enum Address {
    /// As in the editor of the file, or on the disk.
    File(PathBuf),
    Saved(PathBuf),
    Git(Version, PathBuf),
    /// The file is new, or it was deleted.
    Nothing,
}

/// The side of a file that is not there.
const NOTHING: &str = "code-gpui-empty:";

impl Address {
    fn parse(uri: &str) -> Option<Self> {
        // This one is before the first commit of a file.
        let is_first = uri.starts_with("code-gpui-commit:") && uri.ends_with("?empty");
        if is_first || uri.starts_with(NOTHING) {
            return Some(Self::Nothing);
        }
        if let Some((version, path)) = Version::parse(uri) {
            return Some(Self::Git(version, path));
        }
        if uri.starts_with("code-gpui-saved:") {
            return address::place(uri).map(Self::Saved);
        }
        address::file(uri).map(Self::File)
    }
}

/// A version of a file that has any contents.
pub(in crate::workbench) enum Raw {
    Nothing,
    File(PathBuf),
    Git {
        version: Version,
        root: PathBuf,
        path: PathBuf,
    },
}

impl Raw {
    pub fn read(self) -> Result<Option<Source>> {
        match self {
            Self::Nothing => Ok(None),
            Self::File(path) => Ok(path.is_file().then_some(Source::File(path))),
            Self::Git {
                version,
                root,
                path,
            } => version.picture(&root, &path),
        }
    }
}

enum Reader {
    Nothing,
    Local(LocalSource),
    Git {
        version: Version,
        root: PathBuf,
        path: PathBuf,
        fallback: Encoding,
    },
}

impl Reader {
    /// For Git a file that is not there is empty on this side.
    fn read(self, changes: bool) -> Result<(String, TextEncoding)> {
        match self {
            Self::Nothing => Ok(Default::default()),
            Self::Local(source) if changes => source.read_change(),
            Self::Local(source) => source.read(),
            Self::Git {
                version,
                root,
                path,
                fallback,
            } => {
                if changes && !version.exists(&root, &path)? {
                    return Ok(Default::default());
                }
                match version.read(&root, &path, fallback)? {
                    Content::Text(text, encoding) => Ok((text, encoding)),
                    Content::Data => anyhow::bail!("This is not a text file."),
                }
            }
        }
    }
}

impl Kept {
    /// `origin` is the change in Git and the file of the timeline.
    pub fn new(
        title: String,
        addresses: [String; 2],
        present: [bool; 2],
        origin: (Option<(PathBuf, bool)>, Option<PathBuf>),
    ) -> Self {
        // Git still says what is there.
        let has_gaps = origin.0.is_none();
        let [original, modified] = [0, 1].map(|side: usize| {
            let address = &addresses[side];
            match address.split_once(':') {
                Some((_, path)) if has_gaps && !present[side] => format!("{NOTHING}{path}"),
                _ => address.clone(),
            }
        });
        let (git, about) = origin;
        Self {
            title,
            original,
            modified,
            git,
            about,
        }
    }

    pub fn is_same(&self, other: &Self) -> bool {
        (&self.original, &self.modified) == (&other.original, &other.modified)
    }

    /// The files that it shows as they are now, or as they were saved.
    pub fn files(&self) -> impl Iterator<Item = PathBuf> {
        let addresses = [&self.original, &self.modified].map(|uri| Address::parse(uri));
        addresses
            .into_iter()
            .flatten()
            .filter_map(|address| match address {
                Address::File(path) | Address::Saved(path) => Some(path),
                Address::Git(..) | Address::Nothing => None,
            })
    }

    /// Whether the window can read the versions itself.
    pub fn is_known(&self) -> bool {
        self.places().is_some()
    }

    pub fn origin(&self) -> Origin {
        Origin {
            git: self.git.clone(),
            timeline: self.about.clone(),
            provided: false,
        }
    }

    fn places(&self) -> Option<[Address; 2]> {
        Some([
            Address::parse(&self.original)?,
            Address::parse(&self.modified)?,
        ])
    }

    fn editor(&self, prepared: Prepared) -> DiffEditor {
        let [title, original, modified] =
            [&self.title, &self.original, &self.modified].map(String::clone);
        let mut editor = DiffEditor::new(title, original, modified, prepared);
        editor.git = self.git.clone();
        editor.timeline_path = self.about.clone();
        editor
    }
}

impl DiffEditor {
    /// What a restart needs. Texts that are nowhere else are not kept.
    pub(in crate::workbench) fn kept(&self) -> Option<Kept> {
        if let Some(waiting) = &self.waiting {
            return Some(waiting.kept.clone());
        }
        let is_special = self.cells.is_some() || self.as_text;
        self.place().filter(|kept| !is_special && kept.is_known())
    }

    /// Where the texts are, unless they are part of something else.
    pub(in crate::workbench) fn place(&self) -> Option<Kept> {
        let is_part =
            self.merge_labels.is_some() || self.history.is_some() || self.conflict.is_some();
        (!is_part).then(|| Kept {
            title: self.title.clone(),
            original: self.original.clone(),
            modified: self.modified.clone(),
            git: self.git.clone(),
            about: self.timeline_path.clone(),
        })
    }

    pub(in crate::workbench) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Nobody has looked at these pictures since the restart.
    pub(in crate::workbench) fn kept_pictures(&self) -> Option<Shown> {
        let waits = self.waiting.as_ref()?.pictures;
        waits.then(Shown::pictures)
    }

    /// The page until the texts are there.
    pub(super) fn waiting_page(&self, cx: &App) -> Option<Div> {
        let waiting = self.waiting.as_ref()?;
        let colors = theme::palette(cx);
        let page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.dim));
        Some(page.children(waiting.trouble.clone()))
    }
}

impl Workbench {
    /// Add the tab of a comparison that was open before, unless it is there.
    pub(in crate::workbench) fn add_kept(&mut self, kept: Kept) -> Option<usize> {
        kept.places()?;
        let is_open = self.tabs.iter().any(|tab| {
            matches!(tab, Tab::Diff(diff, _)
                if diff.original == kept.original && diff.modified == kept.modified)
        });
        if is_open {
            return None;
        }
        self.version += 1;
        let mut editor = kept.editor(Prepared::new(String::new(), String::new()));
        editor.version = self.version;
        editor.waiting = Some(Waiting {
            kept,
            task: None,
            trouble: None,
            pictures: false,
        });
        self.tabs.push(Tab::Diff(Box::new(editor), self.version));
        Some(self.tabs.len() - 1)
    }

    /// Show the texts of a comparison, in the tab that does it already if there
    /// is one.
    pub(in crate::workbench) fn show_kept_text(
        &mut self,
        kept: Kept,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let same = |tab: &Tab| {
            matches!(tab, Tab::Diff(diff, _)
                if diff.original == kept.original && diff.modified == kept.modified)
        };
        let known = self.tabs.iter().position(same);
        let ix = known.or_else(|| self.add_kept(kept))?;
        Some(self.place_tab(ix, placement, w, cx))
    }

    /// Whether a tab shows these versions already.
    pub(in crate::workbench) fn has_comparison(&self, kept: &Kept) -> bool {
        self.tabs.iter().any(|tab| {
            let [original, modified] = match tab {
                Tab::Diff(diff, _) => [&diff.original, &diff.modified],
                Tab::Images(pair) => [&pair.original, &pair.modified],
                _ => return false,
            };
            *original == kept.original && *modified == kept.modified
        })
    }

    /// Both versions of a comparison, which can be anything.
    pub(in crate::workbench) fn raw_sides(&self, kept: &Kept) -> Result<[Raw; 2]> {
        let places = kept.places().context("Only an extension knows them.")?;
        let [before, after] = places.map(|place| match place {
            Address::Nothing => Ok(Raw::Nothing),
            Address::File(path) | Address::Saved(path) => Ok(Raw::File(path)),
            Address::Git(version, path) => {
                ensure!(self.git_may_run(), "Git is off in a folder without trust.");
                let root = self.repository_of(&path).map(Path::to_owned);
                let root = root.filter(|root| self.reads_git(root));
                Ok(Raw::Git {
                    version,
                    root: root.context("The repository of this file is not open.")?,
                    path,
                })
            }
        });
        Ok([before?, after?])
    }

    /// How to read a text. `None` while Git is not known yet.
    fn reader(&self, place: Address) -> Result<Option<Reader>> {
        let (version, path) = match place {
            Address::Nothing => return Ok(Some(Reader::Nothing)),
            Address::File(path) => {
                let source = self.source(&comparing::Side::File(path));
                return Ok(source.map(Reader::Local));
            }
            Address::Saved(path) => {
                let fallback = self.comparison_encoding(&path);
                return Ok(Some(Reader::Local(LocalSource::saved(path, fallback))));
            }
            Address::Git(version, path) => (version, path),
        };
        ensure!(self.is_trusted(), "Git is off in a folder without trust.");
        if self.git_is_awaited() {
            return Ok(None);
        }
        let root = self.repository_of(&path).map(Path::to_owned);
        let Some(root) = root else {
            let finding = &self.repositories.finding;
            let enabled = self.builtin_languages().git && self.git_enabled(&path);
            ensure!(
                enabled && (!finding.looked || finding.task.is_some()),
                "The repository of this file is not open."
            );
            return Ok(None);
        };
        ensure!(
            self.reads_git(&root),
            "The repository of this file is not open."
        );
        let fallback = self.comparison_encoding(&path);
        Ok(Some(Reader::Git {
            version,
            root,
            path,
            fallback,
        }))
    }

    /// Read the texts of a comparison that is in sight now.
    pub(super) fn read_kept(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.diff_index(id) else {
            return;
        };
        let Some((kept, has_tried)) = self.waiting(ix).map(|waiting| {
            let has_tried = waiting.task.is_some();
            (waiting.kept.clone(), has_tried)
        }) else {
            return;
        };
        let Some(places) = kept.places().filter(|_| !has_tried) else {
            return;
        };
        let readers = places.map(|place| self.reader(place));
        let [before, after] = match readers {
            [Ok(Some(before)), Ok(Some(after))] => [before, after],
            [Err(why), _] | [_, Err(why)] => {
                return self.keep_waiting(id, format!("{why:#}"), w, cx);
            }
            _ => return,
        };
        if self.waiting(ix).is_some_and(|waiting| waiting.pictures) {
            match self.read_kept_pictures(id, kept, w, cx) {
                Ok(task) => self.reads_kept(ix, task),
                Err(why) => self.keep_waiting(id, format!("{why:#}"), w, cx),
            }
            return;
        }
        let review = match self.staged_change(&kept) {
            Some(Some(change)) => Some((change, self.git_root().to_owned())),
            Some(None) => None,
            // Git has not said yet what is staged.
            None => return,
        };
        let rules = self.diff_options(&kept.modified).rules;
        let changes = kept.git.is_some();
        let work = cx.background_spawn(async move {
            let (before, _) = before.read(changes)?;
            let (after, encoding) = after.read(changes)?;
            let review = review
                .filter(|_| encoding.encoding == Encoding::Utf8)
                .and_then(|(change, root)| change.partial_review(&root).ok());
            anyhow::Ok((Prepared::with(before, after, rules), encoding, review))
        });
        let task = cx.spawn_in(w, async move |this, cx| {
            let result = work.await;
            let _ = this.update_here(cx, |app, w, cx| {
                match result {
                    Ok((prepared, encoding, review)) => {
                        let mut editor = kept.editor(prepared);
                        editor.encoding = encoding;
                        editor.enable_partial(review);
                        app.show_kept(id, editor, w, cx);
                    }
                    Err(why) => app.keep_waiting(id, format!("{why:#}"), w, cx),
                }
                cx.notify();
            });
        });
        self.reads_kept(ix, task);
    }

    fn reads_kept(&mut self, ix: usize, task: Task<()>) {
        if let Some(waiting) = self.waiting_mut(ix) {
            waiting.trouble = None;
            waiting.task = Some(task);
        }
    }

    pub(super) fn await_pictures(&mut self, ix: usize) {
        if let Some(waiting) = self.waiting_mut(ix) {
            waiting.pictures = true;
        }
    }

    /// The staged change that a comparison is about. `None` until Git was asked.
    fn staged_change(&self, kept: &Kept) -> Option<Option<Change>> {
        let Some((path, true)) = &kept.git else {
            return Some(None);
        };
        let root = self.repository_of(path)?;
        if root != self.git_root() {
            return Some(None);
        }
        let mut changes = self.git.changes.iter();
        let own = changes.find(|change| change.staged && change.path == *path);
        let is_read = own.is_some() || self.git != Default::default();
        is_read.then(|| own.cloned())
    }

    fn waiting(&self, ix: usize) -> Option<&Waiting> {
        match self.tabs.get(ix)? {
            Tab::Diff(diff, _) => diff.waiting.as_ref(),
            _ => None,
        }
    }

    fn waiting_mut(&mut self, ix: usize) -> Option<&mut Waiting> {
        match self.tabs.get_mut(ix)? {
            Tab::Diff(diff, _) => diff.waiting.as_mut(),
            _ => None,
        }
    }

    fn show_kept(
        &mut self,
        id: u64,
        mut editor: DiffEditor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = |ix: &usize| self.waiting(*ix).is_some();
        let Some(ix) = self.diff_index(id).filter(waiting) else {
            return;
        };
        self.version += 1;
        editor.version = self.version;
        // The cursor is where it was before.
        let inner = self
            .groups
            .inner(ix)
            .and_then(|inner| self.tabs[inner].doc())
            .filter(|doc| doc.path == editor.modified_path());
        let at = inner.map(|doc| doc.selection.1);
        let Tab::Diff(diff, _) = &mut self.tabs[ix] else {
            return;
        };
        **diff = editor;
        self.compare_cells(ix, None, w, cx);
        self.sync_right(right::Seat::Tab(id), w, cx);
        if let Some(at) = at
            && let Some(ix) = self.diff_index(id)
            && let Tab::Diff(diff, _) = &self.tabs[ix]
        {
            diff.reveal(at, at, 2);
        }
    }

    /// Say why a comparison has no texts. Changes that are not saved get a tab
    /// of their own instead.
    pub(super) fn keep_waiting(
        &mut self,
        id: u64,
        why: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.diff_index(id) else {
            return;
        };
        let Some(inner) = self.groups.inner(ix) else {
            if let Some(waiting) = self.waiting_mut(ix) {
                waiting.trouble = Some(why);
            }
            return;
        };
        let was_front = self.front_index() == ix;
        self.groups.take_outside(inner);
        let inner = self.tabs[inner].tab_id();
        cx.defer_here(w, move |app, w, cx| {
            let Some(ix) = app.diff_index(id) else {
                return;
            };
            app.discard_tab(ix, w, cx);
            let own = app.tabs.iter().position(|tab| tab.tab_id() == inner);
            if let Some(own) = own.filter(|_| was_front) {
                app.activate(own, w, cx);
            }
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_is_kept_if_its_texts_can_be_read_again() {
        let file = |name: &str| {
            let path = std::env::temp_dir().join(name);
            url::Url::from_file_path(path).unwrap().to_string()
        };
        let of = |original: &str, modified: &str| {
            let prepared = Prepared::new("a".into(), "b".into());
            DiffEditor::new("a ↔ b".into(), original.into(), modified.into(), prepared)
        };
        let (a, b) = (file("a"), file("b"));
        let saved = b.replacen("file:", "code-gpui-saved:", 1);
        let index = b.replacen("file:", "code-gpui-index:", 1);
        let clipboard = b.replacen("file:", "code-gpui-clipboard:", 1);
        for original in [&a, &saved, &index] {
            let mut diff = of(original, &b);
            diff.git = Some((std::env::temp_dir().join("b"), false));
            let kept = diff.kept().unwrap();
            let text = serde_json::to_string(&kept).unwrap();
            assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);
            let next = kept.editor(Prepared::new(String::new(), String::new()));
            assert_eq!(
                (next.git.clone(), next.kept()),
                (diff.git.clone(), Some(kept))
            );
        }
        let path = std::env::temp_dir().join("b");
        let kept = of(&saved, &index).kept().unwrap();
        assert_eq!(
            kept.files().collect::<Vec<_>>(),
            std::slice::from_ref(&path)
        );
        assert_eq!(Address::parse(&saved), Some(Address::Saved(path.clone())));
        assert_eq!(
            Address::parse(&index),
            Some(Address::Git(Version::Index, path))
        );
        for original in [clipboard.as_str(), "untitled:Untitled-1", "", "file:///a?b"] {
            assert_eq!(of(original, &b).kept(), None, "{original}");
        }
        let mut diff = of(&a, &b);
        diff.conflict = Some(std::env::temp_dir());
        assert_eq!(diff.kept(), None);
    }

    #[test]
    fn a_side_that_is_not_there_is_empty() {
        let path = std::env::temp_dir().join("b");
        let file = url::Url::from_file_path(&path).unwrap().to_string();
        let index = file.replacen("file:", "code-gpui-index:", 1);
        let new = |addresses: [&String; 2], present, git| {
            let addresses = addresses.map(String::clone);
            Kept::new("b".into(), addresses, present, (git, None))
        };
        let kept = new([&index, &file], [false, true], None);
        assert_eq!(kept.modified, file);
        assert_eq!(
            kept.places(),
            Some([Address::Nothing, Address::File(path.clone())])
        );
        // Git knows itself which version has no file.
        let kept = new([&index, &file], [false, true], Some((path, false)));
        assert_eq!((kept.original, kept.modified), (index, file));
        let first = "code-gpui-commit:/a/b?empty";
        assert_eq!(Address::parse(first), Some(Address::Nothing));
        assert_eq!(Reader::Nothing.read(false).unwrap().0, "");
        assert!(Raw::Nothing.read().unwrap().is_none());
    }
}
