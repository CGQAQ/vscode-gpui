//! A window with several folders and no workspace file, or with one that has no
//! name yet. Nothing leads back to this group of folders, so ask whether to
//! save it before the window leaves.
use super::*;
use projects::untitled::{discard, is_untitled};

const KEY: &str = "window.confirmSaveUntitledWorkspace";
pub(super) const QUESTION: &str = "Do you want to save your workspace configuration as a file?";

/// The workspace that a window was saved as. Its editors go there with the
/// last step of leaving.
pub(in crate::workbench) struct SavedAs {
    project: workspace::Project,
    /// Whether unsaved text is not wanted any more.
    pub discard: bool,
}

impl Workbench {
    /// Whether leaving forgets which folders were together.
    pub(in crate::workbench) fn asks_to_save_workspace(
        &self,
        next: &Next,
        w: &Window,
        cx: &App,
    ) -> bool {
        let project = &self.workspace.project;
        let several = project.file.is_none() && project.folders.len() > 1;
        (several || is_untitled(project))
            && self.settings.get(KEY, "") != false
            && self.leaves_project(next, w, cx)
    }

    fn leaves_project(&self, next: &Next, w: &Window, cx: &App) -> bool {
        match next {
            // The last window opens again at the next start.
            Next::Close => cx.try_global::<Windows>().is_some() && !ends(w, cx),
            Next::Open { project, .. } => {
                let file = &self.workspace.project.file;
                file.is_none() || *file != project.file
            }
            Next::Reload { .. } => false,
        }
    }

    /// Whether the file of this workspace goes away with the window.
    pub(in crate::workbench) fn leaves_untitled(&self, next: &Next, w: &Window, cx: &App) -> bool {
        is_untitled(&self.workspace.project) && self.leaves_project(next, w, cx)
    }

    pub(super) fn discard_untitled(&mut self, project: &workspace::Project, cx: &App) {
        let gone = recent::profile(cx).and_then(|home| discard(&home, project));
        if let Err(error) = gone {
            self.log(format!("Could not remove the workspace file. {error:#}"));
        }
    }

    pub(super) fn leave_workspace(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        self.saved_as = None;
        if !self.asks_to_save_workspace(&next, w, cx) {
            return self.leave_now(next, w, cx);
        }
        crate::workbench::front::bring(w, cx);
        let answer = w.ask(
            PromptLevel::Warning,
            QUESTION,
            Some("Save your workspace if you plan to open it again."),
            &["Save", "Don't Save", "Always Discard", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let left = this.update_here(cx, |app, w, cx| {
                match answer {
                    Ok(0) => app.save_and_leave(next, w, cx),
                    Ok(1) => app.leave_now(next, w, cx),
                    Ok(2) => match app.write_preference(false, KEY, json!(false), cx) {
                        Ok(()) => app.leave_now(next, w, cx),
                        Err(error) => {
                            app.message("error", format!("{error:#}"), cx);
                            stay(cx);
                        }
                    },
                    _ => stay(cx),
                };
            });
            if left.is_err() {
                let _ = cx.update(|_, cx| stay(cx));
            }
        })
        .detach();
    }

    fn save_and_leave(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        let project = self.workspace.project.clone();
        let path = self.ask_path(self.workspace_ask(&project), w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let path = path.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(path) = path else {
                    return stay(cx);
                };
                match projects::save_copy(&project, path) {
                    Ok(saved) => {
                        if let Err(error) = app.copy_trust(&saved) {
                            app.log(format!("Could not keep workspace trust. {error:#}"));
                        }
                        if let Some(entry) = recent::Entry::project(&saved) {
                            app.record_recent(entry, cx);
                        }
                        app.saved_as = Some(SavedAs {
                            project: saved,
                            discard: false,
                        });
                        app.leave_now(next, w, cx);
                    }
                    Err(error) => {
                        app.message("error", format!("{error:#}"), cx);
                        stay(cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Give the editors to the workspace that was saved.
    pub(super) fn hand_over(&mut self, cx: &mut Context<Self>) {
        let Some(SavedAs { project, discard }) = self.saved_as.take() else {
            return;
        };
        match self.prepare_session_move(&project, discard) {
            Ok(session) => {
                let old = self.session.clone();
                self.apply_session_move(session, cx);
                self.move_stored_shells(old);
            }
            Err(error) => self.log(format!(
                "The new workspace starts without editors. {error:#}"
            )),
        }
    }
}
