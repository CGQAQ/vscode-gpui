use super::*;
use repository::actions::{Action, Plan};

impl Workbench {
    fn git_action_ready(&mut self, action: Action, cx: &mut Context<Self>) -> bool {
        if self.git_update.is_some() || self.git_commit.running || !self.require_trust(cx) {
            return false;
        }
        if self.folder_changes.pending
            || (action.changes_files()
                && (self.explorer.busy()
                    || self.search.applying
                    || self.changing_files()
                    || self.tabs.iter().any(|tab| {
                        tab.path().is_some_and(|p| p.starts_with(self.git_root()))
                            && (tab.dirty()
                                || tab
                                    .editor()
                                    .is_some_and(|editor| editor.read(cx).is_composing()))
                    })))
        {
            self.message(
                "warn",
                "Finish file operations and save editors in this repository first.",
                cx,
            );
            return false;
        }
        true
    }

    pub(super) fn start_git_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.git_action_ready(action, cx) {
            return;
        }
        let root = self.git_root().to_owned();
        self.git_update = Some(root.clone());
        self.git_task = None;
        let load = cx.background_spawn(async move { Plan::prepare(&root, action) });
        cx.spawn_in(w, async move |this, cx| {
            let result = load.await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.git_update = None;
                cx.notify();
                if !app.git_action_ready(action, cx) {
                    return;
                }
                match result {
                    Ok(plan) if plan.root != app.git_root() => {}
                    Ok(plan) if action == Action::Apply => {
                        app.pick(Picker::GitStashes(Box::new(plan)), w, cx)
                    }
                    Ok(plan) => app.approve_git_action(plan, 0, w, cx),
                    Err(err) => app.message("warn", err.to_string(), cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::workbench) fn approve_git_action(
        &mut self,
        plan: Plan,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = plan.action;
        if self.git_root() != plan.root || !self.git_action_ready(action, cx) {
            return;
        }
        let detail = match plan.review(index) {
            Ok(detail) => detail,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        let question = format!("Git: {}?", action.label());
        let prompt = w.prompt(
            PromptLevel::Warning,
            &question,
            Some(&detail),
            &["Cancel", action.label()],
            cx,
        );
        self.git_update = Some(plan.root.clone());
        self.git_task = None;
        cx.spawn_in(w, async move |this, cx| {
            let approved = matches!(prompt.await, Ok(1));
            let ready = this.update(cx, |app, cx| {
                app.git_update = None;
                cx.notify();
                if !approved || app.git_root() != plan.root || !app.git_action_ready(action, cx) {
                    return false;
                }
                app.git_update = Some(plan.root.clone());
                app.git_task = None;
                app.message("info", format!("Git: {} in progress…", action.label()), cx);
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let (result, git) = cx
                .background_spawn(async move { (plan.run(index), Repository::load(&plan.root)) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.git_update = None;
                app.git_task = None;
                app.git_diff = None;
                if !app.require_trust(cx) {
                    return;
                }
                app.git = git;
                app.look_at_graph(cx);
                app.send(json!({"type":"gitUpdated"}));
                if action.changes_files() {
                    app.workspace.refresh();
                    app.refresh_git_gutters(cx);
                    app.sync_blame(true, cx);
                    app.refresh_timeline(false, cx);
                }
                match result {
                    Ok(text) => app.message("info", text, cx),
                    Err(err) => app.message("error", err.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
