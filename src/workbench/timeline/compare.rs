//! Compare two selected rows, the older one on the left.
use super::*;
use crate::workbench::local_history::{self, Entry, Shown};
use std::rc::Rc;

pub(in crate::workbench) const COMPARE: &str = "timeline.compareSelected";

/// A version that the window can read itself.
enum Version {
    Local(Entry),
    Commit(Box<Revision>),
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
        let provider = |row: &Row| match row {
            Row::Provider(item) => Some(item.comparable),
            _ => None,
        };
        match (provider(older), provider(newer)) {
            (Some(true), Some(true)) | (None, None) => Some((older, newer)),
            _ => None,
        }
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
    pub(in crate::workbench) fn compare_timeline(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) || self.timeline_target() != self.timeline.target {
            return;
        }
        let Some((older, newer)) = self.timeline.pair() else {
            let text = "Select two entries of the Timeline to compare them.";
            return self.message("info", text, cx);
        };
        if let (Row::Provider(older), Row::Provider(newer)) = (older, newer) {
            let keys = [older.key, newer.key];
            let id = self.timeline.id;
            return self.send(json!({"type":"timeline","op":"compare","id":id,"keys":keys}));
        }
        let version = |row: &Row| match row {
            Row::Local(entry) => Some(Version::Local(entry.clone())),
            Row::Commit(revision) => Some(Version::Commit(Box::new(revision.clone()))),
            Row::Provider(_) => None,
        };
        let (Some(older), Some(newer)) = (version(older), version(newer)) else {
            return;
        };
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        let store = self.history_for(&path).ok();
        let fallback = self.comparison_encoding(&path);
        let rules = self.diff_rules(&path);
        let id = self.timeline.id;
        let read = move |version: Version| -> anyhow::Result<Side> {
            match version {
                Version::Local(entry) => {
                    let store = store.as_ref();
                    let store = store.ok_or_else(|| anyhow::anyhow!("Local history is off."))?;
                    let saved = store.contents(&entry)?;
                    Ok(Side {
                        uri: local_history::uri(&entry)?,
                        title: format!("{} ({})", name(&entry.path), entry.label()),
                        text: local_history::plain(&saved),
                        shown: Some(store.shown(&entry, &saved)),
                    })
                }
                Version::Commit(revision) => {
                    let (_, file) = revision.paths();
                    let uri = commit_uri(&file, &revision.hash);
                    Ok(Side {
                        uri: uri.ok_or_else(|| anyhow::anyhow!("Cannot show this file path."))?,
                        title: format!("{} ({})", name(&file), revision.subject),
                        text: local_history::plain(&revision.compare_as(fallback)?.1),
                        shown: None,
                    })
                }
            }
        };
        let model = cx.background_spawn(async move {
            let (older, newer) = (read(older)?, read(newer)?);
            let prepared = diff::Prepared::with(older.text, newer.text, rules);
            let title = format!("{} ↔ {}", older.title, newer.title);
            anyhow::Ok((title, older.uri, newer.uri, newer.shown, prepared))
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = model.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if app.timeline.id != id || !app.trust.trusted {
                    return;
                }
                match result {
                    Ok((title, older, newer, shown, prepared)) => {
                        let mut editor = diff::DiffEditor::new(title, older, newer, prepared);
                        editor.history = shown.map(Rc::new);
                        editor.timeline_path = Some(path);
                        app.show_diff(editor, Default::default(), w, cx);
                    }
                    Err(err) => app.message("error", format!("{} • {err:#}", name(&path)), cx),
                }
            });
        })
        .detach();
    }
}
