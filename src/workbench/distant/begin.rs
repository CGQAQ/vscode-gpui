//! What a window does as soon as it has reached its computer.
use super::*;

const GONE: &str = "Workspace does not exist";
const OTHER: &str = "Please select another workspace to open.";

impl Workbench {
    /// Nobody could look for the folder before. After that, the window can ask
    /// whom the user trusts.
    pub(super) fn look_at_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let asks = self.distant.asks_for_trust;
        // Explorer shows which one of several is missing.
        let project = &self.workspace.project;
        let folder = (project.folders.first()).filter(|_| !project.multi());
        let folder = folder.map(|folder| folder.path.clone());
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
            });
        })
        .detach();
    }

    fn ask_for_another_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let answers = ["Open Workspace...", "Cancel"];
        let question = w.ask(PromptLevel::Warning, GONE, Some(OTHER), &answers, cx);
        cx.spawn_in(w, async move |this, cx| {
            if question.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| app.prompt("folder", w, cx));
            }
        })
        .detach();
    }
}
