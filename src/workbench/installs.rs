use super::*;
use crate::{
    installed::{self, plan::Plan},
    registry,
};
use anyhow::{Context as _, Result, ensure};
use installed::channels::Wish;
use std::collections::BTreeSet;
mod profiles;
mod rollback;
pub(super) use rollback::RollbackMenu;
mod versions;
pub(super) use profiles::PROFILES;
pub(super) use versions::VersionMenu;

pub(super) const UPDATE_ALL: &str = "workbench.extensions.action.updateAllExtensions";

#[derive(Default)]
pub(super) struct Question {
    /// Asked before IDs go to the registry: a title and the details.
    pub ask: Option<(&'static str, String)>,
    /// What to say when there is nothing to install.
    pub nothing: String,
}

/// A version that the user chose, which may be older than the installed one.
type Selection = Option<(installed::plan::VersionTarget, String)>;

pub(super) struct PendingInstall {
    plan: Plan,
    next: installed::profiles::Selection,
    _timeout: Task<()>,
}

impl Workbench {
    /// Install one or more VSIX files after one review.
    pub(super) fn install_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = match &paths[..] {
            [] => return self.message("info", "Select a VSIX file first.", cx),
            [path] => name(path),
            _ => format!("{} VSIX files", paths.len()),
        };
        self.prepare_install(
            label,
            Question::default(),
            move |dir, installed, session| {
                let packages = paths.iter().map(|path| {
                    let source = format!("Local VSIX file {:?}.", name(path));
                    let package = installed::stage(path, dir)
                        .with_context(|| format!("Cannot read {:?}", name(path)))?;
                    Ok((package, source))
                });
                let packages = packages.collect::<Result<_>>()?;
                let mut plan = Plan::files(dir, installed, session, packages)?;
                // As in VS Code, a file stays until the user updates it.
                let previews = plan.root().version.contains('-');
                plan.wish = Wish::Exactly(previews);
                Ok(Some(plan))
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
        let wish = match item.pre_release {
            true => Wish::PreReleases,
            false => Wish::Next,
        };
        self.install_package(
            item.id.clone(),
            None,
            wish,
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

    pub(super) fn install_package(
        &mut self,
        label: String,
        selection: Selection,
        wish: Wish,
        stage: impl FnOnce(&Path) -> anyhow::Result<(installed::Staged, String)> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = Question::default();
        self.install_as(label, question, wish, window, cx, move |dir| {
            let (package, source) = stage(dir)?;
            Ok(Some((package, source, selection)))
        });
    }

    /// Install what this finds, and remember which later versions to use.
    pub(super) fn install_as(
        &mut self,
        label: String,
        question: Question,
        wish: Wish,
        window: &mut Window,
        cx: &mut Context<Self>,
        stage: impl FnOnce(&Path) -> Result<Option<(installed::Staged, String, Selection)>>
        + Send
        + 'static,
    ) {
        self.prepare_install(
            label,
            question,
            move |dir, paths, session| {
                let Some((package, source, selection)) = stage(dir)? else {
                    return Ok(None);
                };
                let mut plan = Plan::new(dir, paths, session, package, source, selection)?;
                plan.wish = wish;
                Ok(Some(plan))
            },
            window,
            cx,
        )
    }

    pub(super) fn update_all_extensions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installed.is_empty() {
            self.message(
                "info",
                format!(
                    "No extensions are installed for {}.",
                    self.gallery.profile.scope()
                ),
                cx,
            );
            return;
        }
        let disabled = self.gallery.disabled.clone();
        let ids = self
            .installed
            .iter()
            .filter_map(|path| path.file_stem()?.to_str())
            .filter(|id| {
                self.local_info(id)
                    .is_none_or(|ext| ext.root >= self.extension_paths.len())
            })
            .map(|id| {
                if disabled.contains(id) {
                    format!("{id} · Disabled")
                } else {
                    id.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if ids.is_empty() {
            self.message(
                "info",
                "Reopen without session overrides to update these extensions.",
                cx,
            );
            return;
        }
        let scope = self.gallery.profile.scope();
        let detail = format!(
            "Code GPUI will send these extension IDs from {scope} to Open VSX and download \
             newer compatible versions for review: stable ones, and pre-releases only of \
             extensions that you switched to them. Disabled extensions stay disabled. \
             Nothing is installed until you approve the complete list.\n\n{ids}"
        );
        let question = Question {
            ask: Some(("Check for extension updates?", detail)),
            nothing: "No newer compatible versions found on Open VSX.".to_owned(),
        };
        self.prepare_install(
            format!("extensions for {scope}"),
            question,
            move |dir, paths, session| Plan::updates(dir, paths, session, &disabled),
            window,
            cx,
        );
    }

    /// Look up and install these extensions. `all` counts those that the
    /// workspace recommends, if they are too many for one installation.
    pub(super) fn install_ids(
        &mut self,
        ids: Vec<String>,
        all: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rest = if all > ids.len() {
            format!(
                "These are the first {} of {all}. Run the command again for the others.\n\n",
                ids.len()
            )
        } else {
            String::new()
        };
        self.look_up(
            "Look up the recommended extensions?",
            "recommended extensions",
            ids,
            &rest,
            window,
            cx,
        );
    }

    /// Install the newest versions of these extensions, after a question.
    pub(super) fn look_up(
        &mut self,
        title: &'static str,
        label: &str,
        ids: Vec<String>,
        rest: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let detail = format!(
            "Code GPUI will send these extension IDs to Open VSX and download the newest \
             stable versions for review. Nothing is installed until you approve the complete \
             list.\n\n{rest}{}",
            ids.join("\n")
        );
        let question = Question {
            ask: Some((title, detail)),
            nothing: "Open VSX has no version of these extensions for this editor.".to_owned(),
        };
        self.prepare_install(
            label.to_owned(),
            question,
            move |dir, installed, session| Plan::chosen(dir, installed, session, &ids),
            window,
            cx,
        );
    }

    fn prepare_install(
        &mut self,
        label: String,
        question: Question,
        prepare: impl FnOnce(&Path, &[PathBuf], BTreeSet<String>) -> Result<Option<Plan>>
        + Send
        + 'static,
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
        let project = self.workspace.project.clone();
        let profile = self.gallery.profile.clone();
        let named = profile.name().is_some();
        let scope = profile.scope();
        let workspace = project.description();
        let paths = self.installed.clone();
        let session = self.session_ids();
        let session_paths = self.extension_paths.clone();
        let Question { ask, nothing } = question;
        let prompt = ask.map(|(title, detail)| {
            window.prompt(
                PromptLevel::Warning,
                title,
                Some(&detail),
                &["Cancel", "Check and Download for Review"],
                cx,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<Plan>> = async {
                if let Some(prompt) = prompt && !matches!(prompt.await, Ok(1)) {
                    return Ok(None);
                }
                let scan = cx.background_spawn(async move {
                    let dir = profile.checked_dir(&project.profile()?)?;
                    let Some(mut plan) = prepare(&dir, &paths, session)? else {
                        return Ok::<_, anyhow::Error>(None);
                    };
                    let missing = plan.missing()?;
                    Ok(Some((plan, missing)))
                });
                let Some((mut plan, mut missing)) = scan.await? else {
                    let _ = this.update(cx, |app, cx| {
                        app.read_channels();
                        app.message("info", nothing, cx);
                    });
                    return Ok(None);
                };
                // An offline restore has already verified its closed set of
                // installed requirements. It never offers registry downloads.
                while plan.offline_trial().is_none() {
                    // Settle required dependencies first. The next offer may
                    // contain members of a pack we just downloaded.
                    let optional = missing.is_empty();
                    let (title, details, buttons): (_, _, &[&str]) = if optional {
                        match plan.optional_members() {
                            Ok(members) if members.is_empty() => break,
                            Ok(members) => {
                                missing = members;
                                (
                                    "Include optional extension pack members?",
                                    format!("Only these additional IDs will be sent to Open VSX. Review their dependencies and the complete set before installation.\n\n{}", missing.join("\n")),
                                    &["Cancel", "Skip Members", "Download for Review"],
                                )
                            }
                            Err(error) => (
                                "Continue without optional pack members?",
                                format!("{error:#}"),
                                &["Cancel", "Skip Members"],
                            ),
                        }
                    } else {
                        (
                            "Download required extensions from Open VSX?",
                            format!("These extensions are required for this installation. Their IDs will be sent to Open VSX. Review the complete set before installation.\n\n{}", missing.join("\n")),
                            &["Cancel", "Download for Review"],
                        )
                    };
                    let prompt = cx.update(|w, cx| {
                        w.prompt(PromptLevel::Warning, title, Some(&details), buttons, cx)
                    })?;
                    match (optional, prompt.await) {
                        (true, Ok(1)) => break,
                        (false, Ok(1)) | (true, Ok(2)) if !missing.is_empty() => {}
                        _ => return Ok(None),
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
                let (title, verb) = if plan.offline_trial().is_some() {
                    let version = plan.previous().context("Missing installed version")?;
                    let verb = if installed::plan::newer(version, &root.version) {
                        "Downgrade"
                    } else {
                        "Update"
                    };
                    (format!("{verb} {} from {version} to {} offline?", root.id, root.version), verb)
                } else if plan.roots() > plan.update_count().max(1) {
                    let count = plan.roots();
                    (format!("Trust and install {count} extensions?"), "Install All")
                } else if plan.update_count() > 1 {
                    let count = plan.update_count();
                    let title = if named {
                        format!("Update {count} extensions in {scope}?")
                    } else {
                        format!("Update {count} workspace extensions?")
                    };
                    (title, "Update All")
                } else if let Some(version) = plan.previous() {
                    let verb = if installed::plan::newer(version, &root.version) {
                        "Downgrade"
                    } else {
                        "Update"
                    };
                    (format!("{verb} {} from {} to {}?", root.id, version, root.version), verb)
                } else {
                    (format!("Trust and install {} {}?", root.id, root.version), "Install")
                };
                let destination = if named { "Profile" } else { "Workspace" };
                let action = format!("{verb} for {destination}");
                let details = format!(
                    "Changes apply to {scope}.\n\n{}\n\nEnabled packages can run as your user whenever you reopen {workspace}. \
                     Continue only if you trust all publishers and this folder. \
                     The extension host will restart and close its panels and terminals.",
                    plan.summary()
                );
                let prompt = cx.update(|w, cx| {
                    w.prompt(
                        PromptLevel::Warning,
                        &title,
                        Some(&details),
                        &["Cancel", &action],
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

    /// Extensions that are only loaded for this session.
    pub(super) fn session_ids(&self) -> BTreeSet<String> {
        let loaded = self.extensions.iter().chain(&self.gallery.inactive);
        loaded
            .filter(|ext| ext.root < self.extension_paths.len())
            .map(|ext| ext.id.to_ascii_lowercase())
            .collect()
    }

    pub(super) fn test_install(
        &mut self,
        mut plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        // Host::start extracts each staged file into a private temporary directory.
        // Keep the installed list unchanged until the host reports the expected set.
        let paths = plan.testing_paths()?;
        let next = plan.candidate(&self.workspace.project.profile()?, &self.gallery.profile)?;
        if let (Some(trial), Some(approved)) = (plan.offline_trial(), next.approved()) {
            ensure!(trial == approved, "Offline extension approval changed");
        }
        let old = std::mem::replace(&mut self.installed, paths);
        let trial = plan.offline_trial().or_else(|| next.approved());
        let started = self.start_verified_host(trial, w, cx);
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
        self.gallery.installing = Some(if plan.update_count() > 1 {
            format!("extensions for {}", self.gallery.profile.scope())
        } else {
            plan.root().id.clone()
        });
        self.gallery.pending_install = Some(PendingInstall {
            plan,
            next,
            _timeout: timeout,
        });
        cx.notify();
        Ok(())
    }

    // Return true if we replaced the host. Do not process the old host's event.
    pub(super) fn finish_install(
        &mut self,
        ready: Option<(&[host::Extension], &[host::Extension])>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.gallery.pending_install.take() else {
            return false;
        };
        self.gallery.installing = None;
        let updates = pending.plan.update_count();
        let (changes, wish) = (pending.plan.changes(), pending.plan.wish);
        let roots: Vec<_> = pending.plan.root_ids().map(str::to_owned).collect();
        let fallback = pending.plan.offline_prior().cloned();
        let refresh = match self.tabs.get(self.active) {
            Some(Tab::Extension(page)) => pending
                .plan
                .staged_version(&page.listing.id)
                .filter(|version| page.local || page.listing.version != *version)
                .map(|_| (page.listing.id.clone(), page.local)),
            _ => None,
        };
        let result = ready
            .context("The extension host did not finish loading.")
            .and_then(|(loaded, inactive)| {
                let workspace = self.workspace.project.profile()?;
                let prior = &self.gallery.profile;
                let _binding = prior.lock(&workspace)?;
                ensure!(
                    pending.plan.candidate(&workspace, prior)? == pending.next,
                    "The target profile changed."
                );
                prior.replace(&workspace, &pending.next)?;
                // A disabled update still goes through manifest and engine
                // validation. An explicit session root cannot vouch for it.
                let result = pending.plan.commit(|id, version| {
                    loaded.iter().chain(inactive).any(|ext| {
                        ext.root >= self.extension_paths.len()
                            && ext.id.eq_ignore_ascii_case(id)
                            && ext.version == version
                    })
                });
                if result.is_err() {
                    pending.next.replace(&workspace, prior)?;
                }
                result
            });
        match result {
            Ok(paths) => {
                self.installed = paths;
                self.gallery.profile = pending.next;
                self.keep_wish(&roots, wish, cx);
                let quiet = self.updated_itself(changes, true);
                if let Some((id, local)) = refresh {
                    if local {
                        self.reload_preview(w, cx);
                    } else {
                        self.preview_local(&id, w, cx);
                    }
                }
                if updates > 1 {
                    self.message(
                        "info",
                        format!(
                            "Updated {updates} extensions in {}.",
                            self.gallery.profile.scope()
                        ),
                        cx,
                    );
                }
                if !quiet {
                    self.show_side(Sidebar::Extensions, w, cx);
                }
                false
            }
            Err(error) => {
                self.updated_itself(changes, false);
                // An invalidated offline restore must never restart the host
                // against an unreviewed replacement in a workspace-only set.
                let restarted = self.start_verified_host(fallback.as_ref(), w, cx);
                if !restarted {
                    self.host_task = None;
                    self.clear_host(w, cx);
                }
                self.message("error", format!("Install failed. {error:#}"), cx);
                true
            }
        }
    }

    pub(super) fn request_enablement(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !self.can_restart_host(cx)
        {
            return;
        }
        let path = self.installed_package(id).cloned();
        if path.is_none() && !self.is_bundled(id) {
            return;
        }
        let enabled = self.explicitly_disabled(id);
        let action = if enabled { "Enable" } else { "Disable" };
        let detail = if path.is_none() {
            "This extension belongs to the editor. The extension host will restart and close its panels and terminals."
        } else if enabled {
            "This extension and any extensions that require it can run as your user. The extension host will restart and close its panels and terminals."
        } else {
            "The package and settings will stay installed. Extensions that require it will also stop loading. The extension host will restart and close its panels and terminals."
        };
        let before = path.as_deref().and_then(document::Stamp::read);
        let bundled = id.to_owned();
        let revision = self.folder_changes.revision;
        let profile = self.gallery.profile.clone();
        let prompt = window.prompt(
            PromptLevel::Warning,
            &format!("{action} {id} for {}?", profile.scope()),
            Some(detail),
            &["Cancel", action],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if app.folder_changes.revision != revision || app.gallery.profile != profile {
                    return;
                }
                let result = match &path {
                    Some(path) => app.set_extension_enabled(path, before, enabled, w, cx),
                    None => app.change_enablement(&[], &[&bundled], enabled, w, cx),
                };
                if let Err(e) = result {
                    app.message(
                        "error",
                        format!("Could not change extension status. {e:#}"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(super) fn set_extension_enabled(
        &mut self,
        path: &Path,
        before: Option<document::Stamp>,
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.set_extensions_enabled(&[(path.to_owned(), before)], enabled, w, cx)
    }

    pub(super) fn set_extensions_enabled(
        &mut self,
        files: &[(PathBuf, Option<document::Stamp>)],
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.change_enablement(files, &[], enabled, w, cx)
    }

    /// Turn installed packages and extensions of the editor on or off.
    pub(super) fn change_enablement(
        &mut self,
        files: &[(PathBuf, Option<document::Stamp>)],
        bundled: &[&str],
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !self.can_restart_host(cx)
        {
            return Ok(());
        }
        let workspace = self.workspace.project.profile()?;
        let active = self.gallery.profile.clone();
        let _binding = active.lock(&workspace)?;
        if active.name().is_none() {
            // Nothing may ever have been installed here.
            std::fs::create_dir_all(&workspace)?;
        }
        let (dir, _lock) = active.lock_dir(&workspace)?;
        let mut ids = bundled.to_vec();
        for id in bundled {
            ensure!(
                self.is_bundled(id) && self.explicitly_disabled(id) == enabled,
                "The list of extensions changed. Try again."
            );
        }
        for (path, before) in files {
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid extension name")?;
            ensure!(
                path.parent() == Some(&dir)
                    && self.installed_package(id) == Some(path)
                    && path.symlink_metadata()?.is_file()
                    && before.is_some()
                    && *before == document::Stamp::read(path)
                    && self.explicitly_disabled(id) == enabled,
                "Installed extensions changed. Reopen this workspace."
            );
            ids.push(id);
        }
        ensure!(
            installed::list(&dir)? == self.installed,
            "Installed extensions changed. Reopen this workspace."
        );
        let next = installed::enablement::change_all(&dir, &self.gallery.disabled, &ids, enabled)?;
        let approval = active.with_disabled(&next);
        if let Err(error) = active.replace(&workspace, &approval) {
            installed::enablement::change_all(&dir, &next, &ids, !enabled)?;
            return Err(error);
        }
        self.gallery.profile = approval;
        if !self.start_host(w, cx) {
            // Synchronous launch failure leaves the old host running.
            installed::enablement::change_all(&dir, &next, &ids, !enabled)?;
            self.gallery.profile.replace(&workspace, &active)?;
            self.gallery.profile = active;
        }
        cx.notify();
        Ok(())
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
        let revision = self.folder_changes.revision;
        let profile = self.gallery.profile.clone();
        let prompt = window.prompt(PromptLevel::Warning,&format!("Uninstall {} from {}?",name(&path),profile.scope()),
            Some("Removes the installed copy, restarts the host and closes extension panels and terminals. The original VSIX and extension settings are retained."), &["Cancel","Uninstall"],cx);
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                if app.gallery.installing.is_some()
                    || app.folder_changes.revision != revision
                    || app.gallery.profile != profile
                    || !app.can_restart_host(cx)
                    || !app.installed.contains(&path)
                {
                    return;
                }
                let Some(dir) = path.parent() else {
                    return;
                };
                let binding = app.workspace.project.profile().and_then(|workspace| {
                    let guard = app.gallery.profile.lock(&workspace)?;
                    let (active, lock) = app.gallery.profile.lock_dir(&workspace)?;
                    ensure!(active == dir, "Profile changed");
                    Ok((workspace, guard, lock))
                });
                let (workspace, _binding, _guard) = match binding {
                    Ok(value) => value,
                    Err(error) => {
                        return app.message("error", format!("Uninstall failed. {error:#}"), cx);
                    }
                };
                if before.is_none() || before != document::Stamp::read(&path) {
                    app.message(
                        "error",
                        "The installed extension changed. Reopen the workspace.",
                        cx,
                    );
                    return;
                }
                if !installed::enablement::read(dir).is_ok_and(|ids| ids == app.gallery.disabled) {
                    app.message(
                        "warn",
                        "Extension preferences changed. Reopen this workspace.",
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
                if let Some(id) = path.file_stem().and_then(|s| s.to_str())
                    && app.explicitly_disabled(id)
                {
                    match installed::enablement::change(dir, &app.gallery.disabled, id, true) {
                        Ok(ids) => app.gallery.disabled = ids,
                        Err(e) => app.message(
                            "warn",
                            format!("Uninstalled {id}, but its disabled preference remains. {e:#}"),
                            cx,
                        ),
                    }
                }
                app.installed.retain(|p| p != &path);
                if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                    app.forget_source(id, cx);
                    app.gallery.channels.forget(id);
                    let forget = |all: &mut installed::channels::Channels| all.forget(id);
                    if let Err(error) = installed::channels::change_locked(dir, forget) {
                        app.log(format!("Cannot forget the versions of {id}. {error:#}"));
                    }
                    if let Err(error) = installed::plan::offline::forget(dir, id) {
                        app.message(
                            "warn",
                            format!("Cannot clear offline versions for {id}. {error:#}"),
                            cx,
                        );
                    }
                    let next = app.gallery.profile.without(id, &app.gallery.disabled);
                    if let Err(error) = app.gallery.profile.replace(&workspace, &next) {
                        app.gallery.review_profile = true;
                        app.message(
                            "error",
                            format!("Uninstalled {id}. Review the changed profile. {error:#}"),
                            cx,
                        );
                        return;
                    }
                    app.gallery.profile = next;
                }
                app.start_host(w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}
