use super::*;
use crate::installed;

impl Workbench {
    pub(super) fn install_vsix(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.install_package(
            name(&path),
            move |dir| {
                Ok((
                    installed::stage(&path, dir)?,
                    format!("Local VSIX file {}.", name(&path)),
                ))
            },
            window,
            cx,
        );
    }

    pub(super) fn install_listing(
        &mut self,
        item: crate::registry::Listing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_installed(&item.id) || self.is_loaded(&item.id) {
            return;
        }
        self.install_package(
            item.id.clone(),
            move |dir| crate::registry::download(&item, dir),
            window,
            cx,
        );
    }

    fn install_package(
        &mut self,
        label: String,
        stage: impl FnOnce(&Path) -> anyhow::Result<(installed::Staged, String)> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions {
            self.message(
                "info",
                "Reopen without --disable-extensions to install extensions.",
                cx,
            );
            return;
        }
        if self.gallery.installing.is_some() {
            self.message(
                "info",
                "An extension installation is already in progress.",
                cx,
            );
            return;
        }
        if !self.can_restart_host(cx) {
            return;
        }
        self.gallery.installing = Some(label);
        cx.notify();
        let root = self.workspace.root.clone();
        let workspace = root.display().to_string();
        let scan = cx.background_spawn(async move { stage(&installed::for_workspace(&root)?) });
        cx.spawn_in(window, async move |this, cx| {
            let (package, source) = match scan.await {
                Ok(result) => result,
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        app.gallery.installing = None;
                        app.message("error", format!("Install failed. {err:#}"), cx);
                        cx.notify();
                    });
                    return;
                }
            };
            let details = format!(
                "{source}\n\nThis extension will run as your user whenever you reopen {workspace}. Only continue if you trust this extension and folder. Installing restarts the host and closes extension panels and terminals."
            );
            let Ok(ask) = cx.update(|w, cx| w.prompt(
                PromptLevel::Warning,
                &format!("Trust and install {} {}?", package.id, package.version),
                Some(&details),
                &["Cancel", "Install for Workspace"], cx,
            )) else { return };
            let confirmed = matches!(ask.await, Ok(1));
            let _ = this.update_in(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                if !confirmed || !app.can_restart_host(cx) {
                    return;
                }
                match package.install() {
                    Ok(path) => {
                        app.installed.push(path.clone());
                        if app.start_host(w, cx) {
                            app.show_side(Sidebar::Extensions, w, cx);
                        } else if std::fs::remove_file(&path).is_ok() {
                            app.installed.pop();
                        } else {
                            app.message("error", "Could not roll back installation. Uninstall the extension before reopening this workspace.", cx);
                        }
                    }
                    Err(err) => app.message("error", format!("{err:#}"), cx),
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
