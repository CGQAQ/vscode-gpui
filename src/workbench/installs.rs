use super::*;
use crate::{
    installed::{self, plan::Plan},
    registry,
};
use anyhow::{Context as _, Result};

pub(super) struct PendingInstall {
    plan: Plan,
    _timeout: Task<()>,
}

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
                    format!("Local VSIX file {:?}.", name(&path)),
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
        if (self.is_installed(&item.id) || self.is_loaded(&item.id)) && !self.can_update(&item) {
            return;
        }
        self.install_package(
            item.id.clone(),
            move |dir| crate::registry::download(&item, dir),
            window,
            cx,
        );
    }

    pub(super) fn check_update(
        &mut self,
        id: String,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gallery.installing.is_some() || !self.is_installed(&id) {
            return;
        }
        let query = format!("@id:{id}");
        let pending = cx.background_spawn(async move { registry::search(&query, 0) });
        self.gallery.installing = Some(id.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                if !app.previewing(&id, true) || !app.is_installed(&id) {
                    return;
                }
                match result {
                    Err(e) => {
                        app.message("error", format!("Could not check for updates. {e:#}"), cx)
                    }
                    Ok(page) => match page.items.into_iter().next() {
                        Some(item) if installed::plan::newer(&item.version, &current) => {
                            app.preview_listing(item, w, cx)
                        }
                        _ => app.message(
                            "info",
                            format!("No newer version of {id} on Open VSX."),
                            cx,
                        ),
                    },
                }
            });
        })
        .detach();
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
        let paths = self.installed.clone();
        let session = self
            .extensions
            .iter()
            .filter(|ext| !self.is_installed(&ext.id))
            .map(|ext| ext.id.to_ascii_lowercase())
            .collect();
        let session_paths = self.extension_paths.clone();
        let scan = cx.background_spawn(async move {
            let dir = installed::for_workspace(&root)?;
            let (package, source) = stage(&dir)?;
            let mut plan = Plan::new(&dir, &paths, session, package, source)?;
            let missing = plan.missing()?;
            Ok::<_, anyhow::Error>((plan, missing))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<Plan>> = async {
                let (mut plan, mut missing) = scan.await?;
                while !missing.is_empty() {
                    let details = format!(
                        "{} requires these extensions. Their IDs will be sent to Open VSX. \
                         You can review the complete set before installation.\n\n{}",
                        plan.root().id,
                        missing.join("\n")
                    );
                    let prompt = cx.update(|w, cx| {
                        w.prompt(
                            PromptLevel::Warning,
                            "Download required extensions from Open VSX?",
                            Some(&details),
                            &["Cancel", "Download for Review"],
                            cx,
                        )
                    })?;
                    if !matches!(prompt.await, Ok(1)) {
                        return Ok(None);
                    }
                    (plan, missing) = cx
                        .background_spawn(async move {
                            plan.download(&missing)?;
                            let next = plan.missing()?;
                            Ok::<_, anyhow::Error>((plan, next))
                        })
                        .await?;
                }
                let root = plan.root();
                let (title, action) = if let Some(version) = &plan.previous {
                    (
                        format!("Update {} from {} to {}?", root.id, version, root.version),
                        "Update for Workspace",
                    )
                } else {
                    (
                        format!("Trust and install {} {}?", root.id, root.version),
                        "Install for Workspace",
                    )
                };
                let details = format!(
                    "{}\n\nThese packages run as your user whenever you reopen {workspace}. \
                     Continue only if you trust all publishers and this folder. \
                     The extension host will restart and close its panels and terminals.",
                    plan.summary()
                );
                let prompt = cx.update(|w, cx| {
                    w.prompt(
                        PromptLevel::Warning,
                        &title,
                        Some(&details),
                        &["Cancel", action],
                        cx,
                    )
                })?;
                Ok(matches!(prompt.await, Ok(1)).then_some(plan))
            }
            .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                match result {
                    Err(e) => app.message("error", format!("Install failed. {e:#}"), cx),
                    Ok(None) => {}
                    Ok(Some(_)) if session_paths != app.extension_paths => {
                        app.message("warn", "Loaded extensions changed. Try again.", cx)
                    }
                    Ok(Some(plan)) => {
                        if let Err(e) = app.test_install(plan, w, cx) {
                            app.message("error", format!("Install failed. {e:#}"), cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn test_install(
        &mut self,
        mut plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        // Host::start extracts each staged file into a private temporary directory.
        // Keep the installed list unchanged until the host reports the expected set.
        let paths = plan.testing_paths()?;
        let old = std::mem::replace(&mut self.installed, paths);
        let started = self.start_host(w, cx);
        self.installed = old;
        if !started {
            return Ok(());
        }
        let timeout = cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.finish_install(None, w, cx);
            });
        });
        self.gallery.installing = Some(plan.root().id.clone());
        self.gallery.pending_install = Some(PendingInstall {
            plan,
            _timeout: timeout,
        });
        cx.notify();
        Ok(())
    }

    // Return true if we replaced the host. Do not process the old host's event.
    pub(super) fn finish_install(
        &mut self,
        ready: Option<&[host::Extension]>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.gallery.pending_install.take() else {
            return false;
        };
        self.gallery.installing = None;
        let id = pending.plan.root().id.clone();
        let result = ready
            .context("The extension host did not finish loading.")
            .and_then(|loaded| {
                pending.plan.commit(|id, version| {
                    loaded
                        .iter()
                        .any(|ext| ext.id.eq_ignore_ascii_case(id) && ext.version == version)
                })
            });
        match result {
            Ok(paths) => {
                self.installed = paths;
                if self.previewing(&id, true) {
                    self.reload_preview(w, cx);
                }
                self.show_side(Sidebar::Extensions, w, cx);
                false
            }
            Err(error) => {
                let restarted = self.start_host(w, cx);
                self.message("error", format!("Install failed. {error:#}"), cx);
                restarted
            }
        }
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
        if self.gallery.installing.is_some() {
            return;
        }
        let before = document::Stamp::read(&path);
        let prompt = window.prompt(PromptLevel::Warning,&format!("Uninstall {} from this workspace?",name(&path)),
            Some("Removes the installed copy, restarts the host and closes extension panels and terminals. The original VSIX and extension settings are retained."), &["Cancel","Uninstall"],cx);
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if app.gallery.installing.is_some()
                    || !app.can_restart_host(cx)
                    || !app.installed.contains(&path)
                {
                    return;
                }
                let Some(dir) = path.parent() else {
                    return;
                };
                let Ok(_guard) = installed::plan::lock(dir) else {
                    app.message(
                        "error",
                        "Could not lock the extension directory. Please retry.",
                        cx,
                    );
                    return;
                };
                if before.is_none() || before != document::Stamp::read(&path) {
                    app.message(
                        "error",
                        "The installed extension changed. Reopen the workspace.",
                        cx,
                    );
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
