//! Rename/rename conflicts use a path choice, not a draft that silently
//! overwrites either destination. Both kept files stay untouched.
use super::*;
use repository::{
    partial::merge::rename::{Keep, Pair},
    renames::Rename,
};

impl Workbench {
    fn pair_ready(&mut self, review: &Pair, cx: &mut Context<Self>) -> bool {
        let clean = review.group.paths().all(|path| {
            self.notebook_index(path).is_none()
                && self.search_file_index(path).is_none()
                && self.tabs.iter().enumerate().all(|(ix, t)| {
                    if let Some(m) = t.doc().and_then(|d| self.merge_for(d))
                        && m.review.path() == path
                    {
                        return false;
                    }
                    if t.path() != Some(path) {
                        return true;
                    }
                    // Choosing one destination can remove the other. A
                    // detached editor may still have an uncommitted edit.
                    !self.detaching_tab(ix)
                        && matches!(t, Tab::Doc(_) | Tab::Linked(_))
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
            || !self.trust.trusted
            || self.git_root() != review.root()
            || self.git_update.as_deref() != Some(review.group.primary())
        {
            self.git_update = None;
            self.message("warn", "Select the trusted repository, return any detached files and save or close affected editors before resolving this rename.", cx);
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
            let review = cx.background_spawn(async move { Pair::open(&root, group) }).await;
            let Ok(Some((review, prompt))) = this.update_in(cx, |app, w, cx| {
                let review = match review {
                    Ok(review) => review,
                    Err(e) => {
                        app.git_update = None;
                        app.refresh_git(cx);
                        app.message("warn", format!("Cannot resolve this rename. {e}"), cx);
                        return None;
                    }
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
                let prompt = w.prompt(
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
                let Ok(Some(prompt)) = this.update_in(cx, |app, w, cx| {
                    if !app.pair_ready(&review, cx) {
                        return None;
                    }
                    let detail = format!(
                        "{}\nPermanently remove {} from the working tree, keep the other destination unchanged \
                         and resolve all three paths in the Git index. No commit will be created.",
                        review.group.detail(),
                        path.to_string_lossy().escape_debug(),
                    );
                    Some(w.prompt(PromptLevel::Warning, "Delete the other destination?", Some(&detail), &["Cancel", "Delete and Stage"], cx))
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
            let _ = this.update_in(cx, |app, w, cx| {
                if !app.pair_ready(&review, cx) {
                    return;
                }
                app.git_update = None;
                let removed = review.removed(keep).map(|(path, stamp)| (path, app.deleted_snapshot(path, stamp)));
                if let Err(e) = update.and_then(|u| review.publish(u)) {
                    app.refresh_git(cx);
                    return app.message("warn", format!("Rename not resolved. {e}"), cx);
                }
                if let Some((path, history)) = removed {
                    app.history_deleted(path, history);
                    app.remap_entry(path, None, w, cx);
                    app.send(json!({"type":"fileOperation","operation":"delete","path":path,"folder":false}));
                }
                app.sync_cli_wait();
                app.workspace.refresh();
                app.refresh_git(cx);
                app.refresh_git_gutters(cx);
                app.refresh_timeline(false, cx);
                app.sync_blame(true, cx);
                app.message("info", "Resolved the rename conflict in the Git index.", cx);
            });
        })
        .detach();
    }
}
