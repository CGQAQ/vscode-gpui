//! Compare two selected rows, the older one on the left.
use super::*;
use crate::workbench::local_history::{self, Entry, Shown};
use anyhow::Context as _;
use source_control::Change;
use std::rc::Rc;

pub(in crate::workbench) const COMPARE: &str = "timeline.compareSelected";

/// A version that the window can read itself.
#[derive(Clone)]
pub(in crate::workbench) enum Version {
    Local(Entry),
    Commit(Box<Revision>),
    /// What is staged, or the file itself.
    Open(Box<Change>),
    /// The extension host has read it.
    Row(Box<host::TimelineText>),
}

/// A comparison that waits for the text of a row of an extension.
pub(super) struct Awaited {
    key: u64,
    other: Version,
    /// The other one is on the left.
    is_newer: bool,
}

impl Version {
    pub(super) fn of(row: &Row) -> Option<Self> {
        Some(match row {
            Row::Local(entry) => Self::Local(entry.clone()),
            Row::Commit(revision) => Self::Commit(Box::new(revision.clone())),
            Row::Open(open) => Self::Open(Box::new(open.change.clone())),
            Row::Provider(_) => return None,
        })
    }

    /// The name of the file and which version of it this is. A commit has
    /// its message, or only the start of its number.
    fn title(&self, short: bool) -> String {
        match self {
            Self::Local(entry) => format!("{} ({})", name(&entry.path), entry.label()),
            Self::Commit(revision) => {
                let (_, file) = revision.paths();
                let what = match short {
                    true => &revision.hash[..8],
                    false => &revision.subject,
                };
                format!("{} ({what})", name(&file))
            }
            Self::Open(change) => {
                let what = match change.staged {
                    true => "Index",
                    false => "Working Tree",
                };
                format!("{} ({what})", name(&change.path))
            }
            Self::Row(row) => format!("{} ({})", row.name, row.label),
        }
    }

    /// The address and the picture.
    fn picture(&self) -> anyhow::Result<(String, Option<media::viewer::Source>)> {
        let hidden = "Cannot show this file path.";
        match self {
            Self::Local(_) | Self::Row(_) => anyhow::bail!("There is only text."),
            Self::Commit(revision) => {
                let (_, file) = revision.paths();
                let uri = commit_uri(&file, &revision.hash).context(hidden)?;
                let [_, source] = revision.pictures()?;
                Ok((uri, source))
            }
            Self::Open(change) => {
                let (_, [_, uri]) = source_control::named(change).context(hidden)?;
                let [_, source] = change.pictures()?;
                Ok((uri, source))
            }
        }
    }
}

struct Side {
    uri: String,
    title: String,
    text: String,
    shown: Option<Shown>,
}

/// The address of a file in a commit.
pub(super) fn commit_uri(file: &Path, hash: &str) -> Option<String> {
    let uri = url::Url::from_file_path(file).ok()?;
    let uri = uri.as_str().replacen("file:", "code-gpui-commit:", 1);
    Some(format!("{uri}?{hash}"))
}

impl Timeline {
    /// What is staged can be something else since somebody chose it.
    pub(super) fn version_now(&self, version: Version) -> Version {
        let Version::Open(change) = &version else {
            return version;
        };
        let now = self.rows.iter().find_map(|row| match row {
            Row::Open(open) if open.change.staged == change.staged => Version::of(row),
            _ => None,
        });
        now.unwrap_or(version)
    }

    pub fn selected_entries(&self) -> Vec<Entry> {
        let rows = self.selection.indices().filter_map(|ix| self.rows.get(ix));
        rows.filter_map(|row| match row {
            Row::Local(entry) => Some(entry.clone()),
            _ => None,
        })
        .collect()
    }

    /// The selected rows when they can be compared, the older one first.
    fn pair(&self) -> Option<(&Row, &Row)> {
        let mut rows = self.selection.indices().map(|ix| self.rows.get(ix));
        // Newer rows are above older ones.
        let (Some(newer), Some(older), None) = (rows.next()?, rows.next()?, rows.next()) else {
            return None;
        };
        let has_version = |row: &Row| !matches!(row, Row::Provider(item) if !item.comparable);
        (has_version(older) && has_version(newer)).then_some((older, newer))
    }

    pub fn comparable(&self) -> bool {
        self.pair().is_some()
    }

    /// Whether the menu of this row offers to compare the selection.
    pub fn comparable_at(&self, index: usize) -> bool {
        self.selection.contains(index) && self.comparable()
    }
}

impl Workbench {
    fn compare_pictures_of(
        &mut self,
        path: PathBuf,
        versions: [Version; 2],
        editor: Option<String>,
        short: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.timeline.id;
        let origin = Origin {
            timeline: Some(path.clone()),
            ..Default::default()
        };
        let read = cx.background_spawn(async move {
            let [older, newer] = versions;
            let title = format!("{} ↔ {}", older.title(short), newer.title(short));
            let (older, newer) = (older.picture()?, newer.picture()?);
            anyhow::Ok(Versions {
                title,
                addresses: [older.0, newer.0],
                sources: [older.1, newer.1],
                origin,
            })
        });
        cx.spawn_in(w, async move |this, cx| {
            let versions = read.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.timeline.id != id || !app.trust.trusted {
                    return;
                }
                match versions {
                    Ok(versions) => {
                        app.show_versions(versions, editor, Default::default(), w, cx);
                    }
                    Err(err) => app.message("error", format!("{} • {err:#}", name(&path)), cx),
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn compare_timeline(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.timeline_target() != self.timeline.target {
            return;
        }
        let Some((older, newer)) = self.timeline.pair() else {
            let text = "Select two entries of the Timeline to compare them.";
            return self.message("info", text, cx);
        };
        let id = self.timeline.id;
        let (key, other, is_newer) = match (older, newer) {
            (Row::Provider(older), Row::Provider(newer)) => {
                let keys = [older.key, newer.key];
                return self.send(json!({"type":"timeline","op":"compare","id":id,"keys":keys}));
            }
            (Row::Provider(row), other) => (row.key, Version::of(other), false),
            (other, Row::Provider(row)) => (row.key, Version::of(other), true),
            (older, newer) => {
                if let (Some(older), Some(newer)) = (Version::of(older), Version::of(newer)) {
                    self.compare_versions([older, newer], false, w, cx);
                }
                return;
            }
        };
        if let Some(other) = other {
            self.timeline.awaited = Some(Awaited {
                key,
                other,
                is_newer,
            });
            self.send(json!({"type":"timeline","op":"read","id":id,"key":key}));
        }
    }

    /// The text of a row of an extension came.
    pub(in crate::workbench) fn compare_with_row(
        &mut self,
        row: host::TimelineText,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let awaited = &mut self.timeline.awaited;
        let is_awaited = |awaited: &mut Awaited| awaited.key == row.key;
        let Some(awaited) = awaited
            .take_if(is_awaited)
            .filter(|_| self.timeline.id == row.id)
        else {
            return;
        };
        if let Some(error) = &row.error {
            return self.message("error", format!("{} • {error}", row.name), cx);
        }
        let row = Version::Row(Box::new(row));
        let versions = match awaited.is_newer {
            true => [awaited.other, row],
            false => [row, awaited.other],
        };
        self.compare_versions(versions, false, w, cx);
    }

    pub(super) fn compare_versions(
        &mut self,
        versions: [Version; 2],
        short: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        // Git doesn't run for a folder that nobody trusts any more.
        let by_git = |version: &Version| matches!(version, Version::Commit(_) | Version::Open(_));
        if versions.iter().any(by_git) && !self.require_trust(cx) {
            return;
        }
        let is_text = versions.iter().any(|version| !by_git(version));
        let editors = match is_text {
            true => Default::default(),
            false => self.page_editors(&path),
        };
        if editors.usual.is_some() || self.compares_images(&path) && !is_text {
            return self.compare_pictures_of(path, versions, editors.usual, short, w, cx);
        }
        let kept = versions.clone();
        let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
        let unsaved = doc.filter(|doc| doc.dirty());
        let unsaved = unsaved.map(|doc| (doc.text.to_string(), doc.format()));
        let store = self.history_for(&path).ok();
        let fallback = self.comparison_encoding(&path);
        let rules = self.diff_rules(&path);
        let encoding = match &versions[1] {
            Version::Row(row) => row.encoding.as_deref(),
            _ => None,
        };
        let encoding = encoding.and_then(document::TextEncoding::parse);
        let id = self.timeline.id;
        let read = move |version: Version| -> anyhow::Result<Side> {
            let title = version.title(short);
            match version {
                Version::Local(entry) => {
                    let store = store.as_ref();
                    let store = store.ok_or_else(|| anyhow::anyhow!("Local history is off."))?;
                    let saved = store.contents(&entry)?;
                    Ok(Side {
                        uri: local_history::uri(&entry)?,
                        title,
                        text: local_history::plain(&saved),
                        shown: Some(store.shown(&entry, &saved)),
                    })
                }
                Version::Commit(revision) => {
                    let (_, file) = revision.paths();
                    let uri = commit_uri(&file, &revision.hash);
                    Ok(Side {
                        uri: uri.ok_or_else(|| anyhow::anyhow!("Cannot show this file path."))?,
                        title,
                        text: local_history::plain(&revision.compare_as(fallback)?.1),
                        shown: None,
                    })
                }
                Version::Row(row) => Ok(Side {
                    uri: row.uri,
                    title,
                    text: local_history::plain(&row.text),
                    shown: None,
                }),
                Version::Open(change) => {
                    let unsaved = unsaved.clone().filter(|_| !change.staged);
                    let named = source_control::named(&change);
                    let (_, [_, uri]) = named.context("Cannot show this file path.")?;
                    Ok(Side {
                        uri,
                        title,
                        text: local_history::plain(&change.compare_as(unsaved, fallback)?.1),
                        shown: None,
                    })
                }
            }
        };
        let model = cx.background_spawn(async move {
            let [older, newer] = versions;
            let (older, newer) = (read(older)?, read(newer)?);
            let prepared = diff::Prepared::with(older.text, newer.text, rules);
            let title = format!("{} ↔ {}", older.title, newer.title);
            anyhow::Ok((title, older.uri, newer.uri, newer.shown, prepared))
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = model.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.timeline.id != id {
                    return;
                }
                match result {
                    Ok((title, older, newer, shown, prepared)) => {
                        let mut editor = diff::DiffEditor::new(title, older, newer, prepared);
                        editor.encoding = encoding.unwrap_or(editor.encoding);
                        editor.history = shown.map(Rc::new);
                        editor.timeline_path = Some(path);
                        app.show_diff(editor, Default::default(), w, cx);
                    }
                    Err(err) if editors.binary.is_some() && is_binary(&err) => {
                        app.compare_pictures_of(path, kept, editors.binary, short, w, cx)
                    }
                    Err(err) => app.message("error", format!("{} • {err:#}", name(&path)), cx),
                }
            });
        })
        .detach();
    }
}
