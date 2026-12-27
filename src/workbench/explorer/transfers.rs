//! Native, window-local Cut/Copy, paste and drop. A copy gets a free name at
//! once. A move that meets another file, or one that settings ask about, is
//! reviewed first. The extension host receives one homogeneous batch only
//! after the names are final.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use transfer::{Action, Naming, Plan, Selection, Staged};
use transfers_there::Wish;

pub(in crate::workbench) struct Review {
    plan: Plan,
    prompt: String,
    /// The setting that asks for this review.
    setting: Option<&'static str>,
    open: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ask {
    /// Only when a move meets another file, or something would be replaced.
    Conflicts,
    Always(&'static str),
}

/// A workflow holds a copy with this until somebody cancels it.
#[cfg(feature = "smoke")]
pub(in crate::workbench) static HELD: AtomicBool = AtomicBool::new(false);

/// This row stands below all files.
const STOP_ASKING: usize = usize::MAX - 1;

fn plural(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

impl Review {
    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    pub fn choices(&self, ws: &Workspace, mut add: impl FnMut(usize, &str, &str)) {
        let plan = &self.plan;
        let verb = if plan.action == Action::Copy {
            "Copy"
        } else {
            "Move"
        };
        let count = plan.entries.iter().filter(|entry| !entry.skip).count();
        let chosen = || plan.entries.iter().filter(|entry| !entry.skip);
        let replaced = chosen().filter(|entry| entry.replaces()).count();
        let conflicts = chosen().filter(|entry| entry.conflict).count() - replaced;
        let mut suffix = String::new();
        if conflicts > 0 {
            let conflicts = plural(conflicts, "name conflict", "name conflicts");
            suffix += &format!(" · Keep both for {conflicts}");
        }
        if replaced > 0 {
            suffix += &format!(" · Replace {}", plural(replaced, "item", "items"));
        }
        if count != 0 {
            add(
                0,
                &format!("{verb} {}{suffix}", plural(count, "item", "items")),
                &workspace::full_label(plan.folder()),
            );
        }
        add(1, "Cancel", "Leave all files unchanged");
        for (index, item) in plan.entries.iter().enumerate() {
            let state = if item.skip {
                "Skip"
            } else if item.replaces() {
                "Replace"
            } else if item.conflict {
                "Keep both"
            } else {
                verb
            };
            let to = name(&item.to);
            add(
                index + 2,
                &format!("{state} · {to}"),
                &format!("from {}", ws.project.label(item.from())),
            );
        }
        if self.setting.is_some() && count != 0 {
            add(STOP_ASKING, "Move and Don’t Ask Again", "");
        }
    }
}

pub(super) struct CopyWork {
    cancel: Arc<AtomicBool>,
    /// To another disk.
    pub moves: bool,
    /// The step of Undo that this is.
    pub origin: Origin,
}

impl CopyWork {
    /// For files that aren't on a disk here. They keep the step of Undo
    /// themselves.
    pub fn new(cancel: Arc<AtomicBool>, moves: bool) -> Self {
        Self {
            cancel,
            moves,
            origin: Origin::User,
        }
    }
}

impl Drop for CopyWork {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) fn event(plan: &Plan) -> Value {
    let operations: Vec<_> = plan.entries.iter().map(|item| match plan.action {
        Action::Move => json!({"operation":"rename","path":item.from(),"newPath":item.to,"folder":item.folder()}),
        Action::Copy => json!({"operation":"create","path":item.to,"folder":item.folder()}),
    }).collect();
    json!({"type":"fileOperation","operations":operations})
}

impl Workbench {
    pub(super) fn capture_transfer(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.busy() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        let paths = self.explorer.selection.targets(&self.workspace, true);
        let action = if cut { Action::Move } else { Action::Copy };
        let is_there = |path: &PathBuf| crate::remote::is(path);
        let selection = match self.is_off_disk() || paths.iter().any(is_there) {
            true => self.select_there(action, &paths),
            false => Selection::capture(&self.workspace.project, action, &paths),
        };
        self.explorer.clipboard = match selection {
            Ok(selection) => {
                // Editors and other windows can paste them as well.
                clipboard::files::put_files(&paths, cx);
                self.explorer.passed = self.clipboard_files(cx);
                Some(selection)
            }
            Err(error) => {
                self.message("warn", format!("{error:#}"), cx);
                None
            }
        };
        w.focus(&self.explorer.focus, cx);
        cx.notify();
    }

    /// Nothing is cut or copied any more.
    pub(super) fn forget_copied(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.explorer.clipboard.take().is_some();
        if had {
            clipboard::files::forget_files(&self.explorer.passed, cx);
            cx.notify();
        }
        had
    }

    pub(super) fn naming(&self) -> Naming {
        let strategy = self.settings.get("explorer.incrementalNaming", "");
        Naming::parse(strategy.as_str().unwrap_or_default())
    }

    /// Paste into the folder, or next to the file. A copy of a folder goes
    /// next to that folder.
    pub(super) fn paste_at(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let outside = self.outside_files(cx);
        let copied = match &outside {
            Some(paths) => paths.iter().any(|copied| copied == path),
            None => (self.explorer.clipboard.as_ref()).is_some_and(|clip| clip.holds(path)),
        };
        let folder = match path.parent() {
            Some(parent)
                if !self.workspace.project.is_root(path) && (copied || !self.is_folder(path)) =>
            {
                parent
            }
            _ => path,
        };
        let folder = folder.to_owned();
        if let Some(paths) = outside {
            return self.paste_outside(paths, folder, w, cx);
        }
        let Some(selection) = &self.explorer.clipboard else {
            return self.message("info", "Cut or copy files first.", cx);
        };
        let carried = selection.carried();
        let carried = carried.map(|(action, items)| (action, items.to_vec()));
        let there = crate::remote::is(&folder);
        if let Some((action, items)) = carried.or_else(|| there.then(|| selection.loose())) {
            let wish = Wish {
                action,
                items,
                folder,
                naming: self.naming(),
                ask: Ask::Conflicts,
                open: true,
            };
            return self.transfer_there(wish, w, cx);
        }
        let plan = selection.plan(&self.workspace.project, &folder, self.naming());
        self.transfer(plan, Ask::Conflicts, true, w, cx);
    }

    pub(in crate::workbench) fn drop_into(
        &mut self,
        paths: &[PathBuf],
        folder: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = w.modifiers();
        let copy = if cfg!(target_os = "macos") {
            mods.alt
        } else {
            mods.control
        };
        let action = if copy { Action::Copy } else { Action::Move };
        // Files that are already in the folder stay there.
        let paths: Vec<_> = paths
            .iter()
            .filter(|path| copy || path.parent() != Some(folder) && path.as_path() != folder)
            .cloned()
            .collect();
        if paths.is_empty() {
            return;
        }
        let setting = "explorer.confirmDragAndDrop";
        let ask = if !copy && self.settings.get(setting, "") != false {
            Ask::Always(setting)
        } else {
            Ask::Conflicts
        };
        let is_there = |path: &Path| crate::remote::is(path);
        if self.is_off_disk() || is_there(folder) || paths.iter().any(|path| is_there(path)) {
            return match self.select_there(action, &paths) {
                Ok(selection) => {
                    let wish = Wish {
                        action,
                        items: selection.carried().unwrap_or((action, &[])).1.to_vec(),
                        folder: folder.to_owned(),
                        naming: self.naming(),
                        ask,
                        open: copy,
                    };
                    self.transfer_there(wish, w, cx)
                }
                Err(error) => self.message("warn", format!("{error:#}"), cx),
            };
        }
        let project = &self.workspace.project;
        let plan = Selection::capture(project, action, &paths)
            .and_then(|selection| selection.plan(project, folder, self.naming()));
        self.transfer(plan, ask, copy, w, cx);
    }

    pub(super) fn transfer(
        &mut self,
        plan: Result<Plan>,
        ask: Ask,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer.busy() || self.picker.is_some() {
            return self.message("info", "Finish the pending operation first.", cx);
        }
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => return self.message("warn", format!("{error:#}"), cx),
        };
        let copy = plan.action == Action::Copy;
        let setting = match ask {
            Ask::Always(setting) => Some(setting),
            Ask::Conflicts => None,
        };
        let conflict = |entry: &transfer::Item| entry.replaces() || !copy && entry.conflict;
        if setting.is_none() && !plan.entries.iter().any(conflict) {
            return self.run_transfer(plan, open, w, cx);
        }
        let what = if copy {
            "Copy saved files"
        } else {
            "Move files"
        };
        let prompt = format!("{what} · Select an item to skip or include it. Esc cancels.");
        let review = Review {
            plan,
            prompt,
            setting,
            open,
        };
        self.pick(Picker::Transfer(Box::new(review)), w, cx);
    }

    fn run_transfer(&mut self, mut plan: Plan, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        plan.entries.retain(|entry| !entry.skip);
        let op = Operation {
            path: plan.folder().to_owned(),
            folder: true,
            kind: Kind::Transfer(Box::new(plan), open),
            origin: Origin::User,
        };
        if let Err(error) = self.begin_file_operation(op, w, cx) {
            self.message("warn", format!("{error:#}"), cx);
        }
    }

    pub(in crate::workbench) fn choose_transfer(
        &mut self,
        mut review: Box<Review>,
        item: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        w.focus(&self.explorer.focus, cx);
        match item {
            Some(row @ (0 | STOP_ASKING)) => {
                if row == STOP_ASKING
                    && let Some(setting) = review.setting
                {
                    self.remember_answer(setting, cx);
                }
                self.run_transfer(review.plan, review.open, w, cx);
            }
            Some(row) if row >= 2 => {
                if let Some(entry) = review.plan.entries.get_mut(row - 2) {
                    entry.skip = !entry.skip;
                    self.pick(Picker::Transfer(review), w, cx);
                    if let Some(ix) = self.choices.iter().position(|choice| choice.index == row) {
                        self.selected = ix;
                        self.choice_scroll
                            .scroll_to_item(ix, ScrollStrategy::Nearest);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn validate_transfer(&self, plan: &Plan) -> Result<()> {
        ensure!(
            !self.changing_files() && !self.search.applying,
            "Finish pending file saves and edits first."
        );
        plan.validate(&self.workspace.project)?;
        for entry in &plan.entries {
            if plan.action == Action::Move {
                self.check_entry(entry.from(), false)?;
            }
            // A saved text file that a copy replaces is read again later.
            let reloads = entry.replaces() && plan.action == Action::Copy;
            ensure!(
                !self.tabs.iter().any(|tab| {
                    entry_path(tab).is_some_and(|path| {
                        path.starts_with(&entry.to)
                            && !(reloads
                                && path == entry.to
                                && matches!(tab, Tab::Doc(doc) if !doc.dirty()))
                    })
                }),
                "An editor at {} is already open.",
                entry.to.display()
            );
            // An extension knows only the file on the old disk.
            let unsaved = self.tabs.iter().filter_map(Tab::binary);
            let mut unsaved = unsaved.filter(|page| entry.apart && page.dirty);
            if let Some(page) = unsaved.find(|page| page.path.starts_with(entry.from())) {
                bail!(
                    "Save {} before moving it to another disk.",
                    name(&page.path)
                );
            }
        }
        Ok(())
    }

    pub(super) fn start_transfer(
        &mut self,
        plan: Box<Plan>,
        open: bool,
        changes: Vec<host::Change>,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !plan.needs_copies() {
            self.publish_transfer(&plan, None, changes, origin, w, cx)?;
            self.open_transferred(&plan, open, w, cx);
            return Ok(());
        }
        w.focus(&self.explorer.focus, cx);
        let cancel = Arc::new(AtomicBool::new(false));
        let moves = plan.action == Action::Move;
        self.explorer.copying = Some(CopyWork {
            cancel: cancel.clone(),
            moves,
            origin: origin.clone(),
        });
        cx.spawn_in(w, async move |this, cx| {
            let flag = cancel.clone();
            let (plan, staged) = cx
                .background_spawn(async move {
                    #[cfg(feature = "smoke")]
                    while HELD.load(Ordering::Relaxed) && !flag.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let staged = plan.stage(&flag);
                    (plan, staged)
                })
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                app.explorer.copying = None;
                let (retry, failure) = (origin.retry(), origin.failure());
                match staged.and_then(|staged| {
                    app.publish_transfer(&plan, Some(staged), changes, origin, w, cx)
                }) {
                    Ok(()) => app.open_transferred(&plan, open, w, cx),
                    Err(error) => {
                        app.explorer.history.put_back(retry);
                        let what = failure.unwrap_or_else(|| {
                            let what = if moves { "Move" } else { "Copy" };
                            format!("{what} canceled")
                        });
                        app.message("warn", format!("{what}. {error:#}"), cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    /// A file on its own opens. The keyboard stays in Explorer.
    fn open_transferred(
        &mut self,
        plan: &Plan,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let [item] = &plan.entries[..]
            && open
            && !item.folder()
        {
            let placement = host::Placement {
                preview: Some(false),
                preserve_focus: true,
                ..Default::default()
            };
            self.open_file_as(&item.to, None, true, placement, w, cx);
        }
    }

    /// What a transfer replaced goes to the Trash. The originals of files that
    /// are on another disk now are deleted.
    fn discard_leftovers(&self, left: transfer::Leftovers, cx: &mut Context<Self>) {
        if left.replaced.is_empty() && left.originals.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let failures = cx
                .background_spawn(async move {
                    let replaced = left.replaced.iter().filter_map(|old| {
                        let error = old.trash().err()?;
                        let path = old.path().display();
                        Some(format!("The replaced file is still at {path}. {error:#}"))
                    });
                    let originals = left.originals.iter().filter_map(|old| {
                        let error = old.delete().err()?;
                        Some(format!(
                            "Not everything could be deleted after the move. {error:#}"
                        ))
                    });
                    replaced.chain(originals).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                for failure in failures {
                    app.message("warn", failure, cx);
                }
                app.workspace.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    /// The open files below these paths that no other program has changed.
    fn as_on_disk<'a>(&self, moved: impl Iterator<Item = &'a Path>) -> Vec<String> {
        let moved: Vec<_> = moved.collect();
        let texts = self.tabs.iter().filter(|tab| {
            tab.doc().is_some_and(|doc| {
                let path = doc.path.as_deref();
                let path = path.filter(|path| moved.iter().any(|item| path.starts_with(item)));
                path.is_some_and(|path| doc.saved.stamp == document::Stamp::read(path))
            })
        });
        texts.map(Tab::tab_id).collect()
    }

    /// A copy is another file, but nobody has changed it.
    fn copied_away(&mut self, same: &[String], item: &transfer::Item) {
        for tab in self.tabs.iter_mut().filter(|_| item.apart) {
            let is_same = same.contains(&tab.tab_id());
            if let Some(doc) = tab.doc_mut().filter(|_| is_same)
                && let Some(path) = &doc.path
                && path.starts_with(item.from())
            {
                doc.saved.stamp = document::Stamp::read(&remap(path, item.from(), &item.to));
            }
        }
    }

    fn publish_transfer(
        &mut self,
        plan: &Plan,
        copies: Option<Staged>,
        changes: Vec<host::Change>,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        // Extension participants and staging both yield. Recheck live editors,
        // filesystem identities and every optional edit immediately before I/O.
        self.validate_transfer(plan)?;
        ensure!(
            changes
                .iter()
                .all(|c| self.workspace.project.folder(&c.path).is_some()),
            "Edit outside workspace"
        );
        let mut edits = self
            .stage_changes(changes, None, cx)
            .map_err(|error| anyhow!("{error}. File operation canceled."))?;
        let history = if plan.action == Action::Move {
            let pairs = plan
                .entries
                .iter()
                .map(|entry| (entry.from(), entry.to.as_path()))
                .collect::<Vec<_>>();
            self.plan_history_moves(&pairs)
        } else {
            Ok(None)
        };
        let moved = plan.entries.iter().filter(|item| item.apart);
        let same = self.as_on_disk(moved.map(transfer::Item::from));
        match plan.commit(&self.workspace.project, copies) {
            Ok(left) => self.discard_leftovers(left, cx),
            Err(error) => {
                self.workspace.refresh();
                self.refresh_git(cx);
                return Err(error);
            }
        }
        if plan.action == Action::Move {
            self.finish_history_moves(history);
            for item in &plan.entries {
                if item.folder() {
                    self.workspace.remap_expansion(item.from(), Some(&item.to));
                }
                self.copied_away(&same, item);
                self.remap_entry_state(item.from(), Some(&item.to), w, cx);
                for (change, _) in &mut edits {
                    if change.path.starts_with(item.from()) {
                        change.path = remap(&change.path, item.from(), &item.to);
                    }
                }
            }
            self.forget_copied(cx);
            self.finish_remap(w, cx);
        }
        self.workspace.refresh();
        self.along(|app| app.apply_changes(edits, w, cx));
        self.send(event(plan));
        self.expanded = true;
        for folder in plan.folders() {
            self.workspace.expand(folder);
        }
        let paths: Vec<_> = plan.entries.iter().map(|item| item.to.clone()).collect();
        self.explorer.selection.these(&paths);
        let step = match plan.action {
            Action::Copy => undo::copied(paths),
            Action::Move => {
                let pairs = plan.entries.iter().map(|item| (item.from(), &*item.to));
                undo::moved(&pairs.collect::<Vec<_>>())
            }
        };
        self.did(origin, step, w, cx);
        if let Some(ix) = self
            .workspace
            .rows()
            .iter()
            .position(|row| row.parts().any(|p| self.explorer.selection.contains(p)))
        {
            self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        if self.side_visible(Sidebar::Explorer) && self.picker.is_none() {
            w.focus(&self.explorer.focus, cx);
        }
        self.quick_files = Default::default();
        self.run_search(cx);
        self.refresh_git(cx);
        self.refresh_git_gutters(cx);
        self.refresh_timeline(false, cx);
        cx.notify();
        Ok(())
    }
}
