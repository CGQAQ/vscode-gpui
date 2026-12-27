//! Rename/rename conflicts use a path choice, not a draft that silently
//! overwrites either destination. Both kept files stay untouched.
use super::*;
use flow::{Flow, Step, Stop};
use repository::{
    partial::merge::{
        rename::{Keep, Pair},
        settle::Settling,
    },
    renames::Rename,
};
use staging::{RENAMED_MARKER, conflicts_question, has_markers};

impl Workbench {
    /// Its tab closes later, and has nothing to say about it until then.
    fn expect_gone(&mut self, path: &Path, gone: bool) {
        let ix = self.index(path);
        if let Some(doc) = ix.and_then(|ix| self.tabs[ix].doc_mut()) {
            doc.disk_warning = gone;
        }
    }

    fn pair_ready(&mut self, review: &Pair, cx: &mut Context<Self>) -> bool {
        let clean = review.group.paths().all(|path| {
            self.notebook_index(path).is_none()
                && self.search_file_index(path).is_none()
                && self.tabs.iter().all(|t| {
                    if let Some(m) = t.doc().and_then(|d| self.merge_for(d))
                        && m.review.path() == path
                    {
                        return false;
                    }
                    if t.path() != Some(path) {
                        return true;
                    }
                    // Choosing one destination can remove the other.
                    matches!(t, Tab::Doc(_) | Tab::Linked(_))
                        && !t.dirty()
                        && t.editor().is_some_and(|e| {
                            let editor = e.read(cx);
                            !editor.is_composing()
                                && self
                                    .index(path)
                                    .and_then(|i| self.tabs[i].doc())
                                    .is_some_and(|d| {
                                        !d.disk_warning
                                            && d.text == editor.value()
                                            && review.matches(path, &d.saved)
                                    })
                        })
                })
        });
        if !clean
            || self.folder_changes.pending
            || self.explorer.busy()
            || self.search.applying
            || self.changing_files()
            || self.git_commit.running
            || !self.git_may_run()
            || self.git_root() != review.root()
            || self.git_update.as_deref() != Some(review.group.primary())
        {
            self.git_update = None;
            self.message("warn", "Select the trusted repository and save or close affected editors before resolving this rename.", cx);
            return false;
        }
        true
    }

    pub(super) fn review_rename(
        &mut self,
        group: Arc<Rename>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.git_root().to_owned();
        self.git_update = Some(group.primary().to_owned());
        self.git_task = None;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let same = group.clone();
            let review = cx.background_spawn(async move { Pair::open(&root, same) }).await;
            let Ok(Some((review, prompt))) = this.update_here(cx, |app, w, cx| {
                let Ok(review) = review else {
                    // The files are not as the branches have them.
                    app.git_update = None;
                    app.git_flow(w, cx, async move |flow| flow.settle_renames(group).await);
                    return None;
                };
                if !app.pair_ready(&review, cx) {
                    return None;
                }
                let detail = format!(
                    "{}\nBoth destinations match their committed versions. \
                     Keep Both stages both paths unchanged. Keeping just one will ask before removing the other file. \
                     The original stays absent. No commit will be created.",
                    review.group.detail(),
                );
                let prompt = w.ask(
                    PromptLevel::Warning,
                    "Resolve both renames?",
                    Some(&detail),
                    &["Cancel", "Keep Both", "Keep Current Only…", "Keep Incoming Only…"],
                    cx,
                );
                Some((Arc::new(review), prompt))
            }) else {
                return;
            };
            let keep = match prompt.await {
                Ok(1) => Keep::Both,
                Ok(2) => Keep::Current,
                Ok(3) => Keep::Incoming,
                _ => {
                    let _ = this.update(cx, |app, cx| {
                        app.git_update = None;
                        cx.notify()
                    });
                    return;
                }
            };
            if let Some((path, _)) = review.removed(keep) {
                let Ok(Some(prompt)) = this.update_here(cx, |app, w, cx| {
                    if !app.pair_ready(&review, cx) {
                        return None;
                    }
                    let detail = format!(
                        "{}\nPermanently remove {} from the working tree, keep the other destination unchanged \
                         and resolve all three paths in the Git index. No commit will be created.",
                        review.group.detail(),
                        crate::remote::label(path).escape_debug(),
                    );
                    Some(w.ask(PromptLevel::Warning, "Delete the other destination?", Some(&detail), &["Cancel", "Delete and Stage"], cx))
                }) else {
                    return;
                };
                if !matches!(prompt.await, Ok(1)) {
                    let _ = this.update(cx, |app, cx| {
                        app.git_update = None;
                        cx.notify()
                    });
                    return;
                }
            }
            if !matches!(this.update(cx, |app, cx| app.pair_ready(&review, cx)), Ok(true)) {
                return;
            }
            let worker = review.clone();
            let update = cx.background_spawn(async move { worker.prepare(keep) }).await;
            let mut update = Some(update);
            let mut published = None;
            if crate::remote::is(review.root()) {
                // The window can't wait for another computer.
                let ready = this.update(cx, |app, cx| app.pair_ready(&review, cx));
                if let Some(update) = update.take_if(|_| matches!(ready, Ok(true))) {
                    let worker = review.clone();
                    let publish = async move { update.and_then(|update| worker.publish(update)) };
                    published = Some(cx.background_spawn(publish).await);
                }
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let is_there = crate::remote::is(review.root());
                if published.is_none() && (is_there || !app.pair_ready(&review, cx)) {
                    return;
                }
                app.git_update = None;
                let removed = review.removed(keep).map(|(path, stamp)| (path, app.deleted_snapshot(path, stamp)));
                let publish = || update.map(|update| update.and_then(|update| review.publish(update)));
                let Some(done) = published.or_else(publish) else {
                    return;
                };
                if let Err(e) = done {
                    app.read_git(cx);
                    return app.message("warn", format!("Rename not resolved. {e}"), cx);
                }
                if let Some((path, history)) = removed {
                    app.history_deleted(path, history);
                    app.remap_entry(path, None, w, cx);
                    app.send(json!({"type":"fileOperation","operation":"delete","path":path,"folder":false}));
                }
                app.sync_cli_wait();
                app.workspace.refresh();
                app.read_git(cx);
                app.refresh_git_gutters(cx);
                app.refresh_timeline(false, cx);
                app.sync_blame(true, cx);
                app.message("info", "Resolved the rename conflict in the Git index.", cx);
            });
        })
        .detach();
    }
}

fn question(files: &Settling, open: &[&Path]) -> String {
    let mut text = format!(
        "Resolve both renames?\n\n{}\nGit has combined the changes of both sides in these files, or they have been edited. \
         Keep Both stages both as they are now. Keeping just one will ask before removing the other file. \
         No commit will be created.",
        files.group.detail()
    );
    match open {
        [] => {}
        [one] => text += &format!("\n\n{} still has conflicts.", name(one)),
        _ => text += "\n\nBoth files still have conflicts.",
    }
    text
}

impl Flow {
    /// Both sides have renamed a file, and Git or somebody has changed what
    /// is in it. What is on the disk counts.
    async fn settle_renames(&mut self, group: Arc<Rename>) -> Step {
        let (root, same) = (self.root.clone(), group.clone());
        let looked = self.background(async move {
            let files = Settling::look(&root, same)?;
            let marked = |path: &PathBuf| has_markers(path, RENAMED_MARKER);
            let marked = (files.as_ref()).map(|files| files.files.each_ref().map(marked));
            anyhow::Ok(files.zip(marked))
        });
        let found = match looked.await {
            Ok(found) => found,
            Err(error) => return Stop::warn(format!("Cannot resolve this rename. {error}")),
        };
        let Some((files, marked)) = found else {
            // Somebody has deleted one of them, which says enough.
            let names: Vec<_> = group.paths().map(|path| (path.to_owned(), false)).collect();
            return self.act(staging::Act::Stage, &names).await;
        };
        let open = |keeps: [bool; 2]| -> Vec<&Path> {
            let files = files.files.iter().zip(marked).zip(keeps);
            let files = files.filter(|((_, marked), keeps)| *marked && *keeps);
            files.map(|((path, _), _)| path.as_path()).collect()
        };
        let buttons = [
            "Open Files",
            "Keep Both",
            "Keep Current Only…",
            "Keep Incoming Only…",
        ];
        let text = question(&files, &open([true; 2]));
        let keeps = match self.ask(&text, &buttons).await? {
            0 => {
                return self.app(|app, w, cx| {
                    // The current one is in front.
                    for path in files.files.iter().rev() {
                        app.open_file(path, None, w, cx);
                    }
                });
            }
            1 => [true, true],
            2 => [true, false],
            _ => [false, true],
        };
        let unsaved = self.app(|app, _, _| {
            let unsaved = |path: &&PathBuf| {
                let mut tabs = app.tabs.iter();
                tabs.any(|tab| tab.file() == Some(path.as_path()) && tab.dirty())
            };
            files.files.iter().find(unsaved).map(|path| name(path))
        })?;
        if let Some(name) = unsaved {
            return Stop::warn(format!("Save or close {name} first."));
        }
        let open = open(keeps);
        if let Some(first) = open.first() {
            let text = conflicts_question(open.len(), &name(first));
            self.ask(&text, &["Yes"]).await?;
        }
        let gone = keeps.iter().position(|keeps| !keeps);
        let gone = gone.map(|side| (files.files[side].clone(), files.stamp(side)));
        let mut history = None;
        if let Some((path, stamp)) = &gone {
            let text = format!(
                "Delete the other destination?\n\n{}\nPermanently remove {} from the working tree, stage the other \
                 file as it is now and resolve all three paths in the Git index. No commit will be created.",
                files.group.detail(),
                crate::remote::label(path).escape_debug(),
            );
            self.ask(&text, &["Delete and Stage"]).await?;
            history = self.app(|app, _, _| {
                app.expect_gone(path, true);
                app.deleted_snapshot(path, *stamp)
            })?;
        }
        self.wrote_files = gone.is_some();
        let done = self.git(move |git| files.settle(keeps, git)).await;
        if let (Err(_), Some((path, _))) = (&done, &gone) {
            self.app(|app, _, _| app.expect_gone(path, false))?;
        }
        done?;
        self.app(|app, w, cx| {
            if let Some((path, _)) = &gone {
                app.history_deleted(path, history);
                app.remap_entry(path, None, w, cx);
                app.send(
                    json!({"type":"fileOperation","operation":"delete","path":path,"folder":false}),
                );
            }
            app.message("info", "Resolved the rename conflict in the Git index.", cx);
        })
    }
}
