//! What a window does as soon as it has reached its computer.
use super::*;

const GONE: &str = "Workspace does not exist";
const OTHER: &str = "Please select another workspace to open.";

impl Workbench {
    /// Whether nobody has read yet which folders the workspace has.
    pub(in crate::workbench) fn awaits_folders(&self) -> bool {
        self.workspace_file_there().is_some() && !self.distant.has_folders
    }

    /// The file of the workspace, if it isn't on this computer.
    pub(in crate::workbench) fn workspace_file_there(&self) -> Option<&PathBuf> {
        let file = self.workspace.project.file.as_ref();
        file.filter(|file| remote::is(file))
    }

    /// The file of the workspace has come, or there is none.
    pub(in crate::workbench) fn find_folders(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.distant.has_folders {
            return self.follow_workspace_file(w, cx);
        }
        let Some(file) = self.workspace_file_there().cloned() else {
            return;
        };
        // Another question says that there is no such file.
        if disk::kept::text(&file).is_none() {
            return;
        }
        let found = workspace::Project::open(vec![file]).and_then(|project| {
            if project != self.workspace.project {
                self.adopt_folders(project, w, cx)?;
                // It is about these folders.
                self.init_trust(w, cx);
            }
            self.distant.has_folders = true;
            Ok(())
        });
        if let Err(error) = found {
            let text = format!("Could not read the workspace file. {error:#}");
            self.message("error", text, cx);
        }
    }

    /// Nobody could look for the folder before. After that, the window can ask
    /// whom the user trusts.
    pub(super) fn look_at_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let asks = self.distant.asks_for_trust;
        // Explorer shows which one of several is missing.
        let project = &self.workspace.project;
        let folder = (project.folders.first()).filter(|_| !project.multi());
        let folder = folder.map(|folder| &folder.path);
        let folder = folder.or(self.workspace_file_there()).cloned();
        if std::mem::replace(&mut self.distant.looked, true) && !asks {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            let gone = match folder {
                Some(folder) => disk::load(folder, 0).await.is_gone(),
                None => false,
            };
            let _ = this.update_here(cx, |app, w, cx| {
                let asks = std::mem::take(&mut app.distant.asks_for_trust);
                match gone {
                    true => app.ask_for_another_folder(w, cx),
                    false if asks => app.ask_for_trust(w, cx),
                    false => {}
                }
                app.settle_extensions(w, cx);
                if let Some(is_new) = app.distant.finds.take() {
                    app.find_workspaces(is_new, w, cx);
                }
            });
        })
        .detach();
    }

    fn ask_for_another_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let answers = ["Open Workspace...", "Cancel"];
        let question = w.ask(PromptLevel::Warning, GONE, Some(OTHER), &answers, cx);
        cx.spawn_in(w, async move |this, cx| {
            if question.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| {
                    let kind = match app.workspace_file_there() {
                        Some(_) => "openWorkspace",
                        None => "folder",
                    };
                    app.prompt(kind, w, cx);
                });
            }
        })
        .detach();
    }
}
