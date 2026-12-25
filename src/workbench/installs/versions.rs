use super::*;
use installed::plan::{VersionTarget, newer};
use registry::{Listing, versions::Catalog};

struct Versions {
    target: VersionTarget,
    catalog: Catalog,
    /// The version on the other computer, and which packages it can use.
    far: Option<String>,
    system: Option<&'static str>,
}

impl Versions {
    fn current(&self) -> Option<&str> {
        self.far.as_deref().or(self.target.current())
    }
}

pub(in crate::workbench) struct VersionMenu {
    pub(in crate::workbench) prompt: String,
    listing: Listing,
    local: bool,
    /// The package goes into a file instead.
    saves: bool,
    versions: Option<Versions>,
    // Closing or replacing this picker drops delivery of outstanding pages.
    _load: Task<()>,
}

impl VersionMenu {
    pub(in crate::workbench) fn loading(&self) -> bool {
        self.versions.is_none()
    }

    pub(in crate::workbench) fn more(&self) -> bool {
        self.versions.as_ref().is_some_and(|v| v.catalog.more())
    }

    pub(in crate::workbench) fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        let Some(versions) = &self.versions else {
            return;
        };
        for (i, choice) in versions.catalog.items.iter().enumerate() {
            let version = choice.version.to_string();
            let action = match versions.current() {
                Some(current) if newer(current, &version) => "Downgrade",
                Some(_) => "Update",
                None => "Install",
            };
            let channel = match choice.is_preview() {
                true => "Pre-release",
                false => "Release",
            };
            let action = match self.saves {
                true => String::new(),
                false => format!("{action} · "),
            };
            let detail = format!("{action}{channel} · {}", choice.target);
            add(i, &version, &detail);
        }
    }

    pub(in crate::workbench) fn choose(
        self,
        app: &mut Workbench,
        index: usize,
        query: String,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(versions) = self.versions else {
            return;
        };
        let mut item = self.listing;
        if !self.saves
            && (!app.previewing(&item.id, self.local)
                || app.disable_extensions
                || app.gallery.installing.is_some())
        {
            return;
        }
        if index == usize::MAX && versions.catalog.more() {
            let what = (self.local, self.saves);
            app.load_versions(item, what, Some(versions), &query, w, cx);
            return;
        }
        let Some(choice) = versions.catalog.items.get(index).cloned() else {
            return;
        };
        if self.saves {
            return app.save_package(&item.id, move || Ok(choice), w, cx);
        }
        if let Some(reason) = choice.refusal(&item.id) {
            let text = format!("{} cannot be installed because {reason}.", item.id);
            return app.message("warn", text, cx);
        }
        item.version = choice.version.to_string();
        app.install_package(
            item.id.clone(),
            Some((versions.target, item.version.clone())),
            Wish::Exactly(choice.is_preview()),
            move |dir| choice.download(&item, dir),
            w,
            cx,
        );
    }
}

impl Workbench {
    pub(in crate::workbench) fn extension_versions(
        &mut self,
        listing: Listing,
        local: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !self.previewing(&listing.id, local)
            || !self.can_restart_host(cx)
        {
            return;
        }
        self.load_versions(listing, (local, false), None, "", w, cx);
    }

    /// Choose a version of which the package goes into a file.
    pub(in crate::workbench) fn versions_to_save(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listing = Listing {
            id: id.to_owned(),
            ..Default::default()
        };
        self.load_versions(listing, (false, true), None, "", w, cx);
    }

    fn load_versions(
        &mut self,
        listing: Listing,
        (local, saves): (bool, bool),
        previous: Option<Versions>,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = listing.id.clone();
        let project = self.workspace.project.clone();
        let profile = self.gallery.profile.clone();
        let installed = self.installed_package(&id).cloned();
        let far = self.far_version(&id).filter(|_| installed.is_none());
        let far = far.map(str::to_owned);
        let near = (self.local_info(&id)).filter(|_| far.is_none());
        let near = near.map(|ext| ext.version.clone());
        let current = far.clone().or(near.clone());
        let way = self.way(&id, there::Aim::Usual).filter(|_| !saves);
        let prefix = match saves {
            true => format!("Download a Version of {id}"),
            false => format!("Install Another Version of {id}"),
        };
        let prompt = current.as_ref().map_or_else(
            || prefix.clone(),
            |version| format!("{prefix} · Installed {version}"),
        );
        let fetch = cx.background_spawn(async move {
            let mut versions = match previous {
                Some(versions) => versions,
                None => {
                    let system = way.and_then(|way| way.system());
                    Versions {
                        target: VersionTarget::capture(
                            &profile.checked_dir(&project.profile()?)?,
                            &id,
                            installed.as_deref(),
                        )?,
                        catalog: on(system, Catalog::new),
                        far,
                        system,
                    }
                }
            };
            ensure!(
                (near.as_ref())
                    .is_none_or(|version| versions.target.current() == Some(version.as_str())),
                "Installed extension changed. Reopen this workspace."
            );
            on(versions.system, || versions.catalog.load(&id))?;
            if let Some(old) = versions.current().filter(|_| !saves).map(str::to_owned) {
                versions.catalog.items.retain(|choice| {
                    let version = choice.version.to_string();
                    newer(&old, &version) || newer(&version, &old)
                });
            }
            ensure!(
                !versions.catalog.items.is_empty() || versions.catalog.more(),
                "No other compatible versions of {id} are available on Open VSX."
            );
            Ok::<_, anyhow::Error>(versions)
        });
        let load = cx.spawn_in(w, async move |this, cx| {
            let result = fetch.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(Picker::Versions(menu)) = &mut app.picker else {
                    return;
                };
                match result {
                    Ok(versions) => {
                        menu.versions = Some(versions);
                        app.filter(cx);
                    }
                    Err(error) => {
                        app.dismiss(w, cx);
                        app.message("warn", format!("Could not list versions. {error:#}"), cx);
                    }
                }
            });
        });
        self.pick_with_query(
            Picker::Versions(Box::new(VersionMenu {
                prompt,
                listing,
                local,
                saves,
                versions: None,
                _load: load,
            })),
            query,
            w,
            cx,
        );
    }
}
