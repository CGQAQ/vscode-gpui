use super::*;

enum Update {
    Git(Box<repository::partial::Update>),
    Draft(Draft),
    Local(local::Pending),
}

/// What happens to a result.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Goal {
    /// The conflict is resolved with it.
    Complete,
    /// It is written into the file, and the conflict stays in Git.
    Save,
}

type Saved = (Option<document::FileContents>, document::FileContents);
impl Review {
    fn prepare(&self, text: &str, choice: Option<Side>, goal: Goal) -> anyhow::Result<Update> {
        Ok(match self {
            Self::Git(review) if goal == Goal::Save => Update::Draft(review.prepare_draft(text)?),
            Self::Git(review) => Update::Git(Box::new(review.prepare_choice(text, choice)?)),
            Self::Local(review) if choice.is_none() => Update::Local(review.prepare(text)?),
            Self::Local(_) => anyhow::bail!("A local merge has no Git sides to stage."),
        })
    }

    fn publish(&self, update: Update) -> anyhow::Result<Option<Saved>> {
        match (self, update) {
            (Self::Git(review), Update::Git(git)) => Ok(git
                .publish()?
                .map(|(old, new)| (review.stamp().map(|_| old), new))),
            (Self::Git(review), Update::Draft(draft)) => {
                let (old, new) = review.publish_draft(draft)?;
                Ok(Some((review.stamp().map(|_| old), new)))
            }
            (Self::Local(review), Update::Local(local)) => review.publish(local).map(Some),
            _ => anyhow::bail!("The merge target changed."),
        }
    }
}

pub(super) const UNREADY: &str =
    "Close split views, finish typing and keep the original encoding and line endings.";

impl Document {
    pub(super) fn has_first_format(&self) -> bool {
        self.saved.format() == self.format() && self.saved.crlf == self.crlf
    }
}

impl Workbench {
    pub(super) fn merge_target_ready(&mut self, review: &Review, cx: &mut Context<Self>) -> bool {
        // Git operations require the trusted, selected repository. A local
        // --merge only performs the same explicit file I/O as Open and Save.
        let allowed = match review {
            Review::Git(git) => self.require_git(cx) && self.git_root() == git.root(),
            Review::Local(_) => true,
        };
        let path = review.path();
        let clean = |p: &Path| {
            self.notebook_index(p).is_none()
                && self.search_file_index(p).is_none()
                && self
                    .tabs
                    .iter()
                    .filter(|tab| tab.path() == Some(p))
                    .all(|tab| {
                        matches!(tab, Tab::Doc(_) | Tab::Linked(_))
                            && !tab.dirty()
                            && tab.editor().is_some_and(|e| {
                                let editor = e.read(cx);
                                !editor.is_composing()
                                    && self
                                        .index(p)
                                        .and_then(|ix| self.tabs[ix].doc())
                                        .is_some_and(|doc| {
                                            !doc.disk_warning
                                                && doc.text == editor.value()
                                                && match review {
                                                    Review::Git(git) => {
                                                        git.stamp().is_some()
                                                            && doc.saved.stamp == git.stamp()
                                                            && doc.saved.original.as_ref()
                                                                == git.original()
                                                    }
                                                    Review::Local(local) if p == path => {
                                                        local.original().is_some_and(|raw| {
                                                            doc.saved.matches_original(
                                                                raw,
                                                                document::Encoding::Utf8,
                                                            )
                                                        })
                                                    }
                                                    Review::Local(local) => {
                                                        local.input_matches(p, doc)
                                                    }
                                                }
                                        })
                            })
                    })
        };
        let inputs = match review {
            Review::Git(git) => git.rename.as_ref().is_none_or(|group| {
                self.notebook_index(&group.source).is_none()
                    && self.search_file_index(&group.source).is_none()
                    && self
                        .tabs
                        .iter()
                        .all(|t| t.path() != Some(group.source.as_path()))
            }),
            Review::Local(local) => local.inputs().into_iter().all(clean),
        };
        if !allowed
            || self.folder_changes.pending
            || !inputs
            || !clean(path)
            || self.explorer.busy()
            || self.search.applying
            || self.changing_files()
            || self.git_commit.running
            || self.git_update.is_some()
        {
            self.message("warn",match review{
                Review::Git(_)=>"Select the reviewed repository, finish file operations and save or close editors for the conflicted file.",
                Review::Local(_)=>"Finish file operations and save or close changed merge files before retrying."
            },cx);
            return false;
        }
        true
    }

    pub(super) fn same_result(
        &self,
        review: &Arc<Review>,
        choice: Option<Side>,
        version: u64,
        cx: &gpui::App,
    ) -> bool {
        self.active_merge()
            .is_some_and(|m| Arc::ptr_eq(&m.review, review) && m.choice == choice)
            && self.sibling_view(self.active).is_none()
            && self.tabs[self.active].doc().is_some_and(|d| {
                let state = d.editor.read(cx);
                d.version == version && d.text == state.value() && !state.is_composing()
            })
    }

    pub(super) fn finish_merge(&mut self, abort: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.git_update.is_some() || self.git_commit.running {
            return;
        }
        let Some(editor) = self.active_merge() else {
            return;
        };
        let doc = self.tabs[self.active].doc().unwrap();
        let version = doc.version;
        let review = editor.review.clone();
        let text = doc.text.clone();
        let choice = editor.choice;
        let resolution = review.git().and_then(|git| git.resolve(choice));
        if !abort && review.git().is_some() && resolution.is_none() {
            return self.message(
                "warn",
                "Choose whether to keep this file or which file mode to use.",
                cx,
            );
        }
        let delete = resolution == Some(Resolution::Delete);
        if !abort && delete && doc.dirty() {
            return self.message(
                "warn",
                "Undo or save the draft elsewhere before choosing deletion.",
                cx,
            );
        }
        let markers = markers::count(&text, review.marker_size());
        if !abort && !delete && !matches!(markers, Ok(0)) {
            return self.message(
                "warn",
                "Resolve all conflict markers in the result first.",
                cx,
            );
        }
        let unhandled = !abort && !delete && editor.model().open_count() > 0;
        if !self.same_result(&review, choice, version, cx) || (!abort && !doc.has_first_format()) {
            return self.message("warn", UNREADY, cx);
        }
        if !abort && !self.merge_target_ready(&review, cx) {
            return;
        }
        let (question, body, action) = if abort {
            (
                "Discard this merge draft?",
                "Only this draft will close. No files will change.",
                "Discard Draft",
            )
        } else if let Review::Local(local) = review.as_ref() {
            (
                "Save this merge result?",
                if local.original().is_some() {
                    "Replace the existing result file with this draft. The inputs and Git index will not change."
                } else {
                    "Create the result file from this draft. The inputs and Git index will not change."
                },
                "Save Result",
            )
        } else if delete {
            (
                "Resolve this conflict by deleting the file?",
                if review.git().is_some_and(|git| git.stamp().is_some()) {
                    "Permanently remove the working file and resolve only this path as deleted in the index. No commit will be created."
                } else {
                    "The working file is already missing. Resolve only this path as deleted in the index. No commit will be created."
                },
                "Delete and Stage",
            )
        } else {
            (
                "Complete this file's merge?",
                if review.git().is_some_and(|git| git.stamp().is_some()) {
                    "Save the editable result and stage only this file. No commit will be created."
                } else {
                    "Create the missing working file from the editable result and stage only this file. No commit will be created."
                },
                "Save and Stage",
            )
        };
        let path = review.path().to_owned();
        let own = format!("Do you want to complete the merge of {}?", name(&path));
        let (question, action) = if unhandled {
            (own.as_str(), "Complete with Conflicts")
        } else {
            (question, action)
        };
        let warning = if unhandled {
            "The file contains unhandled conflicts.\n"
        } else {
            ""
        };
        let mut detail = format!(
            "{}\n{warning}{body}",
            crate::remote::label(&path).escape_debug()
        );
        if !abort && let Some(rename) = review.git().and_then(|git| git.rename.as_ref()) {
            detail.push_str(&format!("\nRename/delete conflict\n{}", rename.detail()));
        }
        if !abort && let Some(Resolution::Keep { executable }) = resolution {
            detail.push_str(if executable {
                "\nGit mode 100755 (executable)."
            } else {
                "\nGit mode 100644 (regular, non-executable)."
            });
            if crate::workbench::source_control::ground::has_modes(&path) {
                detail.push_str(" Apply the executable setting to the working file too.");
            }
        }
        if let Review::Local(local) = review.as_ref() {
            for (label, input) in ["Current", "Incoming", "Base"]
                .into_iter()
                .zip(local.inputs())
            {
                detail.push_str(&format!(
                    "\n{label}    {}",
                    workspace::full_label(input).escape_debug()
                ));
            }
        }
        let prompt = w.ask(
            PromptLevel::Warning,
            question,
            Some(&detail),
            &["Cancel", action],
            cx,
        );
        self.git_update = Some(path.clone());
        self.git_task = None;
        cx.spawn_in(w, async move |this, cx| {
            let approved = matches!(prompt.await, Ok(1));
            let _ = this.update_here(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                if !approved || !app.same_result(&review, choice, version, cx) {
                    return;
                }
                if abort {
                    app.remove(app.active, w, cx);
                } else {
                    app.write_merge(Goal::Complete, w, cx).detach();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Write the result of the merge in front and close it.
    pub(super) fn write_merge(
        &mut self,
        goal: Goal,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let Some((merge, doc)) = self.active_merge().zip(doc) else {
            return Task::ready(());
        };
        let (review, choice) = (merge.review.clone(), merge.choice);
        let (text, version) = (doc.text.clone(), doc.version);
        let key = doc.editor.entity_id().as_u64();
        let delete = goal == Goal::Complete && merge.deleting();
        if !self.merge_target_ready(&review, cx) {
            return Task::ready(());
        }
        let path = review.path().to_owned();
        self.git_update = Some(path.clone());
        self.git_task = None;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let worker = review.clone();
            let result = cx
                .background_spawn(async move { worker.prepare(&text, choice, goal) })
                .await;
            let mut result = Some(result);
            let mut published = None;
            if crate::remote::is(&path) {
                // The window can't wait for another computer.
                let ready = this.update_here(cx, |app, _, cx| {
                    app.git_update = None;
                    let is_ready = app.same_result(&review, choice, version, cx)
                        && app.merge_target_ready(&review, cx);
                    app.git_update = Some(path.clone());
                    is_ready
                });
                if let Some(result) = result.take_if(|_| matches!(ready, Ok(true))) {
                    let worker = review.clone();
                    let publish = async move { result.and_then(|update| worker.publish(update)) };
                    published = Some(cx.background_spawn(publish).await);
                }
            }
            let _ = this.update_here(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                let is_done = published.is_some();
                let can_wait = !crate::remote::is(&path);
                if !is_done && (!can_wait || !app.same_result(&review, choice, version, cx) || !app.merge_target_ready(&review, cx)) {
                    app.message(
                        "warn",
                        "The result or editor changed. Review the draft again.",
                        cx,
                    );
                    return;
                }
                let deleted = review.git().and_then(MergeReview::stamp).filter(|_| delete)
                    .and_then(|stamp| app.deleted_snapshot(&path, stamp));
                let publish = || result.map(|result| result.and_then(|update| review.publish(update)));
                let Some(done) = published.or_else(publish) else {
                    return;
                };
                let saved = match done {
                    Ok(saved) => saved,
                    Err(err) => {
                        app.read_git(cx);
                        let what = match goal {
                            Goal::Complete => "Merge not completed",
                            Goal::Save => "Result not saved",
                        };
                        return app.message("warn", format!("{what}. {err}"), cx);
                    }
                };
                if let Some((before, saved)) = saved {
                    if before.is_none() {
                        app.send(json!({"type":"fileOperation","operation":"create","path":path,"folder":false}));
                    }
                    if let Err(e) = app.history_saved(&path, before.as_ref(), &saved) {
                        app.log(format!("Could not update local history. {e}"));
                    }
                    // Somebody can have typed there meanwhile.
                    let ix = app.index(&path);
                    if let Some(ix) = ix.filter(|&ix| !is_done || !app.tabs[ix].dirty()) {
                        app.cancel_save(&path);
                        app.reload_encoded(ix, saved, w, cx);
                    }
                }
                if matches!(review.as_ref(), Review::Local(_)) {
                    app.complete_cli_merge(key);
                }
                let is_front = !is_done || app.same_result(&review, choice, version, cx);
                if is_front {
                    app.remove(app.active, w, cx);
                }
                if delete {
                    app.history_deleted(&path, deleted);
                    app.remap_entry(&path, None, w, cx);
                    if review.git().is_some_and(|git| git.stamp().is_some()) {
                        app.send(json!({"type":"fileOperation","operation":"delete","path":path,"folder":false}));
                    }
                }
                app.sync_cli_wait();
                app.workspace.refresh();
                app.read_git(cx);
                app.refresh_git_gutters(cx);
                app.refresh_timeline(false, cx);
                app.sync_blame(true, cx);
                let action = if matches!(review.as_ref(), Review::Local(_)) {
                    "Saved merge result"
                } else if goal == Goal::Save {
                    "Saved"
                } else if delete {
                    "Resolved as deleted"
                } else {
                    "Resolved and staged"
                };
                let note = if goal == Goal::Save && review.git().is_some() {
                    " It is still a conflict in Source Control."
                } else {
                    ""
                };
                app.message("info", format!("{action} {}.{note}", name(&path)), cx);
            });
        })
    }
}
