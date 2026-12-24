//! Dedicated offline picker. Even opening the list must never contact a registry.
use super::*;
use installed::plan::offline::Catalog;

pub(in crate::workbench) struct RollbackMenu {
    pub(in crate::workbench) prompt: String,
    id: String,
    local: bool,
    profile: installed::profiles::Selection,
    revision: u64,
    catalog: Option<Catalog>,
    _load: Task<()>,
}

impl RollbackMenu {
    pub(in crate::workbench) fn loading(&self) -> bool {
        self.catalog.is_none()
    }

    pub(in crate::workbench) fn choices(&self, add: impl FnMut(usize, &str, &str)) {
        if let Some(catalog) = &self.catalog {
            catalog.choices(add);
        }
    }

    pub(in crate::workbench) fn choose(
        self,
        app: &mut Workbench,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(catalog) = self.catalog else { return };
        if !app.previewing(&self.id, self.local)
            || app.gallery.profile != self.profile
            || app.folder_changes.revision != self.revision
            || app.folder_changes.pending
            || app.gallery.review_profile
        {
            app.message(
                "warn",
                "Workspace or extension profile changed. Reopen the offline picker.",
                cx,
            );
            return;
        }
        let own = self.id.clone();
        app.prepare_install(
            self.id,
            Question::default(),
            move |dir, paths, session| {
                let mut plan = catalog.plan(index, dir, paths, session)?;
                // The user chose this version, so no update replaces it.
                plan.wish = Wish::Exactly(installed::channels::read(dir)?.previews(&own));
                Ok(Some(plan))
            },
            w,
            cx,
        );
    }
}

impl Workbench {
    pub(in crate::workbench) fn rollback_extension(
        &mut self,
        id: &str,
        local: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || self.gallery.review_profile
            || self.folder_changes.pending
            || !self.previewing(id, local)
            || !self.can_restart_host(cx)
        {
            return;
        }
        let Some(path) = self.installed_package(id).cloned() else {
            return;
        };
        let Some(info) = self
            .local_info(id)
            .filter(|e| e.root >= self.extension_paths.len())
        else {
            self.message(
                "warn",
                "Reopen without session overrides before restoring this extension.",
                cx,
            );
            return;
        };
        let current = info.version.clone();
        let prompt = format!("Restore Cached Version of {id} · Installed {current}");
        let project = self.workspace.project.clone();
        let profile = self.gallery.profile.clone();
        let disabled = self.gallery.disabled.clone();
        let extension = id.to_owned();
        let scan = cx.background_spawn(async move {
            let dir = profile.checked_dir(&project.profile()?)?;
            let catalog = Catalog::read(&dir, &extension, &path)?;
            ensure!(
                catalog.current() == Some(current.as_str())
                    && installed::enablement::read(&dir)? == disabled,
                "Extension or enablement changed. Reopen this workspace."
            );
            Ok::<_, anyhow::Error>(catalog)
        });
        let task = cx.spawn_in(w, async move |this, cx| {
            let result = scan.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(Picker::Rollback(menu)) = &mut app.picker else {
                    return;
                };
                match result {
                    Ok(catalog) => {
                        menu.catalog = Some(catalog);
                        app.filter(cx);
                    }
                    Err(error) => {
                        app.dismiss(w, cx);
                        app.message(
                            "info",
                            format!("Offline versions unavailable. {error:#}"),
                            cx,
                        );
                    }
                }
            });
        });
        self.pick(
            Picker::Rollback(Box::new(RollbackMenu {
                prompt,
                id: id.to_owned(),
                local,
                profile: self.gallery.profile.clone(),
                revision: self.folder_changes.revision,
                catalog: None,
                _load: task,
            })),
            w,
            cx,
        );
    }
}
