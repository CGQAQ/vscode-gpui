//! Native, opt-out history for text saves, file moves and individual deletions.
//! Keep both sides of a comparison private until the user commits a restore.
mod store;
use super::*;
use anyhow::{Result, ensure};
use std::rc::Rc;
pub(super) use store::single_file;
pub(super) use store::{Entry, Review};
use store::{Event, Store};

pub(super) const FIND: &str = "workbench.action.localHistory.restoreViaPicker";
pub(super) const RESTORE: &str = "workbench.action.localHistory.restore";
pub(super) const CLEAR: &str = "workbench.action.localHistory.deleteAll";

pub(super) struct ResourceHistory {
    moves: Result<Option<store::Moves>>,
    deleted: Vec<(PathBuf, String)>,
}

impl Entry {
    pub(super) fn description(&self) -> String {
        let action = match self.event {
            Event::BeforeSave => "Before save",
            Event::Saved => "Saved",
            Event::Replaced => "Search and Replace",
            Event::Deleted => "Before deletion",
            Event::BeforeRestore => "Before restore",
        };
        let time = jiff::Timestamp::from_millisecond(self.time)
            .unwrap_or_default()
            .to_zoned(jiff::tz::TimeZone::system());
        format!("{} · {action}", time.strftime("%Y-%m-%d %H:%M:%S"))
    }
}

impl Workbench {
    fn workspace_history(&self) -> Result<Store> {
        ensure!(
            self.trust.trusted,
            "Local history requires a trusted workspace."
        );
        self.check_folder_change()?;
        ensure!(
            self.session.is_some(),
            "This window does not own the workspace session."
        );
        Store::new(&self.workspace.project)
    }

    fn history_store(&self) -> Result<Store> {
        ensure!(
            self.settings.user["workbench.localHistory.enabled"] != false,
            "Local history is disabled in user settings."
        );
        self.workspace_history()
    }

    // Deleting previously recorded versions must still work after opting out.
    pub(super) fn clear_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (versions, store) = match self.workspace_history().and_then(|s| Ok((s.list()?, s))) {
            Ok(snapshot) => snapshot,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        if versions.is_empty() {
            return self.message("info", "This workspace has no local history.", cx);
        }
        let detail = format!(
            "This permanently deletes {} saved versions for this workspace. Files on disk and Git history will stay unchanged.",
            versions.len()
        );
        let confirm = w.prompt(
            PromptLevel::Warning,
            "Delete all local history for this workspace?",
            Some(&detail),
            &["Cancel", "Delete All"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(confirm.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                let result = app
                    .workspace_history()
                    .and_then(|current| current.clear(&store, &versions));
                if let Err(err) = result {
                    return app.message("warn", err.to_string(), cx);
                }
                app.close_history(w, cx);
                app.message("info", "Deleted local history for this workspace.", cx);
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
            if matches!(&self.tabs[ix], Tab::Diff(diff, _) if diff.history.is_some()) {
                self.remove(ix, w, cx);
            }
        }
    }

    fn history_enabled(&self, path: &Path) -> bool {
        let Some(folder) = self.workspace.project.folder(path) else {
            return false;
        };
        let key = "workbench.localHistory.exclude";
        self.settings
            .at(Some(path), "workbench.localHistory.enabled", "")
            != false
            && [
                &self.settings.user[key],
                &self.settings.workspace[key],
                self.settings.at(Some(path), key, ""),
            ]
            .into_iter()
            .all(|rules| !store::excluded(&folder.path, path, rules))
    }

    fn history_size_allowed(&self, path: &Path, size: usize) -> bool {
        let key = "workbench.localHistory.maxFileSize";
        [
            &self.settings.user[key],
            &self.settings.workspace[key],
            self.settings.at(Some(path), key, ""),
        ]
        .into_iter()
        .filter_map(Value::as_u64)
        .all(|limit| size as u64 <= limit.saturating_mul(1024))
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
            || !self.history_size_allowed(path, new.original.len())
            || old.is_some_and(|prev| !self.history_size_allowed(path, prev.original.len()))
        {
            return Ok(());
        }
        let Ok(store) = self.history_store() else {
            return Ok(());
        };
        let mut versions = vec![];
        if let Some(old) = old
            && old.encoding == document::Encoding::Utf8
        {
            versions.push((Event::BeforeSave, old.original.as_ref()));
        }
        let event = match self.saves.replaced {
            true => Event::Replaced,
            false => Event::Saved,
        };
        versions.push((event, new.original.as_ref()));
        store.record(path, &versions)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn history_texts(&self, path: &Path) -> Result<Vec<String>> {
        let store = self.history_store()?;
        let entries = store.list()?.into_iter();
        entries
            .filter(|entry| entry.path == path)
            .map(|entry| Ok(store.review(entry)?.2))
            .collect()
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
            && let Ok(store) = self.history_store()
            && let Err(err) = store.record(path, &[(Event::Deleted, &text)])
        {
            self.log(format!("Could not add local history entry. {err}"));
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
        let result = plan.and_then(|plan| {
            let Some(plan) = plan else { return Ok(0) };
            let mut policy = std::collections::HashMap::new();
            self.history_store()?.finish_moves(plan, |path, size| {
                *policy
                    .entry(path.to_owned())
                    .or_insert_with(|| self.history_enabled(path))
                    && self.history_size_allowed(path, size)
            })
        });
        match result {
            Ok(0) => {}
            Ok(count) => self.log(format!(
                "Local history left {count} versions under their former names. Check the previous paths."
            )),
            Err(err) => self.log(format!("Could not move local history. {err}")),
        }
    }

    fn history_visible(&self, entry: &Entry) -> bool {
        entry.locations().all(|p| self.history_enabled(p))
    }

    pub(super) fn find_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.history_store().and_then(|store| store.list()) {
            Err(err) => self.message("warn", err.to_string(), cx),
            Ok(mut entries) => {
                entries.retain(|e| self.history_visible(e));
                if entries.is_empty() {
                    return self.message(
                        "info",
                        "No local history yet. Save a workspace text file to record an entry.",
                        cx,
                    );
                }
                self.pick(Picker::LocalHistory(entries), w, cx);
            }
        }
    }

    pub(super) fn preview_history(&mut self, entry: Entry, w: &mut Window, cx: &mut Context<Self>) {
        if !self.history_visible(&entry) {
            return;
        }
        let store = match self.history_store() {
            Ok(store) => store,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        let revision = self.folder_changes.revision;
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        let rules = self.diff_rules(&entry.path);
        let task = cx.background_spawn(async move {
            let (review, before, saved) = store.review(entry)?;
            anyhow::Ok((review, diff::Prepared::with(before, saved, rules)))
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Ok(current) = app.history_store() else {
                    return;
                };
                if revision != app.folder_changes.revision {
                    return;
                }
                let (review, model) = match result {
                    Ok(pair) => pair,
                    Err(err) => {
                        return app.message(
                            "warn",
                            format!("Cannot review local history. {err}"),
                            cx,
                        );
                    }
                };
                let file = &review.entry.path;
                if !app.history_visible(&review.entry) || !current.contains(&review) {
                    return;
                }
                // Neither URI resolves through the file service or exposes history
                // bytes as a live document to extensions.
                let title = format!("{} · Local History", name(file));
                let mut editor = diff::DiffEditor::new(
                    title,
                    format!("code-gpui-history:/disk/{}", app.version),
                    format!("code-gpui-history:/entry/{}", app.version),
                    model,
                );
                editor.history = Some(Rc::new(review));
                let placement = host::Placement {
                    preview: Some(false),
                    background: app.tabs.get(app.active).map(Tab::tab_id) != active,
                    ..Default::default()
                };
                app.show_diff(editor, placement, w, cx);
            });
        })
        .detach();
    }

    fn history_review(&self, version: Option<u64>) -> Option<Rc<Review>> {
        let Tab::Diff(editor, _) = self.tabs.get(self.active)? else {
            return None;
        };
        if version.is_some_and(|v| v != editor.version) {
            return None;
        }
        editor.history.clone()
    }

    fn restore_ready(&self, entry: &Entry, cx: &gpui::App) -> Result<Store> {
        let path = &entry.path;
        let store = self.history_store()?;
        ensure!(
            self.history_visible(entry),
            "Local history is disabled for this file."
        );
        ensure!(
            !self.folder_changes.pending
                && !self.explorer.busy()
                && !self.search.applying
                && !self.changing_files(),
            "Finish pending file operations before restoring."
        );
        ensure!(
            self.notebook_index(path).is_none(),
            "Close the notebook before restoring."
        );
        for tab in self.tabs.iter().filter(|tab| tab.path() == Some(path)) {
            let stable = matches!(tab, Tab::Doc(_) | Tab::Linked(_))
                && !tab.dirty()
                && tab.editor().is_some_and(|editor| {
                    let state = editor.read(cx);
                    !state.is_composing()
                        && self
                            .index(path)
                            .and_then(|ix| self.tabs[ix].doc())
                            .is_some_and(|doc| doc.text == state.value())
                });
            ensure!(
                stable,
                "Save or close all editors for this file before restoring."
            );
        }
        Ok(store)
    }

    pub(super) fn ask_restore(
        &mut self,
        version: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.history_review(version) else {
            return self.message("info", "Select a local history comparison first.", cx);
        };
        let path = &review.entry.path;
        match self.restore_ready(&review.entry, cx) {
            Err(err) => return self.message("warn", err.to_string(), cx),
            Ok(store) if !store.contains(&review) => {
                return self.message(
                    "warn",
                    "History entry moved or expired. Review it again.",
                    cx,
                );
            }
            Ok(_) => {}
        }
        if review.unchanged {
            return self.message("info", "This entry already matches the file on disk.", cx);
        }
        let action = if review.exists() {
            "Replace the current file. Its previous contents will be kept in local history."
        } else {
            "Recreate the deleted file at the path shown above."
        };
        let detail = format!(
            "{}\n{} · {}\n{action}",
            path.display(),
            review.entry.description(),
            review.format
        );
        let ask = w.prompt(
            PromptLevel::Warning,
            "Restore this local history entry?",
            Some(&detail),
            &["Cancel", "Restore"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(ask.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if let Err(err) = app.commit_restore(&review, w, cx) {
                    app.message("warn", format!("File not restored. {err}"), cx);
                }
            });
        })
        .detach();
    }

    fn commit_restore(
        &mut self,
        review: &Rc<Review>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            self.history_review(None)
                .is_some_and(|r| Rc::ptr_eq(&r, review)),
            "Comparison changed. Review again."
        );
        let path = &review.entry.path;
        ensure!(
            self.history_size_allowed(path, review.current_size()),
            "The current file exceeds your local history limit. Increase the limit before restoring."
        );
        let saved = self.restore_ready(&review.entry, cx)?.restore(review)?;
        self.workspace.refresh();
        self.workspace.reveal(path);
        if let Some(ix) = self.index(path) {
            self.cancel_save(path);
            self.reload_encoded(ix, saved, w, cx);
        }
        self.remove(self.active, w, cx);
        self.open_file_as(
            path,
            None,
            false,
            host::Placement {
                preview: Some(false),
                ..Default::default()
            },
            w,
            cx,
        );
        self.refresh_git(cx);
        self.message(
            "info",
            format!("Restored {} from local history.", name(path)),
            cx,
        );
        Ok(())
    }
}
