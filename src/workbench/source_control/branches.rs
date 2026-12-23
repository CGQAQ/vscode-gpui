use super::*;

impl Workbench {
    pub(in crate::workbench) fn pick_branch(
        &mut self,
        create: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_update.is_some() || self.git_commit.running {
            return;
        }
        let root = self.git_root().to_owned();
        let load = cx.background_spawn(async move { Branches::load(&root) });
        let task = cx.spawn_in(w, async move |this, cx| {
            let list = load.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if !matches!(app.picker, Some(Picker::Branches { .. })) {
                    return;
                }
                match list {
                    Ok(branches) if create => app.pick(Picker::NewBranch(branches), w, cx),
                    Ok(branches) => {
                        if let Some(Picker::Branches { list, .. }) = &mut app.picker {
                            *list = Some(branches);
                            app.filter(cx);
                        }
                    }
                    Err(e) => {
                        app.dismiss(w, cx);
                        app.message("warn", format!("{e:#}"), cx);
                    }
                }
            });
        });
        self.pick(
            Picker::Branches {
                list: None,
                _load: task,
            },
            w,
            cx,
        );
    }

    pub(in crate::workbench) fn confirm_branch(
        &mut self,
        branches: Branches,
        name: String,
        create: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_update.is_some()
            || self.git_commit.running
            || !self.require_trust(cx)
            || name.is_empty()
            || (!create && name == branches.current)
        {
            return;
        }
        if name.len() > 1024 || name.contains(char::is_control) || name.starts_with('-') {
            return self.message("warn", "Invalid branch name.", cx);
        }
        let action = if create {
            "Create and switch to"
        } else {
            "Switch to"
        };
        let title = format!("{action} {name}?");
        let details = format!(
            "{}\n\nCurrent branch    {}\n\nThis updates the entire worktree. Git may run hooks and filters. Unsaved edits stay in the editor.",
            branches.root.display(),
            branches.current
        );
        let prompt = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&details),
            &[
                if create {
                    "Create and Switch"
                } else {
                    "Switch"
                },
                "Cancel",
            ],
            cx,
        );
        self.git_update = Some(branches.root.clone());
        self.git_task = None;
        let root = self.git_root().to_owned();
        cx.spawn_in(w, async move |this, cx| {
            let approved = matches!(prompt.await, Ok(0));
            let ready = this.update(cx, |app, cx| {
                if !approved || !app.require_trust(cx) {
                    app.git_update = None;
                    cx.notify();
                    return false;
                }
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let (result, git) = cx
                .background_spawn(async move {
                    let result = branches.switch(&name, create);
                    (result, Repository::load(&root))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.git_update = None;
                app.git_task = None;
                app.git_diff = None;
                app.git = git;
                app.look_at_graph(cx);
                app.sync_blame(true, cx);
                app.workspace.refresh();
                match result {
                    Ok(()) => app.message("info", format!("Switched to {}.", app.git.branch), cx),
                    Err(e) => app.message("error", format!("{e:#}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
