use super::*;
use crate::workbench::locale::say;
use crate::{
    installed::{self, plan::Plan},
    registry,
};
use anyhow::{Context as _, Result, ensure};
use installed::channels::Wish;
use std::collections::BTreeSet;
use there::{Aim, Own, Prepare, Sides};
mod arrivals;
mod asked;
mod profiles;
mod rollback;
pub(super) use rollback::RollbackMenu;
pub(super) mod sides;
pub(super) mod there;
mod uninstall;
mod updates;
mod versions;
pub(super) use arrivals::{GO_ON, RESTARTS, TurnedOn};
pub(super) use asked::Answer;
pub(super) use profiles::PROFILES;
pub(super) use versions::VersionMenu;

pub(super) const UPDATE_ALL: &str = "workbench.extensions.action.updateAllExtensions";

#[derive(Default)]
pub(super) struct Question {
    /// Asked before IDs go to the registry: a title and the details.
    pub ask: Option<(&'static str, String)>,
    /// What to say when there is nothing to install.
    pub nothing: String,
    /// Shown first if an extension asks for this.
    pub reason: String,
    pub answer: Option<Answer>,
    /// Counts if the folder is on another computer.
    pub aim: Aim,
}

/// A version that the user chose, which may be older than the installed one.
type Selection = Option<(installed::plan::VersionTarget, String)>;

pub(super) struct PendingInstall {
    plan: Plan,
    next: installed::profiles::Selection,
    _timeout: Task<()>,
}

/// Look for packages of the other computer, if they go there.
fn on<T>(system: Option<&'static str>, run: impl FnOnce() -> T) -> T {
    match system {
        Some(system) => registry::on_system(system, run),
        None => run(),
    }
}

/// Ask for everything else that these packages need. Nothing comes back if the
/// user stops.
async fn complete(
    mut plan: Plan,
    system: Option<&'static str>,
    cx: &mut gpui::AsyncWindowContext,
) -> Result<Option<Plan>> {
    let look = cx.background_spawn(async move {
        let missing = plan.missing()?;
        Ok::<_, anyhow::Error>((plan, missing))
    });
    let mut missing;
    (plan, missing) = look.await?;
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
                        format!(
                            "Only these additional IDs will be sent to Open VSX. Review their dependencies and the complete set before installation.\n\n{}",
                            missing.join("\n")
                        ),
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
                format!(
                    "These extensions are required for this installation. Their IDs will be sent to Open VSX. Review the complete set before installation.\n\n{}",
                    missing.join("\n")
                ),
                &["Cancel", "Download for Review"],
            )
        };
        let prompt =
            cx.update(|w, cx| w.ask(PromptLevel::Warning, title, Some(&details), buttons, cx))?;
        match (optional, prompt.await) {
            (true, Ok(1)) => break,
            (false, Ok(1)) | (true, Ok(2)) if !missing.is_empty() => {}
            _ => return Ok(None),
        }
        (plan, missing) = cx
            .background_spawn(async move {
                on(system, || {
                    plan.download(&missing)?;
                    let next = plan.missing()?;
                    Ok::<_, anyhow::Error>((plan, next))
                })
            })
            .await?;
    }
    Ok(Some(plan))
}

impl Workbench {
    /// Install one or more VSIX files after one review.
    pub(super) fn install_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.install_files_as(paths, Question::default(), window, cx);
    }

    fn install_files_as(
        &mut self,
        paths: Vec<PathBuf>,
        question: Question,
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
            question,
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
        if (self.is_anywhere(&item.id) || self.is_loaded(&item.id)) && !self.can_update(&item) {
            return;
        }
        // Another version comes if this one isn't allowed.
        let wish = match item.pre_release && item.version_refusal().is_none() {
            true => Wish::PreReleases,
            false => Wish::Next,
        };
        self.install_package(
            item.id.clone(),
            None,
            wish,
            move |dir| crate::registry::download_allowed(&item, dir),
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
        if self.gallery.installing.is_some() || !self.is_anywhere(&id) {
            return;
        }
        let query = format!("@id:{id}");
        let pending = cx.background_spawn(async move { registry::search(&query, 0) });
        self.gallery.installing = Some(id.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                if !app.previewing(&id, true) || !app.is_anywhere(&id) {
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
        stage: impl Fn(&Path) -> anyhow::Result<(installed::Staged, String)> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = Question::default();
        self.install_as(label, question, wish, window, cx, move |dir| {
            let (package, source) = stage(dir)?;
            Ok(Some((package, source, selection.clone())))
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
        stage: impl Fn(&Path) -> Result<Option<(installed::Staged, String, Selection)>> + Send + 'static,
    ) {
        self.prepare_install(
            label,
            question,
            move |dir, paths, session| {
                let Some((package, source, selection)) = stage(dir)? else {
                    return Ok(None);
                };
                // The choice was about a package on this computer.
                let selection = selection.filter(|(target, _)| target.is_in(dir));
                let mut plan = Plan::new(dir, paths, session, package, source, selection)?;
                plan.wish = wish;
                Ok(Some(plan))
            },
            window,
            cx,
        )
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
        // Open VSX doesn't need to hear about those that nobody may install.
        let allowed = &installed::policy::current().allowed;
        let refusal = |id: &str| {
            let reason = allowed.refusal(installed::allowed::Candidate::any(id))?;
            Some(format!("{id} cannot be installed because {reason}."))
        };
        let refused: Vec<_> = ids.iter().filter_map(|id| refusal(id)).collect();
        let ids: Vec<_> = ids.into_iter().filter(|id| refusal(id).is_none()).collect();
        if ids.is_empty() && !refused.is_empty() {
            return self.message("warn", refused.join(" "), cx);
        }
        let mut detail = format!(
            "Code GPUI will send these extension IDs to Open VSX and download the newest \
             stable versions for review. Nothing is installed until you approve the complete \
             list.\n\n{rest}{}",
            ids.join("\n")
        );
        for reason in refused {
            detail += &format!("\n\n{reason}");
        }
        let question = Question {
            ask: Some((title, detail)),
            nothing: "Open VSX has no version of these extensions for this editor.".to_owned(),
            ..Default::default()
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
        prepare: impl Prepare,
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
        self.gallery.awaited = None;
        let updates = self.is_anywhere(&label);
        if !(self.takes_extensions() && !updates) && !self.can_restart_host(cx) {
            return;
        }
        let what = match updates {
            true => "Updating",
            false => say("Installing"),
        };
        let text = match label.contains(' ') {
            true => format!("{what} {label} started."),
            false => format!("{what} extension {label} started."),
        };
        self.speak(&text, cx);
        let way = self.way(&label, question.aim);
        self.gallery.installing = Some(label);
        cx.notify();
        let project = self.workspace.project.clone();
        let profile = self.gallery.profile.clone();
        let named = profile.name().is_some();
        let scope = profile.scope();
        let workspace = project.description();
        let paths = self.installed.clone();
        let session = self.session_ids();
        let takes = self.takes_extensions();
        let session_paths = self.extension_paths.clone();
        let Question {
            ask,
            nothing,
            reason,
            mut answer,
            ..
        } = question;
        let prompt = ask.map(|(title, detail)| {
            window.ask(
                PromptLevel::Warning,
                title,
                Some(&format!("{reason}{detail}")),
                &["Cancel", "Check and Download for Review"],
                cx,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<Sides>> = async {
                if let Some(prompt) = prompt && !matches!(prompt.await, Ok(1)) {
                    return Ok(None);
                }
                let far_way = way.clone();
                let scan = cx.background_spawn(async move {
                    let dir = profile.checked_dir(&project.profile()?)?;
                    let own = Own { dir, paths, session };
                    let sides = match far_way {
                        Some(way) => way.prepare(&own, &prepare)?,
                        None => Sides { far: None, near: own.plan(&prepare)? },
                    };
                    Ok::<_, anyhow::Error>((sides, own))
                });
                let (Sides { mut far, mut near }, own) = scan.await?;
                if far.is_none() && near.is_none() {
                    if let Some(answer) = answer.take() {
                        answer.fail(&*nothing);
                    }
                    let _ = this.update(cx, |app, cx| {
                        app.read_channels();
                        app.message("info", nothing, cx);
                    });
                    return Ok(None);
                }
                if let (Some(mut load), Some(way)) = (far.take(), way.clone()) {
                    let Some(plan) = complete(load.plan, Some(load.system), cx).await? else {
                        return Ok(None);
                    };
                    load.plan = plan;
                    (load, near) = cx
                        .background_spawn(async move {
                            let near = way.share(&load, near, &own)?;
                            Ok::<_, anyhow::Error>((load, near))
                        })
                        .await?;
                    far = Some(load);
                }
                if let Some(plan) = near.take() {
                    let Some(plan) = complete(plan, None, cx).await? else {
                        return Ok(None);
                    };
                    near = Some(plan);
                }
                let far_plan = far.as_ref().map(|load| &load.plan);
                let place = way.as_ref().filter(|_| far.is_some()).map(|way| &*way.place);
                let plan = far_plan.or(near.as_ref()).context("Nothing to install")?;
                let mut publishers = plan.publishers();
                if let Some(near) = near.as_ref().filter(|_| far.is_some()) {
                    publishers.append(&mut near.publishers());
                }
                let (trust, new) = gallery::trust::review(&publishers);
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
                    (format!("{trust} {count} extensions?"), "Install All")
                } else if plan.update_count() > 1 {
                    let count = plan.update_count();
                    let title = if let Some(place) = place {
                        format!("Update {count} extensions on {place}?")
                    } else if named {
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
                    (format!("{trust} {} {}?", root.id, root.version), "Install")
                };
                let destination = if named { "Profile" } else { "Workspace" };
                let (action, details) = match place {
                    Some(place) => {
                        let near = near.as_ref().map(|near| {
                            format!("Also on this computer, for {scope}:\n{}\n\n", near.summary())
                        });
                        let details = format!(
                            "{reason}{new}On {place}:\n{}\n\n{}Every window with a folder of that computer has them, and there they can run as your user. \
                             Continue only if you trust all publishers. \
                             The extension host will restart and close its panels.",
                            plan.summary(),
                            near.unwrap_or_default()
                        );
                        (format!("{verb} on {place}"), details)
                    }
                    None => (format!("{verb} for {destination}"), format!(
                        "{reason}{new}Changes apply to {scope}.\n\n{}\n\nEnabled packages can run as your user whenever you reopen {workspace}. \
                         Continue only if you trust all publishers and this folder. {}",
                        plan.summary(),
                        if takes && plan.update_count() == 0 { GO_ON } else { RESTARTS }
                    )),
                };
                let prompt = cx.update(|w, cx| {
                    w.ask(
                        PromptLevel::Warning,
                        &title,
                        Some(&details),
                        &["Cancel", &action],
                        cx,
                    )
                })?;
                Ok(matches!(prompt.await, Ok(1)).then_some(Sides { far, near }))
            }
            .await;
            // The packages over there come first, so that one restart is enough.
            let (result, sent) = match (result, way) {
                (Ok(Some(Sides { far: Some(load), near })), Some(way)) => {
                    let _ = this.update(cx, |app, _| {
                        app.trust_publishers(load.plan.publishers());
                        app.begin_change_there();
                    });
                    let sent = cx.background_spawn(async move {
                        let sent = way.send(&load);
                        (load, sent)
                    });
                    (Ok(near), Some(sent.await))
                }
                (result, _) => (result.map(|sides| sides.and_then(|sides| sides.near)), None),
            };
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                match result {
                    Err(e) => {
                        if let Some(answer) = answer.take() {
                            answer.fail(format!("{e:#}"));
                        }
                        app.message("error", format!("Install failed. {e:#}"), cx)
                    }
                    Ok(near) => {
                        if let Some(plan) = &near {
                            app.trust_publishers(plan.publishers());
                        }
                        if let Some((load, sent)) = sent {
                            return app.sent_there(&load, sent, near, w, cx);
                        }
                        let Some(plan) = near else { return };
                        if session_paths != app.extension_paths {
                            return app.message("warn", "Loaded extensions changed. Try again.", cx);
                        }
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
        plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.can_join(&plan) {
            return self.test_with_restart(plan, w, cx);
        }
        let next = plan.candidate(&self.workspace.project.profile()?, &self.gallery.profile)?;
        let paths = plan.arrivals().map(|(_, path)| path.to_owned()).collect();
        self.join_packages(paths, w, cx)?;
        self.await_install(plan, next, Task::ready(()), cx);
        Ok(())
    }

    fn test_with_restart(
        &mut self,
        mut plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        // The answer to a question can come after the folder lost its trust.
        if !self.can_restart_host(cx) {
            return Ok(());
        }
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
        let timeout = self.install_timeout(w, cx);
        self.await_install(plan, next, timeout, cx);
        Ok(())
    }

    fn install_timeout(&self, w: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.finish_install(None, w, cx);
            });
        })
    }

    fn await_install(
        &mut self,
        plan: Plan,
        next: installed::profiles::Selection,
        timeout: Task<()>,
        cx: &mut Context<Self>,
    ) {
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
                let before = std::mem::replace(&mut self.installed, paths);
                self.offer_language(&before, cx);
                self.gallery.profile = pending.next;
                let awaited = self.gallery.awaited.take();
                if awaited.is_some_and(|id| roots.iter().any(|root| root.eq_ignore_ascii_case(&id)))
                {
                    cx.defer_here(w, |app, w, cx| app.windows_command(windows::RELOAD, w, cx));
                }
                if updates == 0
                    && let Some(root) = roots.first()
                {
                    self.guide_installed(root, cx);
                }
                self.keep_wish(&roots, wish, cx);
                let updated = changes.iter().map(|(id, ..)| id.clone()).collect();
                self.spread_updates(updated, cx);
                let words = match (&*changes, roots.first()) {
                    ([], Some(id)) => Some(format!("Installing extension {id} is completed.")),
                    ([(id, _, version)], _) => Some(format!(
                        "Updating extension {id} to version {version} completed."
                    )),
                    _ => None,
                };
                let quiet = self.updated_itself(changes, true);
                if let Some(words) = words.filter(|_| !quiet) {
                    self.speak(&words, cx);
                }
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
                    self.awaited_in_vain(cx);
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
        self.enablement_asked(id, None, window, cx);
    }

    fn enablement_asked(
        &mut self,
        id: &str,
        answer: Option<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.installed_package(id).cloned();
        let far = path.is_none() && self.turns_there(id);
        let enabled = self.explicitly_disabled(id);
        let joins = enabled && path.is_some() && self.takes_extensions();
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !(joins || self.can_turn_extensions(cx))
        {
            return;
        }
        if path.is_none() && !self.is_bundled(id) && !far {
            return;
        }
        let action = if enabled { "Enable" } else { "Disable" };
        let what = match (far, enabled) {
            (true, true) => {
                let place = self.far_place();
                format!("This extension and any extensions that require it can run on {place} as your user there.")
            }
            (true, false) => {
                let place = self.far_place();
                format!("It stays installed on {place}, and windows of other folders can go on with it. Extensions that require it will also stop loading.")
            }
            _ if path.is_none() => "This extension belongs to the editor.".to_owned(),
            (_, true) => "This extension and any extensions that require it can run as your user.".to_owned(),
            _ => "The package and settings will stay installed. Extensions that require it will also stop loading.".to_owned(),
        };
        let detail = format!("{what} {}", if joins { GO_ON } else { RESTARTS });
        let before = path.as_deref().and_then(document::Stamp::read);
        let bundled = id.to_owned();
        let revision = self.folder_changes.revision;
        let profile = self.gallery.profile.clone();
        let prompt = window.ask(
            PromptLevel::Warning,
            &format!("{action} {id} for {}?", profile.scope()),
            Some(&detail),
            &["Cancel", action],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let _answer = answer;
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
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

    /// Turn installed packages on or off, and by their IDs those that belong
    /// to the editor or are only on the other computer.
    pub(super) fn change_enablement(
        &mut self,
        files: &[(PathBuf, Option<document::Stamp>)],
        bundled: &[&str],
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let joins = enabled && bundled.is_empty() && self.takes_extensions();
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !(joins || self.can_turn_extensions(cx))
        {
            return Ok(());
        }
        let workspace = self.workspace.project.profile()?;
        let active = self.gallery.profile.clone();
        let _binding = active.lock(&workspace)?;
        active.create_dir(&workspace)?;
        let (dir, _lock) = active.lock_dir(&workspace)?;
        let mut ids = bundled.to_vec();
        for id in bundled {
            ensure!(
                (self.is_bundled(id) || self.turns_there(id))
                    && self.explicitly_disabled(id) == enabled,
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
        if joins {
            self.turn_on(&ids, next, w, cx);
        } else if !self.start_host(w, cx) {
            // Synchronous launch failure leaves the old host running.
            installed::enablement::change_all(&dir, &next, &ids, !enabled)?;
            self.gallery.profile.replace(&workspace, &active)?;
            self.gallery.profile = active;
        }
        cx.notify();
        Ok(())
    }
}
