//! Delete the selected files and folders, to the system Trash or for good.
use super::*;

pub(super) struct Doomed {
    pub path: PathBuf,
    pub folder: bool,
    pub stamp: document::Stamp,
}

pub(super) struct Deletion {
    pub items: Vec<Doomed>,
    pub trash: bool,
    /// Unsaved text that the user agreed to lose, with the path of its file.
    lost: Vec<(PathBuf, gpui::SharedString)>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ask {
    /// As the settings and the state of the files require.
    Usual,
    /// The user has just answered a question about the same files.
    Answered,
}

const NAMES: usize = 10;

fn listed(items: &[Doomed]) -> String {
    let mut lines: Vec<_> = items
        .iter()
        .take(NAMES)
        .map(|item| name(&item.path))
        .collect();
    match items.len().saturating_sub(NAMES) {
        0 => {}
        1 => lines.push("and 1 more".to_owned()),
        more => lines.push(format!("and {more} more")),
    }
    lines.join("\n")
}

fn described(items: &[Doomed]) -> String {
    match items {
        [item] => format!("“{}”", name(&item.path)),
        items => format!("{} items", items.len()),
    }
}

/// Deleting a folder takes everything inside it along.
fn outermost(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let all: std::collections::HashSet<_> = paths.iter().cloned().collect();
    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| {
        !path.ancestors().skip(1).any(|above| all.contains(above)) && seen.insert(path.clone())
    });
    paths
}

struct Question {
    title: String,
    detail: String,
    /// Offers to stop asking.
    optional: bool,
}

impl Workbench {
    pub(super) fn delete_selected(&mut self, trash: bool, w: &mut Window, cx: &mut Context<Self>) {
        let paths = self.explorer.selection.targets(&self.workspace, true);
        self.ask_delete(paths, trash, Ask::Usual, w, cx);
    }

    pub(in crate::workbench) fn ask_trash(
        &mut self,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_delete(vec![path], true, Ask::Usual, w, cx);
    }

    fn ask_delete(
        &mut self,
        mut paths: Vec<PathBuf>,
        trash: bool,
        ask: Ask,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer.busy() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        paths.retain(|path| !self.workspace.project.is_root(path));
        if paths.is_empty() {
            return self.message("info", "Select a file or folder in Explorer first.", cx);
        }
        let trash = trash && self.settings.get("files.enableTrash", "") != false;
        let plan = match self.plan_deletion(outermost(paths), trash, cx) {
            Ok(plan) => plan,
            Err(error) => return self.message("warn", format!("{error:#}"), cx),
        };
        let Some(question) = (ask == Ask::Usual)
            .then(|| self.deletion_question(&plan))
            .flatten()
        else {
            return self.start_deletion(plan, w, cx);
        };
        let confirm = if trash {
            MOVE_TO_TRASH
        } else {
            "Delete Permanently"
        };
        let mut buttons = vec![confirm];
        if question.optional {
            buttons.push("Move and Don’t Ask Again");
        }
        buttons.push("Cancel");
        let prompt = w.prompt(
            PromptLevel::Warning,
            &question.title,
            Some(&question.detail),
            &buttons,
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let Ok(answer) = prompt.await else { return };
            let again = question.optional && answer == 1;
            if answer != 0 && !again {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if again {
                    app.remember_answer("explorer.confirmDelete", cx);
                }
                app.start_deletion(plan, w, cx);
            });
        })
        .detach();
    }

    /// The user no longer wants to be asked.
    pub(super) fn remember_answer(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.write_preference(false, key, json!(false), cx) {
            self.message("warn", format!("Could not save the choice. {error:#}"), cx);
        }
    }

    fn plan_deletion(&self, paths: Vec<PathBuf>, trash: bool, cx: &gpui::App) -> Result<Deletion> {
        let mut lost = vec![];
        let items = paths
            .into_iter()
            .map(|path| {
                self.check_entry(&path, true)?;
                lost.extend(self.unsaved_below(&path, cx));
                let stamp = document::Stamp::read(&path)
                    .with_context(|| format!("{} is no longer available.", name(&path)))?;
                Ok(Doomed {
                    folder: path.is_dir(),
                    path,
                    stamp,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Deletion { items, trash, lost })
    }

    fn unsaved_below(&self, path: &Path, cx: &gpui::App) -> Vec<(PathBuf, gpui::SharedString)> {
        self.tabs
            .iter()
            .filter_map(|tab| match tab {
                Tab::Doc(doc) if doc.dirty() => Some(doc),
                _ => None,
            })
            .filter_map(|doc| {
                let file = doc.path.as_ref().filter(|file| file.starts_with(path))?;
                Some((file.clone(), doc.editor.read(cx).value()))
            })
            .collect()
    }

    fn deletion_question(&self, plan: &Deletion) -> Option<Question> {
        let items = &plan.items;
        let what = described(items);
        let single_file = matches!(&items[..], [item] if !item.folder);
        if !plan.lost.is_empty() {
            return Some(Question {
                title: match (single_file, plan.lost.len()) {
                    (true, _) => format!("{what} has unsaved changes. Delete it anyway?"),
                    (_, 1) => format!("Delete {what} with unsaved changes in 1 file?"),
                    (_, files) => format!("Delete {what} with unsaved changes in {files} files?"),
                },
                detail: "Your changes will be lost if you don’t save them.".to_owned(),
                optional: false,
            });
        }
        let readonly = items
            .iter()
            .filter(|item| self.readonly_reason(&item.path).is_some())
            .count();
        if readonly > 0 {
            return Some(Question {
                title: if items.len() == 1 {
                    format!("{what} is read-only. Delete it anyway?")
                } else {
                    format!("{readonly} of {what} are read-only. Delete them anyway?")
                },
                detail: listed(items),
                optional: false,
            });
        }
        if plan.trash && self.settings.get("explorer.confirmDelete", "") == false {
            return None;
        }
        let mut detail = if items.len() > 1 {
            vec![listed(items)]
        } else {
            vec![]
        };
        if items.iter().any(|item| item.folder) {
            detail.push("This includes all files and folders inside.".to_owned());
        }
        detail.push(if !plan.trash {
            "This cannot be undone.".to_owned()
        } else if items.len() == 1 {
            format!("You can restore it from the {BIN}.")
        } else {
            format!("You can restore them from the {BIN}.")
        });
        Some(Question {
            title: if plan.trash {
                format!("Move {what} to the {BIN}?")
            } else {
                format!("Permanently delete {what}?")
            },
            detail: detail.join("\n"),
            optional: plan.trash,
        })
    }

    fn start_deletion(&mut self, plan: Deletion, w: &mut Window, cx: &mut Context<Self>) {
        let first = &plan.items[0];
        let operation = Operation {
            path: first.path.clone(),
            folder: first.folder,
            kind: Kind::Delete(plan),
        };
        if let Err(error) = self.begin_file_operation(operation, w, cx) {
            self.message("warn", format!("{error:#}"), cx);
        }
    }

    pub(super) fn validate_deletion(&self, plan: &Deletion) -> Result<()> {
        for item in &plan.items {
            self.check_entry(&item.path, true)?;
            ensure!(
                document::Stamp::read(&item.path) == Some(item.stamp),
                "{} changed. Check it and try again.",
                name(&item.path)
            );
        }
        // Typing goes on while extensions answer. Only the text that the
        // question was about may be lost.
        for tab in &self.tabs {
            if let Tab::Doc(doc) = tab
                && doc.dirty()
                && let Some(file) = &doc.path
                && plan.items.iter().any(|item| file.starts_with(&item.path))
            {
                ensure!(
                    plan.lost
                        .iter()
                        .any(|(path, text)| path == file && *text == doc.text),
                    "{} has new unsaved changes. Check it and try again.",
                    doc.title
                );
            }
        }
        Ok(())
    }

    /// Runs off the UI thread. Text edits by extensions follow at the end.
    pub(super) fn run_deletion(
        &mut self,
        plan: Deletion,
        edits: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !edits
                .iter()
                .any(|c| plan.items.iter().any(|item| c.path.starts_with(&item.path))),
            "Cannot edit a deleted file"
        );
        let Deletion { items, trash, lost } = plan;
        let snapshots: Vec<_> = items
            .iter()
            .map(|item| self.deleted_snapshot(&item.path, item.stamp))
            .collect();
        let roots = items
            .iter()
            .map(|item| {
                let folder = self.workspace.project.folder(&item.path);
                Ok(folder.context("Outside workspace")?.path.clone())
            })
            .collect::<Result<Vec<_>>>()?;
        self.explorer.trashing = Some(items[0].path.clone());
        cx.spawn_in(w, async move |this, cx| {
            let (items, done, error) = cx
                .background_spawn(async move {
                    let mut error = None;
                    let mut done = 0;
                    for (item, root) in items.iter().zip(&roots) {
                        let result = (|| {
                            ensure!(
                                document::Stamp::read(&item.path) == Some(item.stamp),
                                "{} changed. Check it and try again.",
                                name(&item.path)
                            );
                            if trash {
                                operations::trash(root, &item.path)
                            } else {
                                operations::delete(root, &item.path)
                            }
                        })();
                        if let Err(cause) = result {
                            error = Some(cause);
                            break;
                        }
                        done += 1;
                    }
                    (items, done, error)
                })
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.explorer.trashing = None;
                let mut items = items;
                let left = items.split_off(done);
                for (item, snapshot) in items.iter().zip(snapshots) {
                    app.history_deleted(&item.path, snapshot);
                }
                app.forget_deleted(&items, lost, w, cx);
                // Never overwrite typing that landed in the meantime.
                if !items.is_empty() && app.trust.trusted && !app.workspace_edit(edits, w, cx) {
                    app.message(
                        "warn",
                        "Files changed during deletion. Additional edits were skipped.",
                        cx,
                    );
                }
                if let Some(error) = error {
                    app.deletion_failed(left, trash, error, w, cx);
                }
            });
        })
        .detach();
        Ok(())
    }

    fn forget_deleted(
        &mut self,
        items: &[Doomed],
        lost: Vec<(PathBuf, gpui::SharedString)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        for (path, text) in lost {
            if items.iter().any(|item| path.starts_with(&item.path))
                && let Some(ix) = self.index(&path)
                && let Some(doc) = self.tabs[ix].doc()
                && doc.text == text
            {
                self.reload_encoded(ix, doc.saved.clone(), w, cx);
            }
        }
        let next = self.row_after(items);
        for item in items {
            self.workspace.remap_expansion(&item.path, None);
            self.remap_entry_state(&item.path, None, w, cx);
        }
        self.workspace.refresh();
        self.finish_remap(w, cx);
        self.send(deleted_event(items));
        self.explorer.selection.single(None);
        self.explorer.selection.cursor = next;
        self.quick_files.clear();
        self.refresh_git(cx);
        cx.notify();
    }

    /// The keyboard goes on with the next row, or else the one before.
    fn row_after(&self, items: &[Doomed]) -> Option<PathBuf> {
        let rows = self.workspace.rows();
        let gone = |path: &Path| items.iter().any(|item| path.starts_with(&item.path));
        let last = rows.iter().rposition(|row| gone(&row.path))?;
        rows[last..]
            .iter()
            .chain(rows[..last].iter().rev())
            .map(|row| &row.path)
            .find(|path| !gone(path))
            .cloned()
    }

    fn deletion_failed(
        &mut self,
        left: Vec<Doomed>,
        trash: bool,
        error: anyhow::Error,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.log(format!("Could not delete. {error:#}"));
        if !trash {
            return self.message("error", format!("{error:#}"), cx);
        }
        let prompt = w.prompt(
            PromptLevel::Warning,
            &format!(
                "{} could not go to the {BIN}. Delete permanently instead?",
                described(&left)
            ),
            Some(&format!(
                "{error:#}\nDeleting permanently cannot be undone."
            )),
            &["Delete Permanently", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(0)) {
                let paths = left.into_iter().map(|item| item.path).collect();
                let _ = this.update_in(cx, |app, w, cx| {
                    app.ask_delete(paths, false, Ask::Answered, w, cx)
                });
            }
        })
        .detach();
    }
}

pub(super) fn deleted_event(items: &[Doomed]) -> Value {
    let operations: Vec<_> = items
        .iter()
        .map(|item| json!({"operation":"delete","path":item.path,"folder":item.folder}))
        .collect();
    json!({"type":"fileOperation","operations":operations})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_takes_its_selected_contents_along() {
        let paths = ["a/b/c", "a/b", "x", "a/bc", "x", "a/b/d/e"].map(PathBuf::from);
        assert_eq!(
            outermost(paths.to_vec()),
            ["a/b", "x", "a/bc"].map(PathBuf::from)
        );
    }
}
