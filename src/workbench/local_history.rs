//! Native, opt-out history for text saves, file moves and individual deletions.
//! Keep both sides of a comparison private until the user commits a restore.
mod deleted;
mod look;
mod menu;
mod open;
mod settings;
mod store;
mod there;
use super::*;
use crate::workbench::locale::say;
use anyhow::{Context as _, Result, ensure};
pub(super) use menu::{HistoryCommand, Menu, handles};
pub(super) use open::{Shown, With, bar, is_entry, plain, uri};
pub(super) use settings::preferences;
use std::{cell::Cell, rc::Rc};
pub(super) use store::{Entry, single_file};
use store::{Event, Limits, Review, Store};

pub(super) const FIND: &str = "workbench.action.localHistory.restoreViaPicker";
pub(super) const RESTORE: &str = "workbench.action.localHistory.restore";
pub(super) const RESTORE_SHOWN: &str = "workbench.action.localHistory.restoreViaEditor";
pub(super) const CREATE: &str = "workbench.action.localHistory.create";
pub(super) const CLEAR: &str = "workbench.action.localHistory.deleteAll";
/// Codicon circle-outline.
pub(super) const GLYPH: char = '\u{eabc}';

/// What the window knows about its entries.
pub(super) struct Memory {
    /// Another number after every change of the entries.
    pub revision: Cell<u64>,
    /// The entry of Select for Compare.
    pub compared: Option<Entry>,
    /// The entry that gets a new name in the Timeline.
    pub edit: Option<Entry>,
    pub input: Entity<InputState>,
    /// The entry that opens now. Another one takes its place.
    opening: Option<gpui::Task<()>>,
    look: look::Look,
}

pub(super) struct ResourceHistory {
    moves: Result<Option<store::Moves>>,
    deleted: Vec<(PathBuf, String)>,
}

impl Entry {
    /// The name that the user gave, or what happened.
    pub(super) fn label(&self) -> &str {
        if let Some(name) = &self.name {
            return name;
        }
        match self.event {
            Event::BeforeSave => "Before Save",
            Event::Saved => say("File Saved"),
            Event::Replaced => say("Search and Replace"),
            Event::Deleted => "Before Deletion",
            Event::BeforeRestore => "Before Restore",
            Event::Created => "Local History Entry",
            Event::Restored => say("File Restored"),
            Event::Moved => say("File Moved"),
            Event::Renamed => say("File Renamed"),
        }
    }

    pub(super) fn date(&self) -> String {
        let time = jiff::Timestamp::from_millisecond(self.time)
            .unwrap_or_default()
            .to_zoned(jiff::tz::TimeZone::system());
        time.strftime("%B %-d, %Y at %-I:%M %p").to_string()
    }

    pub(super) fn tooltip(&self) -> String {
        let note = self.note.as_ref().map(|note| format!(" ({note})"));
        let (date, label) = (self.date(), self.label());
        format!("{date} • {label}{}", note.unwrap_or_default())
    }
}

impl Workbench {
    fn history_store(&self) -> Result<Store> {
        ensure!(
            self.settings.get("workbench.localHistory.enabled", "") != false,
            "Local history is disabled in the settings."
        );
        Store::new(&self.workspace.project)
    }

    /// Each workspace had entries of its own once. Bring them to the others.
    pub(super) fn adopt_history(&self, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let (Ok(store), Ok(old)) = (Store::new(project), project.profile()) else {
            return;
        };
        let adopt = cx.background_spawn(async move { store.adopt(&old.with_extension("history")) });
        cx.spawn(async move |this, cx| {
            let result = adopt.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(0) => {}
                Ok(_) => {
                    app.history_changed();
                    cx.notify();
                }
                Err(err) => app.log(format!("Could not take over local history. {err}")),
            });
        })
        .detach();
    }

    /// The store with the limits for one file.
    pub(super) fn history_for(&self, path: &Path) -> Result<Store> {
        let mut store = self.history_store()?;
        store.limits = self.history_limits(path);
        Ok(store)
    }

    fn history_limits(&self, path: &Path) -> Limits {
        let number = |key: &str, usual: f64| {
            let value = self.settings.at(Some(path), key, "").as_f64();
            value.unwrap_or(usual).max(0.)
        };
        let window = number("workbench.localHistory.mergeWindow", 10.);
        Limits {
            file: number("workbench.localHistory.maxFileEntries", 50.) as usize,
            merge: (window * 1000.) as i64,
        }
    }

    /// Lists and the Timeline read the entries again.
    pub(super) fn history_changed(&self) {
        let revision = &self.local_history.revision;
        revision.set(revision.get().wrapping_add(1));
    }

    // Deleting previously recorded versions must still work after opting out.
    pub(super) fn clear_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let every = |app: &Self| Store::new(&app.workspace.project).and_then(|store| store.all());
        let entries = match every(self) {
            Ok(entries) => entries,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        if entries.is_empty() {
            return self.message("info", "There is no local history.", cx);
        }
        let detail = format!(
            "This action is irreversible!\n{} entries of all workspaces are deleted. The files stay as they are.",
            entries.len()
        );
        let confirm = w.ask(
            PromptLevel::Warning,
            "Do you want to delete all entries of all files in local history?",
            Some(&detail),
            &["Cancel", "Delete All"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(confirm.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let result =
                    Store::new(&app.workspace.project).and_then(|store| store.clear(&entries));
                if let Err(err) = result {
                    return app.message("warn", err.to_string(), cx);
                }
                app.local_history.compared = None;
                app.history_changed();
                app.close_history(w, cx);
                app.message("info", "Deleted local history.", cx);
            });
        })
        .detach();
    }

    pub(super) fn close_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.picker, Some(Picker::LocalHistory(_))) {
            self.dismiss(w, cx);
            self.choices.clear();
        }
        for ix in (0..self.tabs.len()).rev() {
            let shown = match &self.tabs[ix] {
                Tab::Diff(diff, _) => is_entry(&diff.original) || is_entry(&diff.modified),
                Tab::Virtual(doc) => is_entry(&doc.uri),
                _ => false,
            };
            if shown {
                self.remove(ix, w, cx);
            }
        }
    }

    fn history_enabled(&self, path: &Path) -> bool {
        let folder = self.workspace.project.folder(path);
        // Outside of all folders a pattern starts at the drive.
        let start = || match crate::remote::is(path) {
            true => crate::remote::beside(path, "/"),
            false => path.ancestors().last().map(Path::to_owned),
        };
        let Some(root) = folder.map(|folder| folder.path.clone()).or_else(start) else {
            return false;
        };
        let key = "workbench.localHistory.exclude";
        let rules = self.settings.whole(Some(path), key, "");
        let on = self
            .settings
            .at(Some(path), "workbench.localHistory.enabled", "")
            != false;
        on && !store::excluded(&root, path, &rules)
    }

    fn history_size_allowed(&self, path: &Path, size: usize) -> bool {
        let key = "workbench.localHistory.maxFileSize";
        let limit = self.settings.at(Some(path), key, "").as_f64();
        size as f64 <= limit.unwrap_or(256.) * 1024.
    }

    // This runs only after a successful save. A failed history write cannot
    // change the outcome of the document save or mark the editor dirty.
    pub(super) fn history_saved(
        &self,
        path: &Path,
        old: Option<&document::FileContents>,
        new: &document::FileContents,
    ) -> Result<()> {
        if !self.history_enabled(path)
            || new.encoding != document::Encoding::Utf8
            || new.raw.is_some()
            || !self.history_size_allowed(path, new.original.len())
            || old.is_some_and(|prev| !self.history_size_allowed(path, prev.original.len()))
        {
            return Ok(());
        }
        let Ok(store) = self.history_for(path) else {
            return Ok(());
        };
        let mut versions = vec![];
        if let Some(old) = old
            && old.encoding == document::Encoding::Utf8
            && old.raw.is_none()
        {
            versions.push((Event::BeforeSave, old.original.as_ref()));
        }
        let event = match self.saves.replaced {
            true => Event::Replaced,
            false => Event::Saved,
        };
        versions.push((event, new.original.as_ref()));
        store.record(path, &versions)?;
        self.history_changed();
        Ok(())
    }

    #[cfg(feature = "smoke")]
    pub(super) fn history_texts(&self, path: &Path) -> Result<Vec<String>> {
        let store = self.history_for(path)?;
        let entries = store.entries(path)?;
        entries.iter().map(|entry| store.contents(entry)).collect()
    }

    pub(super) fn deleted_snapshot(&self, path: &Path, stamp: document::Stamp) -> Option<String> {
        if !self.history_enabled(path) {
            return None;
        }
        self.history_store()
            .ok()?
            .before_delete(path, stamp)
            .filter(|text| self.history_size_allowed(path, text.len()))
    }

    pub(super) fn history_deleted(&mut self, path: &Path, snapshot: Option<String>) {
        if let Some(text) = snapshot
            && self.history_enabled(path)
            && self.history_size_allowed(path, text.len())
            && let Ok(store) = self.history_for(path)
        {
            if let Err(err) = store.record(path, &[(Event::Deleted, &text)]) {
                self.log(format!("Could not add local history entry. {err}"));
            }
            self.history_changed();
        }
    }

    pub(super) fn plan_history_moves(
        &self,
        pairs: &[(&Path, &Path)],
    ) -> Result<Option<store::Moves>> {
        let Ok(store) = self.history_store() else {
            return Ok(None);
        };
        store.plan_moves(pairs, |path| self.history_enabled(path))
    }

    // Capture disk bytes only after document validation. Dropping this value
    // on rollback leaves the private index and its blobs untouched. Pending
    // text edits still go through history_saved when the editor is saved.
    pub(super) fn plan_resource_history(
        &self,
        plan: &workspace::resource::Plan,
    ) -> ResourceHistory {
        let moves = match self.history_store() {
            Ok(store) => store.plan_resource_moves(plan, |path| self.history_enabled(path)),
            Err(_) => Ok(None),
        };
        let deleted = plan
            .deleted
            .iter()
            .filter_map(|path| {
                let text = self.deleted_snapshot(path, plan.original_stamp(path)?)?;
                Some((path.clone(), text))
            })
            .collect();
        ResourceHistory { moves, deleted }
    }

    pub(super) fn finish_resource_history(&mut self, history: ResourceHistory) {
        // Retarget the original index before publishing deletion backups. A
        // replaced destination must retain a version of its previous bytes.
        self.finish_history_moves(history.moves);
        for (path, text) in history.deleted {
            self.history_deleted(&path, Some(text));
        }
    }

    pub(super) fn finish_history_moves(&mut self, plan: Result<Option<store::Moves>>) {
        self.move_history(plan);
    }

    /// Returns the files that are on another computer now. Their entries about
    /// the move need the texts from there.
    fn move_history(&mut self, plan: Result<Option<store::Moves>>) -> Vec<(PathBuf, PathBuf)> {
        let mut far = vec![];
        let result = plan.and_then(|plan| {
            let Some(plan) = plan else { return Ok(0) };
            let mut policy = std::collections::HashMap::new();
            let store = self.history_store()?;
            let pairs = plan.pairs();
            let left = store.finish_moves(plan, |path, size| {
                *policy
                    .entry(path.to_owned())
                    .or_insert_with(|| self.history_enabled(path))
                    && self.history_size_allowed(path, size)
            })?;
            self.history_changed();
            let here;
            (far, here) = (pairs.into_iter()).partition(|(_, to)| crate::remote::is(to));
            store.mark_moves(&here, |path| self.history_limits(path).file)?;
            Ok(left)
        });
        match result {
            Ok(0) => {}
            Ok(count) => self.log(format!(
                "Local history left {count} versions under their former names. Check the previous paths."
            )),
            Err(err) => self.log(format!("Could not move local history. {err}")),
        }
        far
    }

    pub(super) fn history_visible(&self, entry: &Entry) -> bool {
        entry.locations().all(|p| self.history_enabled(p))
    }
}
