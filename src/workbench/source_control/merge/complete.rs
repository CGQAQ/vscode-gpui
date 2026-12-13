use super::*;

enum Update {
    Git(Box<repository::partial::Update>),
    Local(local::Pending),
}
type Saved = (Option<document::FileContents>, document::FileContents);
impl Review {
    fn prepare(&self, text: &str) -> anyhow::Result<Update> {
        Ok(match self {
            Self::Git(review) => Update::Git(Box::new(review.prepare(text)?)),
            Self::Local(review) => Update::Local(review.prepare(text)?),
        })
    }

    fn publish(&self, update: Update) -> anyhow::Result<Option<Saved>> {
        match (self, update) {
            (Self::Git(_), Update::Git(git)) => {
                Ok(git.publish()?.map(|(old, new)| (Some(old), new)))
            }
            (Self::Local(review), Update::Local(local)) => review.publish(local).map(Some),
            _ => anyhow::bail!("The merge target changed."),
        }
    }
}

impl Workbench {
    pub(super) fn merge_target_ready(&mut self, review: &Review, cx: &mut Context<Self>) -> bool {
        // Git operations require the trusted, selected repository. A local
        // --merge only performs the same explicit file I/O as Open and Save.
        let allowed = match review {
            Review::Git(git) => self.require_trust(cx) && self.git_root() == git.root(),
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
                                                        doc.saved.original.as_ref()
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
            Review::Git(_) => true,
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

    fn same_result(&self, review: &Arc<Review>, version: u64, cx: &gpui::App) -> bool {
        self.active_merge()
            .is_some_and(|m| Arc::ptr_eq(&m.review, review))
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
        let key = doc.editor.entity_id().as_u64();
        let review = editor.review.clone();
        let text = doc.text.clone();
        if !abort && !editor.conflicts.as_ref().is_ok_and(Vec::is_empty) {
            return self.message(
                "warn",
                "Resolve all conflict markers in the result first.",
                cx,
            );
        }
        if !self.same_result(&review, version, cx)
            || (!abort && (doc.saved.format() != doc.format() || doc.saved.crlf != doc.crlf))
        {
            return self.message(
                "warn",
                "Close split views, finish typing and keep the original encoding and line endings.",
                cx,
            );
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
        } else {
            (
                "Complete this file's merge?",
                "Replace the working file with the editable result and stage only this file. No commit will be created.",
                "Save and Stage",
            )
        };
        let path = review.path().to_owned();
        let mut detail = format!("{}\n{body}", path.to_string_lossy().escape_debug());
        if let Review::Local(local) = review.as_ref() {
            for (label, input) in ["Current", "Incoming", "Base"]
                .into_iter()
                .zip(local.inputs())
            {
                detail.push_str(&format!(
                    "\n{label}    {}",
                    input.to_string_lossy().escape_debug()
                ));
            }
        }
        let prompt = w.prompt(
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
            let ready = this.update_in(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                if !approved || !app.same_result(&review, version, cx) {
                    return false;
                }
                if abort {
                    app.remove(app.active, w, cx);
                    return false;
                }
                if !app.merge_target_ready(&review, cx) {
                    return false;
                }
                app.git_update = Some(path.clone());
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let worker = review.clone();
            let result = cx
                .background_spawn(async move { worker.prepare(&text) })
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                if !app.same_result(&review, version, cx) || !app.merge_target_ready(&review, cx) {
                    app.message(
                        "warn",
                        "The result or editor changed. Review the draft again.",
                        cx,
                    );
                    return;
                }
                let saved = match result.and_then(|update| review.publish(update)) {
                    Ok(saved) => saved,
                    Err(err) => {
                        app.refresh_git(cx);
                        return app.message("warn", format!("Merge not completed. {err}"), cx);
                    }
                };
                if let Some((before, saved)) = saved {
                    if before.is_none() {
                        app.send(json!({"type":"fileOperation","operation":"create","path":path,"folder":false}));
                    }
                    if let Err(e) = app.history_saved(&path, before.as_ref(), &saved) {
                        app.log(format!("Could not update local history. {e}"));
                    }
                    if let Some(ix) = app.index(&path) {
                        app.cancel_save(&path);
                        app.reload_encoded(ix, saved, w, cx);
                    }
                }
                if matches!(review.as_ref(), Review::Local(_)) {
                    app.complete_cli_merge(key);
                }
                app.remove(app.active, w, cx);
                app.sync_cli_wait();
                app.workspace.refresh();
                app.refresh_git(cx);
                app.refresh_git_gutters(cx);
                app.refresh_timeline(false, cx);
                app.sync_blame(true, cx);
                let action = if matches!(review.as_ref(), Review::Local(_)) {
                    "Saved merge result"
                } else {
                    "Resolved and staged"
                };
                app.message("info", format!("{action} {}.", name(&path)), cx);
            });
        })
        .detach();
        cx.notify();
    }
}
