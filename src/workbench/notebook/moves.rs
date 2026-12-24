//! A notebook stays open when its file gets another name, with its cells,
//! their outputs and all that Undo can take back.
use super::*;
use crate::host::notebook::Address;
use crate::workspace::resource::Operation;
use anyhow::ensure;

impl Notebook {
    /// Whether the file can get another name now.
    pub(in crate::workbench) fn check_move(&self) -> anyhow::Result<()> {
        ensure!(
            self.cells.iter().all(|cell| !cell.running),
            "Wait until the cells of {} have run before changing its path.",
            self.title
        );
        ensure!(
            !self.disconnected && !self.is_interactive() && !self.saving(),
            "Close {} before changing its path.",
            self.title
        );
        Ok(())
    }

    /// Give all texts their new addresses. Answers the old and the new ones.
    fn readdress(&mut self, address: Address) -> Vec<(PathBuf, PathBuf)> {
        self.address = Some(address);
        let home = self.home();
        let mut moved = vec![];
        let mut follow = |handle: u64, doc: &mut Document| {
            doc.title = home.title.clone();
            let old = std::mem::replace(&mut doc.address, home.key(handle));
            moved.extend(old.zip(doc.address.clone()));
        };
        for cell in self.cells.iter_mut().chain(self.retired.values_mut()) {
            follow(cell.handle, &mut cell.doc);
        }
        for (handle, face) in self.history.faces_mut() {
            follow(handle, &mut face.doc);
        }
        moved
    }
}

impl Workbench {
    fn notebooks_under(&self, folder: &Path) -> impl Iterator<Item = &Notebook> {
        self.tabs.iter().filter_map(move |tab| match tab {
            Tab::Notebook(book) if book.path.as_ref()?.starts_with(folder) => Some(&**book),
            _ => None,
        })
    }

    /// Whether an edit can do this to the files of open notebooks.
    pub(in crate::workbench) fn check_notebooks(&self, ops: &[Operation]) -> anyhow::Result<()> {
        let mut gone = vec![];
        for op in ops {
            match op {
                Operation::Rename { path, new_path } => {
                    for book in self.notebooks_under(path) {
                        book.check_move()?;
                    }
                    let taken = self.notebook_index(new_path).is_some();
                    ensure!(
                        !taken || gone.contains(&new_path),
                        "An editor at the destination is already open."
                    );
                    gone.push(path);
                }
                Operation::Delete { path, .. } => {
                    for book in self.notebooks_under(path) {
                        ensure!(
                            !book.dirty && !book.saving(),
                            "Save or close {} before deleting it.",
                            book.title
                        );
                    }
                    gone.push(path);
                }
                Operation::Create { .. } => {}
            }
        }
        Ok(())
    }

    /// The open notebooks whose files get other contents.
    pub(in crate::workbench) fn refilled_notebooks(&self, ops: &[Operation]) -> Vec<PathBuf> {
        let created = ops.iter().filter_map(|op| match op {
            Operation::Create { path, .. } => Some(path),
            _ => None,
        });
        let deleted = |path: &Path| {
            let is =
                |op: &Operation| matches!(op, Operation::Delete { path: own, .. } if own == path);
            ops.iter().any(is)
        };
        let open = created.filter(|path| deleted(path) && self.notebook_index(path).is_some());
        open.cloned().collect()
    }

    /// Read them again.
    pub(in crate::workbench) fn refill_notebooks(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            let Some(ix) = self.notebook_index(path) else {
                continue;
            };
            if let Tab::Notebook(book) = &self.tabs[ix] {
                self.send(json!({"type":"notebook", "op":"close", "id":book.id}));
            }
            self.wait_as_page(ix, path.clone(), w, cx);
            self.ask_for_notebook(path, cx);
        }
    }

    /// A file or a folder has another name, and notebooks go along with it.
    pub(in crate::workbench) fn move_notebooks(&mut self, from: &Path, to: &Path) {
        let mut events = vec![];
        for tab in &mut self.tabs {
            let Tab::Notebook(book) = tab else { continue };
            let rest = book
                .path
                .as_ref()
                .and_then(|own| own.strip_prefix(from).ok());
            let path = match rest {
                // Joining an empty path would add a separator.
                Some(rest) if rest.as_os_str().is_empty() => to.to_owned(),
                Some(rest) => to.join(rest),
                None => continue,
            };
            book.title = name(&path);
            // The file with what is not saved tells where it belongs.
            book.draft.changed();
            events.push(json!({"type":"notebook", "op":"move", "id":book.id, "path":path}));
            book.path = Some(path);
        }
        for event in events {
            self.send(event);
        }
    }

    /// The host knows the notebook by its new name.
    pub(super) fn notebook_moved(&mut self, ix: usize, address: Address, cx: &mut Context<Self>) {
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        let moved = book.readdress(address);
        book.configure_cells(&self.settings, self.host.as_ref(), cx);
        let new = |old: &Path| moved.iter().find(|(key, _)| key == old).map(|(_, new)| new);
        for problems in [&mut self.problems, &mut self.quiet_problems] {
            problems.retain(|problem| new(&problem.path).is_none());
        }
        let mut stops = false;
        for point in &mut self.debug.points {
            if let Some(path) = new(&point.path) {
                point.path = path.clone();
                stops = true;
            }
        }
        if stops {
            self.send(json!({"type":"debug", "action":"sync", "points":self.debug.points}));
        }
        self.refresh_problems();
        self.sync_debug_markers(cx);
        self.sync_diagnostics(cx);
        self.sync_tabs();
    }
}
