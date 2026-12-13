//! Native, window-local Cut/Copy and explicit paste/drop review. The extension
//! host receives one homogeneous batch only after the user has chosen names.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use transfer::{Action, Plan, Selection, Staged};

pub(in crate::workbench) struct Review {
    plan: Plan,
    prompt: String,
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
        let conflicts = plan
            .entries
            .iter()
            .filter(|entry| entry.conflict && !entry.skip)
            .count();
        let noun = if count == 1 { "item" } else { "items" };
        let suffix = match conflicts {
            0 => String::new(),
            1 => " · Keep both for 1 name conflict".to_owned(),
            n => format!(" · Keep both for {n} name conflicts"),
        };
        if count != 0 {
            add(
                0,
                &format!("{verb} {count} {noun}{suffix}"),
                &plan.folder.display().to_string(),
            );
        }
        add(1, "Cancel", "Leave all files unchanged");
        for (index, item) in plan.entries.iter().enumerate() {
            let state = if item.skip {
                "Skip"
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

impl Workbench {
    pub(super) fn capture_transfer(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.busy() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        let paths = self.explorer.selection.visible(&self.workspace);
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

    pub(super) fn paste_into(&mut self, folder: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let Some(selection) = &self.explorer.clipboard else {
            return self.message("info", "Cut or copy files in this Explorer first.", cx);
        };
        self.review_transfer(selection.plan(&self.workspace.project, &folder), w, cx);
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
        let project = &self.workspace.project;
        let plan = Selection::capture(project, action, paths).and_then(|s| s.plan(project, folder));
        self.review_transfer(plan, w, cx);
    }

    fn review_transfer(&mut self, plan: Result<Plan>, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.busy() || self.picker.is_some() {
            return self.message("info", "Finish the pending operation first.", cx);
        }
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => return self.message("warn", format!("{error:#}"), cx),
        };
        let what = if plan.action == Action::Copy {
            "Copy saved files"
        } else {
            "Move files"
        };
        let prompt = format!("{what} · Select an item to skip or include it. Esc cancels.");
        self.pick(Picker::Transfer(Box::new(Review { plan, prompt })), w, cx);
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
            Some(0) => {
                let mut plan = review.plan;
                plan.entries.retain(|entry| !entry.skip);
                let op = Operation {
                    path: plan.folder.clone(),
                    folder: true,
                    kind: Kind::Transfer(Box::new(plan)),
                };
                if let Err(error) = self.begin_file_operation(op, w, cx) {
                    self.message("warn", format!("{error:#}"), cx);
                }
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
            ensure!(
                !self
                    .tabs
                    .iter()
                    .any(|tab| entry_path(tab).is_some_and(|p| p.starts_with(&entry.to))),
                "An editor at {} is already open.",
                entry.to.display()
            );
        }
        Ok(())
    }

    pub(super) fn start_transfer(
        &mut self,
        plan: Box<Plan>,
        changes: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if plan.action == Action::Move {
            return self.publish_transfer(&plan, None, changes, w, cx);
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
            let _ = this.update_in(cx, |app, w, cx| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                app.explorer.copying = None;
                if let Err(error) = staged
                    .and_then(|staged| app.publish_transfer(&plan, Some(staged), changes, w, cx))
                {
                    app.message("warn", format!("Copy canceled. {error:#}"), cx);
                }
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn publish_transfer(
        &mut self,
        plan: &Plan,
        copies: Option<Staged>,
        changes: Vec<host::Change>,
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
            .context("A document changed. File operation canceled.")?;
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
        if let Err(error) = plan.commit(&self.workspace.project, copies) {
            self.workspace.refresh();
            self.refresh_git(cx);
            return Err(error);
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
        self.apply_changes(edits, w, cx);
        self.send(event(plan));
        self.expanded = true;
        self.workspace.expand(&plan.folder);
        self.explorer.selection.transferred(plan);
        if let Some(ix) = self
            .workspace
            .rows()
            .iter()
            .position(|r| self.explorer.selection.contains(&r.path))
        {
            self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        if self.sidebar == Sidebar::Explorer && self.sidebar_visible && self.picker.is_none() {
            w.focus(&self.explorer.focus, cx);
        }
        self.quick_files.clear();
        self.run_search(cx);
        self.refresh_search_editors(cx);
        self.refresh_git(cx);
        self.refresh_git_gutters(cx);
        self.refresh_timeline(false, cx);
        cx.notify();
        Ok(())
    }
}
