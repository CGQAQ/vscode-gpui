//! New, renamed and deleted files that aren't on a disk here. The answer takes
//! a moment, so only one change is on its way at a time.
use super::*;
use crate::disk::there;
use std::future::Future;
use workspace::kept::Kept;

impl Workbench {
    pub(super) fn create_there(
        &mut self,
        path: PathBuf,
        folder: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.check_there(&path)?;
        let new = path.clone();
        let empty: Option<&[u8]> = (!folder).then_some(&[]);
        let change = async move { there::create(&new, empty).await };
        self.change_there(path.clone(), change, w, cx, move |app, made, w, cx| {
            if made.is_ok() {
                app.send(
                    json!({"type":"fileOperation","operation":"create","path":path,
                    "folder":folder}),
                );
                app.show_there(&path, w, cx);
                app.did(Origin::User, undo::created(&path), w, cx);
                if !folder {
                    app.open_file(&path, None, w, cx);
                }
            }
            app.tell_there(made.err(), cx);
        });
        Ok(())
    }

    pub(super) fn rename_there(
        &mut self,
        path: PathBuf,
        to: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.check_entry(&path, false)?;
        self.may_change(&path)?;
        self.check_there(&to)?;
        let folder = self.is_folder(&path);
        let (old, new) = (path.clone(), to.clone());
        let change = async move { there::carry(&old, &new, Default::default()).await };
        self.change_there(path.clone(), change, w, cx, move |app, moved, w, cx| {
            if moved.is_ok() {
                app.history_moved_there(&[(&path, &to)], cx);
                app.remap_entry(&path, Some(&to), w, cx);
                app.send(
                    json!({"type":"fileOperation","operation":"rename","path":path,
                    "newPath":to,"folder":folder}),
                );
                app.show_there(&to, w, cx);
                app.did(Origin::User, undo::moved(&[(&path, &to)]), w, cx);
            }
            app.tell_there(moved.err(), cx);
        });
        Ok(())
    }

    /// The user has agreed to it.
    pub(super) fn delete_there(
        &mut self,
        plan: deletion::Deletion,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.check_lost(&plan)?;
        for item in &plan.items {
            self.may_change(&item.path)?;
        }
        let items = plan.items.iter().map(|item| item.path.clone());
        let paths: Vec<_> = (items.map(|path| (self.remembers_there(&path), path))).collect();
        let keeps = self.undoes_files();
        let change = async move {
            let mut left = workspace::kept::TOTAL;
            let (mut kept, mut texts) = (vec![], vec![]);
            for (remembers, path) in &paths {
                let mut copy = match keeps || *remembers {
                    true => Kept::read(path, path, left),
                    false => Err(anyhow!("Undo was off.")),
                };
                if let Err(error) = there::delete(path).await {
                    return (kept, texts, Some(error));
                }
                if let Ok(copy) = copy.as_ref().map_err(drop)
                    && *remembers
                {
                    let text = |(path, bytes): (_, &[u8])| {
                        let text = std::str::from_utf8(bytes).ok()?;
                        Some((path, text.to_owned()))
                    };
                    texts.extend(copy.files().filter_map(text));
                }
                if !keeps {
                    copy = Err(anyhow!("Undo was off."));
                }
                left -= copy.as_ref().map_or(0, Kept::bytes);
                kept.push(copy);
            }
            (kept, texts, None)
        };
        let first = plan.items[0].path.clone();
        self.change_there(first, change, w, cx, |app, (kept, texts, error), w, cx| {
            for (path, text) in texts {
                app.history_deleted(&path, Some(text));
            }
            let deletion::Deletion {
                mut items, lost, ..
            } = plan;
            items.truncate(kept.len());
            app.forget_deleted(&items, lost, w, cx);
            let failure = origin.failure();
            if !items.is_empty() {
                let paths: Vec<_> = items.iter().map(|item| &*item.path).collect();
                app.did(origin, undo::deleted(&paths, kept, false), w, cx);
            }
            let error = match (error, failure) {
                (Some(error), Some(failure)) => Some(error.context(failure)),
                (error, _) => error,
            };
            app.tell_there(error, cx);
        });
        Ok(())
    }

    fn tell_there(&mut self, error: Option<anyhow::Error>, cx: &mut Context<Self>) {
        if let Some(error) = error {
            self.message("warn", format!("{error:#}"), cx);
        }
    }

    pub(super) fn check_inside(&self, path: &Path) -> Result<()> {
        let project = &self.workspace.project;
        ensure!(
            project.folder(path).is_some() && !project.is_root(path),
            "Select an item inside this workspace."
        );
        Ok(())
    }

    /// Whether an entry can get this path. The other side has the last word.
    pub(super) fn check_place(&self, path: &Path) -> Result<()> {
        let project = &self.workspace.project;
        ensure!(
            project.folder(path).is_some() && !project.is_root(path),
            "Outside workspace"
        );
        self.may_change(path.parent().unwrap_or(path))
    }

    fn check_there(&self, path: &Path) -> Result<()> {
        self.check_place(path)?;
        self.check_move_destination(path)
    }

    fn show_there(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.selection.single(Some(path.to_owned()));
        if !std::mem::take(&mut self.explorer.left) {
            w.focus(&self.explorer.focus, cx);
        }
        self.workspace.reveal(path);
    }

    /// Change something as soon as earlier saves are through.
    fn change_there<T: Send + 'static>(
        &mut self,
        path: PathBuf,
        change: impl Future<Output = T> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.end_edit() {
            w.focus(&self.explorer.focus, cx);
        }
        let saves = self.saves_there();
        self.explorer.trashing = Some(path);
        cx.spawn_in(w, async move |this, cx| {
            for save in saves {
                let _ = save.recv().await;
            }
            let result = cx.background_spawn(change).await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.explorer.trashing = None;
                app.workspace.refresh();
                done(app, result, w, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
