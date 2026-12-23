use super::*;
use gpui_kit::component::input::TextareaState;

pub(in crate::workbench) struct CommitBox {
    pub input: Entity<TextareaState>,
    pub running: bool,
}

impl CommitBox {
    pub(in crate::workbench) fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(1, 10)
                .placeholder(if cfg!(target_os = "macos") {
                    "Message (⌘Enter to commit)"
                } else {
                    "Message (Ctrl+Enter to commit)"
                })
        });
        cx.subscribe(&input, |app, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if input == app.git_commit.input {
                    let text = input.read(cx).value();
                    app.note_message(app.git_place(), &text);
                }
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            running: false,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn commit_staged(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(cx) {
            return;
        }
        if self.git_update.is_some()
            || self.git_commit.running
            || self.git_commit.input.read(cx).is_composing()
        {
            return;
        }
        let message = self.git_commit.input.read(cx).value().to_string();
        let plan = match self.git.prepare_commit(message) {
            Ok(plan) => plan,
            Err(err) => {
                self.show_side(Sidebar::Git, w, cx);
                if !self.git.branch.is_empty() {
                    w.focus(&self.git_commit.input.focus_handle(cx), cx);
                }
                return self.message("warn", err.to_string(), cx);
            }
        };
        let count = plan.count();
        let question = format!(
            "Commit {count} staged {} to {}?",
            if count == 1 { "file" } else { "files" },
            self.git.branch
        );
        let detail = format!(
            "{}\n\nGit may run hooks, filters and signing tools as your user. Only commit if you trust this repository.",
            plan.root.display(),
        );
        let prompt = w.prompt(
            PromptLevel::Warning,
            &question,
            Some(&detail),
            &["Commit", "Cancel"],
            cx,
        );
        self.git_commit.running = true;
        self.git_task = None;
        let workspace = self.git_root().to_owned();
        let place = self.git_place();
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(0))
                || !matches!(this.update(cx, |app, cx| app.require_trust(cx)), Ok(true))
            {
                let _ = this.update(cx, |app, cx| {
                    app.git_commit.running = false;
                    cx.notify();
                });
                return;
            }
            let (result, message, git) = cx
                .background_spawn(async move {
                    (plan.run(), plan.message, Repository::load(&workspace))
                })
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.git_task = None;
                app.git_commit.running = false;
                app.git = git;
                app.look_at_graph(cx);
                app.sync_blame(true, cx);
                match result {
                    Ok(()) => {
                        // Text that was typed meanwhile stays.
                        let mut text = app.git_commit.input.read(cx).value();
                        if text.as_ref() == message {
                            text = "".into();
                            app.git_commit
                                .input
                                .update(cx, |input, cx| input.set_value("", w, cx));
                        }
                        app.message_replaced(place, &message, &text);
                        app.message("info", "Committed staged changes.", cx);
                    }
                    Err(err) => app.message("error", format!("{err:#}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
