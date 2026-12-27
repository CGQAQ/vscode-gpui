use super::*;
use repository::partial::Operation;

fn action(id: &str) -> Option<(Operation, bool)> {
    Some(match id {
        "git.stageChange" | "git.diff.stageHunk" => (Operation::Stage, false),
        "git.unstageChange" => (Operation::Unstage, false),
        "git.revertChange" => (Operation::Revert, false),
        "git.stageSelectedRanges" | "git.diff.stageSelection" => (Operation::Stage, true),
        "git.unstageSelectedRanges" => (Operation::Unstage, true),
        "git.revertSelectedRanges" => (Operation::Revert, true),
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    action(id).is_some()
        || matches!(
            id,
            "git.selectNextChangedLine" | "git.selectPreviousChangedLine"
        )
}

struct Request {
    version: u64,
    review: PartialReview,
    selection: diff::Selection,
    operation: Operation,
    line: bool,
}

impl Workbench {
    /// The folder of a comparison, if Git can take parts of its text.
    fn partial_root<'a>(&'a self, editor: &'a diff::DiffEditor) -> Option<&'a Path> {
        if let Some(review) = &editor.partial {
            return Some(&review.root);
        }
        let (path, _) = editor.git.as_ref().filter(|_| editor.unsaved)?;
        self.repository_of(path)
    }

    pub(in crate::workbench) fn partial_available(&self, id: &str) -> bool {
        if !handles(id) {
            return true;
        }
        let Some(Tab::Diff(editor, _)) = self.front_tab() else {
            return false;
        };
        let Some(root) = self.partial_root(editor) else {
            return false;
        };
        let review = editor.partial.as_ref();
        let staged = review.is_some_and(|review| review.change.staged);
        self.git_may_run()
            && self.reaches(root)
            && match action(id) {
                None => editor.selection(false).is_some(),
                Some((op, line)) => {
                    staged == (op == Operation::Unstage) && editor.selection(line).is_some()
                }
            }
    }

    fn partial_ready(&mut self, request: &Request, cx: &mut Context<Self>) -> bool {
        let review = &request.review;
        let path = &review.change.path;
        if !self.require_git(cx)
            || self.git_commit.running
            || self.folder_changes.pending
            || review.root != self.git_root()
            || !self.git.changes.contains(&review.change)
            || !matches!(self.front_tab(), Some(Tab::Diff(editor, _))
                if editor.version == request.version
                && editor.selection(request.line).is_some_and(|s| s.same(&request.selection)))
        {
            self.message(
                "warn",
                "Git comparison changed. Reopen it and select the changes again.",
                cx,
            );
            return false;
        }
        if request.operation == Operation::Unstage {
            return true;
        }
        let doc = self.index(path).and_then(|i| self.tabs[i].doc());
        let clean = self
            .tabs
            .iter()
            .filter(|t| t.path() == Some(path))
            .all(|tab| {
                matches!(tab, Tab::Doc(_) | Tab::Linked(_))
                    && !tab.dirty()
                    && tab.editor().is_some_and(|editor| {
                        let state = editor.read(cx);
                        !state.is_composing()
                            && doc.is_some_and(|doc| {
                                let original = doc.saved.original.as_ref();
                                doc.text == state.value()
                                    && !doc.disk_warning
                                    && original.strip_prefix('\u{feff}').unwrap_or(original)
                                        == request.selection.sides().1
                            })
                    })
            });
        if !clean
            || self.notebook_index(path).is_some()
            || self.explorer.busy()
            || self.search.applying
            || self.changing_files()
        {
            self.message(
                "warn",
                "Finish file operations and save or close editors for this file first.",
                cx,
            );
            return false;
        }
        true
    }

    pub(in crate::workbench) fn partial_command(
        &mut self,
        id: &str,
        version: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.partial_available(id) || self.git_update.is_some() || self.git_commit.running {
            return;
        }
        let Some(Tab::Diff(editor, _)) = self.front_tab() else {
            return;
        };
        if version.is_some_and(|v| v != editor.version) {
            return;
        }
        let root = self.partial_root(editor).map(Path::to_owned);
        if !root.is_some_and(|root| self.enter_root(&root, w, cx)) {
            return;
        }
        let Some(Tab::Diff(editor, _)) = self.front_tab() else {
            return;
        };
        let Some((operation, line)) = action(id) else {
            editor.select_line(id == "git.selectNextChangedLine");
            editor.follow_chosen(cx);
            cx.notify();
            return;
        };
        let Some(review) = editor.partial.clone() else {
            return self.take_unsaved(operation, line, w, cx);
        };
        let request = Request {
            version: editor.version,
            review,
            selection: editor.selection(line).unwrap(),
            operation,
            line,
        };
        if !self.partial_ready(&request, cx) {
            return;
        }
        let path = request.review.change.path.clone();
        let prompt = (operation == Operation::Revert).then(|| {
            let detail = format!("{}\n{}\nReplace only this change on disk with the index version. Staged changes will be kept.",
                crate::remote::label(&path).escape_debug(), request.selection.description(false));
            w.ask(PromptLevel::Warning, if line && request.selection.is_long() { "Revert selected lines?" } else if line { "Revert selected line?" } else { "Revert current hunk?" },
                Some(&detail), &["Cancel","Revert"], cx)
        });
        self.git_update = Some(path.clone());
        self.git_task = None;
        cx.spawn_in(w, async move |this, cx| {
            if let Some(prompt) = prompt {
                let yes = matches!(prompt.await, Ok(1));
                let approved = this.update(cx, |app, cx| {
                    if yes && app.partial_ready(&request, cx) { return true; }
                    app.git_update = None;
                    cx.notify();
                    false
                });
                if !matches!(approved, Ok(true)) { return; }
            }
            let review = request.review.clone();
            let selection = request.selection.clone();
            let result = cx.background_spawn(async move { review.prepare(&selection, operation) }).await;
            let mut result = Some(result);
            let mut published = None;
            if crate::remote::is(&path) {
                // The window can't wait for another computer.
                let ready = this.update(cx, |app, cx| app.partial_ready(&request, cx));
                if let Some(result) = result.take_if(|_| matches!(ready, Ok(true))) {
                    let publish = async move { result.and_then(|update| update.publish()) };
                    published = Some(cx.background_spawn(publish).await);
                }
            }
            let published = this.update_here(cx, |app, w, cx| {
                cx.notify();
                let is_done = published.is_some();
                if !is_done && (crate::remote::is(&path) || !app.partial_ready(&request, cx)) {
                    return false;
                }
                let publish = || result.map(|result| result.and_then(|update| update.publish()));
                let Some(done) = published.or_else(publish) else {
                    return false;
                };
                match done {
                    Err(err) => {
                        app.message("warn", format!("Git changes not applied. {err}"), cx);
                        false
                    }
                    Ok(saved) => {
                        if let Some((before, saved)) = saved {
                            if let Err(err) = app.history_saved(&path, Some(&before), &saved) {
                                app.log(format!("Could not update local history. {err}"));
                            }
                            // Somebody can have typed there meanwhile.
                            let ix = app.index(&path);
                            if let Some(ix) = ix.filter(|&ix| !is_done || !app.tabs[ix].dirty()) {
                                app.cancel_save(&path);
                                app.reload_encoded(ix, saved, w, cx);
                            }
                            app.workspace.refresh();
                            app.refresh_timeline(false, cx);
                        }
                        true
                    }
                }
            });
            let root = request.review.root.clone();
            let reading = this.read_with(cx, |app, _| app.reading(&root)).unwrap_or_default();
            let git = cx.background_spawn(async move { Repository::load_as(&root, reading) }).await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                if request.review.root != app.git_root() || !app.require_git(cx) { return; }
                app.git = git;
                app.update_git_lists(cx);
                app.send(json!({"type":"gitUpdated"}));
                app.refresh_git_gutters(cx);
                app.sync_blame(true, cx);
                if !matches!(published, Ok(true)) || app.git.error.is_some() ||
                    !matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.version == request.version) {
                    return;
                }
                app.compare_again(request.version, w, cx);
            });
        }).detach();
        cx.notify();
    }

    /// Git has other texts now for the comparison in front.
    pub(super) fn compare_again(&mut self, version: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Diff(editor, _)) = self.front_tab() else {
            return;
        };
        let Some((path, staged)) = editor.git.as_ref().filter(|_| editor.version == version) else {
            return;
        };
        let same = |change: &&Change| change.path == *path && change.staged == *staged;
        if let Some(change) = self.git.changes.iter().find(same).cloned() {
            self.load_comparison(change, Some(version), false, w, cx);
        } else if !self.has_changes(self.front_index()) {
            self.remove(self.active, w, cx);
        } else {
            // Only the text in the editor still has changes.
            let (path, root) = (path.clone(), self.git_root().to_owned());
            let fallback = self.comparison_encoding(&path);
            let work = async move { Repository::gutter_base(&root, &path, fallback) };
            let work = cx.background_spawn(work);
            cx.spawn(async move |this, cx| {
                if let Ok(staged) = work.await {
                    let _ = this.update(cx, |app, cx| app.staged_again(version, staged, cx));
                }
            })
            .detach();
        }
    }
}
