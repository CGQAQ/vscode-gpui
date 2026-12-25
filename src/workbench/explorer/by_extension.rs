//! Files that extensions move and delete, wherever they are. Their editors,
//! the local history and Undo go along.
use super::{
    deletion::{Deletion, Doomed},
    *,
};
use gpui::{AsyncWindowContext, WeakEntity};
use std::{fs, io::ErrorKind};
use workspace::kept::Kept;

/// Operations of one kind that follow each other are one event.
pub(in crate::workbench) fn grouped(events: Vec<Value>) -> Vec<Value> {
    let mut groups: Vec<Value> = vec![];
    for event in events {
        let kind = |event: &Value| event["operations"][0]["operation"].clone();
        match groups.last_mut() {
            Some(last) if kind(last) == event["operation"] => {
                last["operations"].as_array_mut().unwrap().push(event);
            }
            _ => groups.push(json!({"type":"fileOperation","operations":[event]})),
        }
    }
    groups
}

impl Workbench {
    /// A step for the undo of Explorer. Those of one edit go back together.
    fn did_for_extension(
        &mut self,
        group: u64,
        step: (String, undo::Care, undo::Change),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.texts_to_explorer(group);
        self.did(Origin::User, step, w, cx);
        self.explorer.history.join(group);
    }

    pub(in crate::workbench) fn made_by_extension(
        &mut self,
        path: PathBuf,
        copied: bool,
        group: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.project.folder(&path).is_none() || !path.exists() {
            return;
        }
        let step = match copied {
            true => undo::copied(vec![path]),
            false => undo::created(&path),
        };
        self.did_for_extension(group, step, w, cx);
    }

    pub(in crate::workbench) fn move_for_extension(
        &mut self,
        request: u64,
        paths: (&Path, &Path),
        group: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.try_move(paths, group, w, cx) {
            Ok(elsewhere) => self.reply(request, true, json!({ "elsewhere": elsewhere })),
            Err(error) => self.reply(request, false, json!(format!("{error:#}"))),
        }
    }

    /// Answers whether the new place is on another drive. Nothing moves then.
    fn try_move(
        &mut self,
        (from, to): (&Path, &Path),
        group: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        ensure!(self.edits_files(), "Restricted workspace");
        if from == to {
            return Ok(false);
        }
        self.check_tabs(from, false)?;
        let free = fs::symlink_metadata(to).is_err_and(|e| e.kind() == ErrorKind::NotFound);
        ensure!(
            free || operations::only_case(from, to),
            "{} already exists.",
            name(to)
        );
        let history = self.plan_history_moves(&[(from, to)]);
        match fs::rename(from, to) {
            Err(error) if error.kind() == ErrorKind::CrossesDevices => return Ok(true),
            moved => moved.with_context(|| format!("Could not move {}", name(from)))?,
        }
        self.finish_history_moves(history);
        self.remap_entry(from, Some(to), w, cx);
        let inside = |path| self.workspace.project.folder(path).is_some();
        if inside(from) && inside(to) {
            self.did_for_extension(group, undo::moved(&[(from, to)]), w, cx);
        }
        self.files_differ(cx);
        Ok(false)
    }

    fn files_differ(&mut self, cx: &mut Context<Self>) {
        self.workspace.refresh();
        self.quick_files = Default::default();
        self.refresh_git(cx);
        cx.notify();
    }

    /// Asks only if something would be lost: unsaved text, or a file that
    /// can't come back from the Recycle Bin.
    pub(in crate::workbench) fn discard_for_extension(
        &mut self,
        request: u64,
        path: PathBuf,
        trash: bool,
        group: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let planned = (|| {
            ensure!(self.edits_files(), "Restricted workspace");
            self.check_tabs(&path, true)?;
            let stamp = document::Stamp::read(&path);
            let lost = self.unsaved_below(&path, cx);
            let item = Doomed {
                folder: path.is_dir(),
                stamp: stamp.with_context(|| format!("{} is no longer available.", name(&path)))?,
                path,
            };
            Ok(Deletion {
                items: vec![item],
                trash,
                lost,
            })
        })();
        let plan = match planned {
            Ok(plan) => plan,
            Err(error) => return self.reply(request, false, json!(format!("{error:#}"))),
        };
        let question = (!trash || !plan.lost.is_empty())
            .then(|| self.deletion_question(&plan))
            .flatten();
        let prompt = question.map(|question| {
            let confirm = if trash {
                MOVE_TO_TRASH
            } else {
                "Delete Permanently"
            };
            let (title, detail) = (&question.title, Some(&*question.detail));
            w.ask(
                PromptLevel::Warning,
                title,
                detail,
                &[confirm, "Cancel"],
                cx,
            )
        });
        cx.spawn_in(w, async move |this, cx| {
            let agreed = match prompt {
                Some(prompt) => matches!(prompt.await, Ok(0)),
                None => true,
            };
            let result = if agreed {
                discard(&this, plan, group, cx).await
            } else {
                Err(anyhow!("Canceled"))
            };
            let _ = this.update(cx, |app, _| match result {
                Ok(()) => app.reply(request, true, Value::Null),
                Err(error) => app.reply(request, false, json!(format!("{error:#}"))),
            });
        })
        .detach();
    }

    fn discarded(
        &mut self,
        plan: Deletion,
        kept: Result<Kept>,
        snapshot: Option<String>,
        group: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = &plan.items[0].path;
        self.history_deleted(path, snapshot);
        self.folders_deleted(&kept, cx);
        for (file, text) in plan.lost {
            if let Some(ix) = self.index(&file)
                && let Some(doc) = self.tabs[ix].doc()
                && doc.text == text
            {
                self.reload_encoded(ix, doc.saved.clone(), w, cx);
            }
        }
        self.remap_entry(path, None, w, cx);
        if self.workspace.project.folder(path).is_some() {
            let step = undo::deleted(&[path.as_path()], vec![kept], plan.trash);
            self.did_for_extension(group, step, w, cx);
        }
        self.files_differ(cx);
    }
}

async fn discard(
    this: &WeakEntity<Workbench>,
    mut plan: Deletion,
    group: u64,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Doomed { path, stamp, .. } = &plan.items[0];
    let (path, stamp) = (path.clone(), *stamp);
    let (snapshot, keeps, root) = this.update(cx, |app, _| {
        app.check_lost(&plan)?;
        let root = app.workspace.project.folder(&path).map(|f| f.path.clone());
        let root = root.or_else(|| path.parent().map(Path::to_owned));
        anyhow::Ok((
            app.deleted_snapshot(&path, stamp),
            app.undoes_files(),
            root.unwrap_or_default(),
        ))
    })??;
    loop {
        let (path, root, trash) = (path.clone(), root.clone(), plan.trash);
        let work = async move {
            ensure!(
                document::Stamp::read(&path) == Some(stamp),
                "{} changed. Check it and try again.",
                name(&path)
            );
            let kept = if keeps {
                Kept::read(&root, &path, workspace::kept::TOTAL)
            } else {
                Err(anyhow!("Undo was off."))
            };
            let discard = if trash {
                operations::trash
            } else {
                operations::delete
            };
            discard(&root, &path).map(|()| kept)
        };
        let error = match cx.background_spawn(work).await {
            Ok(kept) => {
                return this.update_here(cx, |app, w, cx| {
                    app.discarded(plan, kept, snapshot, group, w, cx)
                });
            }
            Err(error) if !trash => return Err(error),
            Err(error) => error,
        };
        let answer = this.update_here(cx, |app, w, cx| {
            app.log(format!("Could not delete. {error:#}"));
            app.ask_without_bin(&plan.items, &error, w, cx)
        })?;
        if !answer.await {
            return Err(error);
        }
        plan.trash = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_of_one_kind_are_one() {
        let event = |kind: &str, path: &str| json!({"operation":kind,"path":path});
        let kinds = [
            ("create", "a"),
            ("create", "b"),
            ("delete", "c"),
            ("create", "d"),
        ];
        let events = grouped(kinds.map(|(kind, path)| event(kind, path)).to_vec());
        let counts: Vec<_> = events
            .iter()
            .map(|event| event["operations"].as_array().unwrap().len())
            .collect();
        assert_eq!(counts, [2, 1, 1]);
        assert_eq!(events[0]["operations"][1]["path"], "b");
    }
}
