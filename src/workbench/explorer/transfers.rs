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
                &plan.folder().display().to_string(),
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
                &format!("from {}", ws.project.relative(item.from()).display()),
            );
        }
        if self.setting.is_some() && count != 0 {
            add(STOP_ASKING, "Move and Don’t Ask Again", "");
        }
    }
}

pub(super) struct CopyWork(Arc<AtomicBool>);

impl Drop for CopyWork {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(super) fn event(plan: &Plan) -> Value {
    let operations: Vec<_> = plan.entries.iter().map(|item| match plan.action {
        Action::Move => json!({"operation":"rename","path":item.from(),"newPath":item.to,"folder":item.folder()}),
        Action::Copy => json!({"operation":"create","path":item.to,"folder":item.folder()}),
    }).collect();
    json!({"type":"fileOperation","operations":operations})
}

pub(super) const MOVING: &str = "Copying and moving files";

impl Workbench {
    pub(super) fn capture_transfer(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_distant(MOVING, cx) {
            return;
        }
        if self.explorer.busy() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        let paths = self.explorer.selection.targets(&self.workspace, true);
        self.explorer.passed = self.clipboard_files(cx);
        let action = if cut { Action::Move } else { Action::Copy };
        self.explorer.clipboard = match Selection::capture(&self.workspace.project, action, &paths)
        {
            Ok(selection) => Some(selection),
            Err(error) => {
                self.message("warn", format!("{error:#}"), cx);
                None
            }
        };
        w.focus(&self.explorer.focus, cx);
        cx.notify();
    }

    pub(super) fn naming(&self) -> Naming {
        let strategy = self.settings.get("explorer.incrementalNaming", "");
        Naming::parse(strategy.as_str().unwrap_or_default())
    }

    /// Paste into the folder, or next to the file. A copy of a folder goes
    /// next to that folder.
    pub(super) fn paste_at(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_distant(MOVING, cx) {
            return;
        }
        let outside = self.outside_files(cx);
        let copied = match &outside {
            Some(paths) => paths.iter().any(|copied| copied == path),
            None => (self.explorer.clipboard.as_ref()).is_some_and(|clip| clip.holds(path)),
        };
        let folder = match path.parent() {
            Some(parent) if !self.workspace.project.is_root(path) && (copied || !path.is_dir()) => {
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
        if self.is_distant(MOVING, cx) {
            return;
        }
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
        let project = &self.workspace.project;
        let plan = Selection::capture(project, action, &paths)
            .and_then(|selection| selection.plan(project, folder, self.naming()));
        let setting = "explorer.confirmDragAndDrop";
        let ask = if !copy && self.settings.get(setting, "") != false {
            Ask::Always(setting)
        } else {
            Ask::Conflicts
        };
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
        if plan.action == Action::Move {
            self.publish_transfer(&plan, None, changes, origin, w, cx)?;
            self.open_transferred(&plan, open, w, cx);
            return Ok(());
        }
        w.focus(&self.explorer.focus, cx);
        let cancel = Arc::new(AtomicBool::new(false));
        self.explorer.copying = Some(CopyWork(cancel.clone()));
        cx.spawn_in(w, async move |this, cx| {
            let flag = cancel.clone();
            let (plan, staged) = cx
                .background_spawn(async move {
                    let staged = plan.stage(&flag);
                    (plan, staged)
                })
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                app.explorer.copying = None;
                match staged.and_then(|staged| {
                    app.publish_transfer(&plan, Some(staged), changes, origin, w, cx)
                }) {
                    Ok(()) => app.open_transferred(&plan, open, w, cx),
                    Err(error) => app.message("warn", format!("Copy canceled. {error:#}"), cx),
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

    /// What a transfer replaced goes to the Trash.
    fn discard_replaced(&self, replaced: Vec<transfer::Replaced>, cx: &mut Context<Self>) {
        if replaced.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let left = cx
                .background_spawn(async move {
                    replaced
                        .iter()
                        .filter_map(|old| Some((old.path().to_owned(), old.trash().err()?)))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                for (path, error) in left {
                    app.message(
                        "warn",
                        format!(
                            "The replaced file is still at {}. {error:#}",
                            path.display()
                        ),
                        cx,
                    );
                }
                app.workspace.refresh();
                cx.notify();
            });
        })
        .detach();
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
        match plan.commit(&self.workspace.project, copies) {
            Ok(replaced) => self.discard_replaced(replaced, cx),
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
                self.remap_entry_state(item.from(), Some(&item.to), w, cx);
                for (change, _) in &mut edits {
                    if change.path.starts_with(item.from()) {
                        change.path = remap(&change.path, item.from(), &item.to);
                    }
                }
            }
            self.explorer.clipboard = None;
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
        self.refresh_search_editors(cx);
        self.refresh_git(cx);
        self.refresh_git_gutters(cx);
        self.refresh_timeline(false, cx);
        cx.notify();
        Ok(())
    }
}
