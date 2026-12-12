use super::*;
use crate::installed;

impl Workbench {
    pub(super) fn install_vsix(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions {
            self.message(
                "info",
                "Open the workspace without --disable-extensions to install a VSIX.",
                cx,
            );
            return;
        }
        if !self.can_restart_host(cx) {
            return;
        }
        let root = self.workspace.root.clone();
        let source = name(&path);
        let scan = cx.background_spawn(async move {
            installed::stage(&path, &installed::for_workspace(&root)?)
        });
        let workspace = self.workspace.root.display().to_string();
        cx.spawn_in(window, async move |this,cx| {
            let package = match scan.await {
                Ok(package) => package,
                Err(err) => {
                    let _ = this.update(cx, |app,cx| app.message("error",format!("{err:#}"),cx));
                    return;
                }
            };
            let Ok(ask) = cx.update(|w,cx| w.prompt(PromptLevel::Warning,
                &format!("Trust and install {} {}?",package.id,package.version),
                Some(&format!("{source} will run as your user whenever you reopen {workspace}. Only continue if you trust this extension and folder. Installing restarts the host and closes extension panels and terminals.")),
                &["Cancel","Install for Workspace"],cx)) else { return };
            if !matches!(ask.await,Ok(1)) { return; }
            let _ = this.update_in(cx, |app,w,cx| {
                if !app.can_restart_host(cx) { return; }
                match package.install() {
                    Ok(path) => {
                        app.installed.push(path);
                        app.start_host(w,cx);
                        app.show_side(Sidebar::Extensions,w,cx);
                    }
                    Err(err) => app.message("error",format!("{err:#}"),cx),
                }
            });
        }).detach();
    }

    pub(super) fn uninstall_vsix(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_restart_host(cx) {
            return;
        }
        let prompt = window.prompt(PromptLevel::Warning,&format!("Uninstall {} from this workspace?",name(&path)),
            Some("Removes the installed copy, restarts the host and closes extension panels and terminals. The original VSIX and extension settings are retained."), &["Cancel","Uninstall"],cx);
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if !app.can_restart_host(cx) || !app.installed.contains(&path) {
                    return;
                }
                if let Err(err) = std::fs::remove_file(&path)
                    && err.kind() != std::io::ErrorKind::NotFound
                {
                    app.message("error", format!("Uninstall failed. {err}"), cx);
                    return;
                }
                app.installed.retain(|p| p != &path);
                app.start_host(w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}
