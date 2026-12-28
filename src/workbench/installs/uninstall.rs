//! Remove installed packages: one, or also those that belong to it.
use super::*;
use gallery::manage::listed;

/// What goes with an extension, and why.
struct Others {
    dependents: Vec<String>,
    members: Vec<String>,
}

impl Others {
    fn detail(&self) -> String {
        let part = |ids: &[String], one: &str, many: &str| match ids {
            [] => String::new(),
            [id] => format!("{one}\n{id}\n\n"),
            _ => format!("{many}\n{}\n\n", listed(ids)),
        };
        part(
            &self.dependents,
            "This extension does not work without it:",
            "These extensions do not work without it:",
        ) + &part(
            &self.members,
            "This extension is part of the pack:",
            "These extensions are part of the pack:",
        )
    }
}

impl Workbench {
    /// Ask before a package goes, with everything that goes along.
    pub(in crate::workbench) fn uninstall_vsix(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.uninstall_as(path, None, window, cx);
    }

    pub(super) fn uninstall_as(
        &mut self,
        path: PathBuf,
        answer: Option<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gallery.installing.is_some() || !self.can_turn_extensions(cx) {
            return;
        }
        let id = id(&path).to_owned();
        let dependents = self.dependents_of(&id);
        let mut members = self.members_of(&id);
        members.retain(|id| !dependents.contains(id));
        let others = Others {
            dependents,
            members,
        };
        let count = others.dependents.len() + others.members.len();
        let scope = self.extension_scope(&id);
        let everywhere = match self.is_everywhere(&id) {
            true => "Folders and profiles that had it before keep it.\n\n",
            false => "",
        };
        let title = match count {
            0 => format!("Uninstall {} from {scope}?", name(&path)),
            1 => format!("Uninstall {id} and another extension from {scope}?"),
            _ => format!("Uninstall {id} and {count} other extensions from {scope}?"),
        };
        let what = match count {
            0 => "Removes the installed copy",
            _ => "Removes the installed copies",
        };
        let why = match answer {
            Some(_) => "An extension asks for this.\n\n",
            None => "",
        };
        let detail = format!(
            "{why}{everywhere}{}{what}, restarts the host and closes extension panels and terminals. The original VSIX and extension settings are retained.",
            others.detail()
        );
        // A pack only names its members. They work without it.
        let buttons: &[&str] = match (count, others.dependents.is_empty()) {
            (0, _) => &["Cancel", "Uninstall"],
            (_, true) => &["Cancel", "Uninstall All", "Uninstall Only the Pack"],
            _ => &["Cancel", "Uninstall All"],
        };
        let also = others.dependents.iter().chain(&others.members);
        let also = also.filter_map(|id| self.installed_package(id).cloned());
        let files: Vec<_> = std::iter::once(path)
            .chain(also)
            .map(|path| (path.clone(), document::Stamp::read(&path)))
            .collect();
        let revision = self.folder_changes.revision;
        let profile = self.gallery.profile.clone();
        let prompt = window.ask(PromptLevel::Warning, &title, Some(&detail), buttons, cx);
        cx.spawn_in(window, async move |this, cx| {
            let _answer = answer;
            let files = match prompt.await {
                Ok(1) => &files[..],
                Ok(2) => &files[..1],
                _ => return,
            };
            let _ = this.update_here(cx, |app, w, cx| {
                if app.gallery.installing.is_some()
                    || app.folder_changes.revision != revision
                    || app.gallery.profile != profile
                    || !app.can_turn_extensions(cx)
                    || !files.iter().all(|(path, _)| app.installed.contains(path))
                {
                    return;
                }
                match app.remove_packages(files, cx) {
                    Err(error) => app.message("error", format!("Uninstall failed. {error:#}"), cx),
                    Ok(true) => {
                        app.start_host(w, cx);
                    }
                    Ok(false) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// False if the user has to review the profile before the host starts.
    fn remove_packages(
        &mut self,
        files: &[(PathBuf, Option<document::Stamp>)],
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let dir = files.first().and_then(|(path, _)| path.parent());
        let dir = dir.context("Missing profile")?.to_owned();
        let workspace = self.workspace.project.profile()?;
        let active = self.gallery.profile.clone();
        let _binding = active.lock(&workspace)?;
        let (own, _lock) = active.lock_dir(&workspace)?;
        ensure!(own == dir, "Profile changed");
        for (path, before) in files {
            ensure!(
                before.is_some() && *before == document::Stamp::read(path),
                "The installed extension changed. Reopen the workspace."
            );
        }
        ensure!(
            installed::enablement::read(&dir)? == self.gallery.disabled,
            "Extension preferences changed. Reopen this workspace."
        );
        let mut gone = vec![];
        let mut failed = None;
        let data = installed::data_for(&self.workspace.root)?;
        // Dependents come after what they need, so remove them first.
        for (path, _) in files.iter().rev() {
            installed::unpacked::give_up(&data, path);
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    failed = Some(anyhow::Error::from(error).context(name(path)));
                    break;
                }
                _ => gone.push(path),
            }
        }
        self.installed.retain(|path| !gone.contains(&path));
        let ids: Vec<_> = gone.iter().map(|path| id(path)).collect();
        self.forget_packages(&dir, &ids, cx);
        self.take_from_all(&workspace, &dir, &ids, cx);
        let mut next = self.gallery.profile.with_disabled(&self.gallery.disabled);
        for id in &ids {
            next = next.without(id, &self.gallery.disabled);
        }
        if let Err(error) = self.gallery.profile.replace(&workspace, &next) {
            self.gallery.review_profile = true;
            let text = format!(
                "Uninstalled {}. Review the changed profile. {error:#}",
                ids.join(", ")
            );
            self.message("error", text, cx);
            return Ok(false);
        }
        self.gallery.profile = next;
        if !ids.is_empty() {
            self.speak(&format!("Uninstalled {}.", ids.join(", ")), cx);
        }
        if let Some(error) = failed {
            self.message("error", format!("Uninstall failed. {error:#}"), cx);
        }
        Ok(!gone.is_empty())
    }

    /// Settings of the profile about packages that are gone.
    fn forget_packages(&mut self, dir: &Path, ids: &[&str], cx: &mut Context<Self>) {
        let disabled: Vec<_> = (ids.iter().copied())
            .filter(|id| self.explicitly_disabled(id))
            .collect();
        if !disabled.is_empty() {
            let before = &self.gallery.disabled;
            match installed::enablement::change_all(dir, before, &disabled, true) {
                Ok(next) => self.gallery.disabled = next,
                Err(error) => {
                    let ids = disabled.join(", ");
                    let text = format!(
                        "Uninstalled {ids}, but its disabled preference remains. {error:#}"
                    );
                    self.message("warn", text, cx);
                }
            }
        }
        let forget = |all: &mut installed::channels::Channels| {
            ids.iter().for_each(|id| all.forget(id));
        };
        forget(&mut self.gallery.channels);
        if let Err(error) = installed::channels::change_locked(dir, forget) {
            self.log(format!("Cannot forget chosen versions. {error:#}"));
        }
        for id in ids {
            self.forget_source(id, cx);
            if let Err(error) = installed::plan::offline::forget(dir, id) {
                let text = format!("Cannot clear offline versions for {id}. {error:#}");
                self.message("warn", text, cx);
            }
        }
    }
}

/// Installed packages have the names of their extensions.
fn id(path: &Path) -> &str {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}
