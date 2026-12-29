//! All folder mutations, including extension requests, pass through one
//! native review. No operation in between validation and publication yields.
use super::*;
use crate::{installed, remote};
use workspace::FolderChange;

#[derive(Default)]
pub(in crate::workbench) struct FolderChanges {
    pub revision: u64,
    pub host_revision: u64,
    pub pending: bool,
    /// The file of the workspace has changed.
    pub stale: bool,
    /// The user doesn't want these folders, or can't have them now.
    refused: Option<Project>,
    #[cfg(feature = "smoke")]
    pub decisions: VecDeque<bool>,
}

#[derive(PartialEq)]
struct Target {
    profile: PathBuf,
    extensions: installed::profiles::Selection,
    installed: Vec<PathBuf>,
    disabled: installed::enablement::Disabled,
}

impl Target {
    fn read(project: &Project, app: &Workbench) -> Result<Self> {
        let profile = project.profile()?;
        let disabled = app.disable_extensions;
        let extensions = if disabled {
            Default::default()
        } else {
            app.extension_set(project)?
        };
        let (installed, disabled) = if disabled {
            (vec![], Default::default())
        } else {
            // If this fails, the window tries it again in the background.
            let _ = extensions.adopt(&profile);
            extensions.inventory(&profile)?
        };
        Ok(Self {
            installed,
            disabled,
            extensions,
            profile,
        })
    }
}

fn overview(project: &Project) -> String {
    project
        .folders
        .iter()
        .map(|f| format!("{}   {}", f.name, workspace::full_label(&f.path)))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Workbench {
    pub(in crate::workbench) fn change_folders(
        &mut self,
        remove: Option<&Path>,
        add: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let operation = if let Some(path) = remove {
            let Some(index) = current.folders.iter().position(|f| f.path == path) else {
                return;
            };
            FolderChange::plan(current, index, 1, vec![])
        } else {
            let additions = add.into_iter().map(|p| (p, None)).collect();
            FolderChange::plan(current, current.folders.len(), 0, additions)
        };
        self.review_folders(operation, None, w, cx);
    }

    /// Leave out several folders with one question.
    pub(in crate::workbench) fn remove_folders(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let rest = current.folders.iter().filter(|f| !paths.contains(&f.path));
        let rest = rest
            .map(|f| (f.path.clone(), Some(f.name.clone())))
            .collect();
        let plan = FolderChange::plan(current, 0, current.folders.len(), rest);
        self.review_folders(plan, None, w, cx);
    }

    /// These folders take the place of all others.
    pub(in crate::workbench) fn replace_folders(
        &mut self,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let folders = paths.into_iter().map(|path| (path, None)).collect();
        let plan = FolderChange::plan(current, 0, current.folders.len(), folders);
        self.review_folders(plan, None, w, cx);
    }

    pub(in crate::workbench) fn move_folder(
        &mut self,
        path: &Path,
        up: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let Some(i) = current.folders.iter().position(|f| f.path == path) else {
            return;
        };
        let Some(first) = i.checked_sub(usize::from(up)) else {
            return;
        };
        let Some(pair) = current.folders.get(first..first + 2) else {
            return;
        };
        let folders = pair.iter().rev().map(|f| (f.path.clone(), None)).collect();
        self.review_folders(FolderChange::plan(current, first, 2, folders), None, w, cx);
    }

    /// The same folders in another order.
    pub(in crate::workbench) fn order_folders(
        &mut self,
        order: &[usize],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let folders = order.iter().filter_map(|&ix| current.folders.get(ix));
        let folders = folders
            .map(|f| (f.path.clone(), Some(f.name.clone())))
            .collect();
        let plan = FolderChange::plan(current, 0, current.folders.len(), folders);
        self.review_folders(plan, None, w, cx);
    }

    pub(in crate::workbench) fn edit_folders(
        &mut self,
        edit: host::FolderEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none()
            || edit.revision != self.folder_changes.host_revision
            || !self.require_trust_in_folder(cx)
        {
            self.reply(edit.request_id, false, Value::Null);
            return;
        }
        let additions = edit
            .additions
            .into_iter()
            .map(|f| (f.path, f.name))
            .collect();
        let plan = FolderChange::plan(
            &self.workspace.project,
            edit.index,
            edit.delete_count,
            additions,
        );
        self.review_folders(plan, Some((edit.request_id, edit.extension_name)), w, cx);
    }

    /// Somebody has changed the list of folders in the file of this workspace.
    pub(in crate::workbench) fn follow_workspace_file(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.folder_changes.pending {
            return;
        }
        self.folder_changes.stale = false;
        if self.awaits_folders() {
            return self.find_folders(w, cx);
        }
        let current = &self.workspace.project;
        let Some(next) = current.renewed() else {
            self.folder_changes.refused = None;
            return;
        };
        if self.folder_changes.refused.as_ref() == Some(&next) {
            return;
        }
        let plan = FolderChange::follow(current, next.clone());
        self.folder_changes.refused = Some(next);
        self.review_folders(plan, None, w, cx);
    }

    /// The first answer about the folders of a workspace file over there. No
    /// question is needed, since nothing runs before the one about trust.
    pub(in crate::workbench) fn adopt_folders(
        &mut self,
        project: Project,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let target = Target::read(&project, self)?;
        let next = self.prepare_session_move(&project, false)?;
        self.take_folders(project, target, next, w, cx);
        Ok(())
    }

    fn check_folder_edit(&self, cx: &gpui::App) -> Result<()> {
        self.check_folder_change()?;
        ensure!(
            !self.auxiliary.busy(),
            "Close the other editor windows before changing workspace folders."
        );
        ensure!(
            !self.explorer.busy() && !self.search.applying && !self.changing_files(),
            "Finish file edits and saves before changing workspace folders."
        );
        ensure!(
            self.git_update.is_none()
                && !self.git_commit.running
                && !self.git_commit.input.read(cx).is_composing()
                && self.gallery.installing.is_none()
                && self.gallery.pending_install.is_none(),
            "Finish Git and extension operations before changing workspace folders."
        );
        ensure!(
            !self
                .tabs
                .iter()
                .any(|t| t.binary().is_some_and(|b| b.dirty)),
            "Save pending binary editor changes before moving the recovery session."
        );
        if let Some(path) = &self.workspace.project.file {
            ensure!(
                !self.index(path).is_some_and(|i| self.tabs[i].dirty()),
                "Save the workspace file before changing its folders."
            );
        }
        Ok(())
    }

    fn review_folders(
        &mut self,
        plan: Result<FolderChange>,
        origin: Option<(u64, String)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = origin.as_ref().map(|(id, _)| *id);
        let plan = match plan {
            Ok(plan) if self.needs_other_window(&plan.project) => {
                return self.start_anew(plan, request, w, cx);
            }
            plan => plan,
        };
        let prepared = plan.and_then(|plan| {
            ensure!(
                !self.folder_changes.pending,
                "Another folder change is awaiting approval."
            );
            self.check_folder_edit(cx)?;
            let target = Target::read(&plan.project, self)?;
            Ok((plan, target))
        });
        let (plan, target) = match prepared {
            Ok(data) => data,
            Err(e) => {
                if let Some(id) = request {
                    self.reply(id, false, Value::Null);
                }
                return self.message("warn", format!("Workspace unchanged. {e:#}"), cx);
            }
        };
        let asks = !trust::changes_vouched(&self.workspace.project, &plan.project);
        let trusted = self.is_trusted();
        let action = if trusted {
            "Trust for This Session and Apply"
        } else {
            "Apply in Restricted Mode"
        };
        let mut detail = format!(
            "Current folders\n{}\n\nProposed folders\n{}",
            overview(&self.workspace.project),
            overview(&plan.project)
        );
        if let Some(file) = &plan.project.file {
            let file = workspace::full_label(file);
            detail.push_str(&match plan.writes() {
                true => format!("\n\nThis updates {file}"),
                false => format!("\n\n{file} names these folders now."),
            });
        }
        if trusted {
            detail.push_str("\n\nTrust allows settings, Git, tasks and extensions to run code from these folders. Loaded extensions stay active until reload.");
            if self.installed != target.installed || self.gallery.disabled != target.disabled {
                detail.push_str(" Installed extensions and enablement differ in the new workspace. Reload extensions to use that set.");
            }
        }
        if let Some((_, extension)) = origin {
            let name: String = extension
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect();
            detail.push_str(&format!("\n\nRequested by extension “{name}”"));
        }
        self.folder_changes.pending = true;
        let sender = self.host.as_ref().map(|h| h.sender.clone());
        let revision = self.folder_changes.revision;
        let finish = move |app: &mut Self, accept: bool, w: &mut Window, cx: &mut Context<Self>| {
            app.folder_changes.pending = false;
            let same_host = match (app.host.as_ref(), sender) {
                (Some(host), Some(sender)) => host.sender.same_channel(&sender),
                (None, None) => true,
                _ => false,
            };
            if !same_host && request.is_some() {
                return;
            }
            let mut ok = false;
            if accept
                && same_host
                && revision == app.folder_changes.revision
                && trusted == app.is_trusted()
            {
                match app.apply_folder_change(plan, target, w, cx) {
                    Ok(()) => ok = true,
                    Err(e) => app.message("error", format!("Workspace unchanged. {e:#}"), cx),
                }
            }
            if let Some(id) = request {
                app.reply(id, ok, Value::Null);
            }
            cx.notify();
        };
        if !asks {
            return finish(self, true, w, cx);
        }
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            let answer = self.folder_changes.decisions.pop_front().unwrap_or(false);
            finish(self, answer, w, cx);
            return;
        }
        let prompt = w.ask(
            PromptLevel::Warning,
            "Change workspace folders?",
            Some(&detail),
            &["Cancel", action],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let accept = matches!(prompt.await, Ok(1));
            let _ = this.update_here(cx, |app, w, cx| finish(app, accept, w, cx));
        })
        .detach();
    }

    /// Folders on a disk, on another computer and those of an extension need
    /// different windows.
    fn needs_other_window(&self, next: &Project) -> bool {
        remote::is(&next.root()) != self.is_off_disk() || next.authority() != self.authority()
    }

    /// The window starts again in place of this one, with the same editors.
    fn start_anew(
        &mut self,
        plan: FolderChange,
        request: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = &self.workspace.project;
        let changed = (self.check_folder_edit(cx))
            .and_then(|()| plan.validate(current))
            .and_then(|()| plan.persist(current));
        if let Some(id) = request {
            self.reply(id, changed.is_ok(), Value::Null);
        }
        match changed {
            Ok(()) => self.move_to(plan.project, w, cx),
            Err(error) => self.message("warn", format!("Workspace unchanged. {error:#}"), cx),
        }
    }

    fn apply_folder_change(
        &mut self,
        plan: FolderChange,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.check_folder_edit(cx)?;
        plan.validate(&self.workspace.project)?;
        ensure!(
            target == Target::read(&plan.project, self)?,
            "The workspace or its extension selection changed during review."
        );
        let next: session::SessionMove = self.prepare_session_move(&plan.project, false)?;
        plan.persist(&self.workspace.project)?;
        self.take_folders(plan.project, target, next, w, cx);
        Ok(())
    }

    /// From now on the window has these folders.
    fn take_folders(
        &mut self,
        project: Project,
        target: Target,
        next: session::SessionMove,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.folder_changes.revision += 1;
        self.move_trust(&project);
        self.installed = target.installed;
        self.gallery.profile = target.extensions;
        self.gallery.review_profile = false;
        self.gallery.disabled = target.disabled;
        self.remap_git_folders(&project);
        self.workspace.replace_project(project);
        self.warn_about_folders(cx);
        self.apply_session_move(next, cx);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        self.start_routing(cx);

        // Send the committed snapshot before any result, menu or tab events.
        if self.host.is_some() {
            self.folder_changes.host_revision += 1;
            self.send(
                json!({"type":"workspaceChanged","revision":self.folder_changes.host_revision,
                "folders":self.workspace.project.folders}),
            );
        }
        self.mount(true, w, cx);
        if self.is_off_disk() || self.workspace.project.has_provided() {
            self.send_settings(cx);
            self.load_settings(cx);
            self.watch_there(w, cx);
        }
        if matches!(
            self.picker,
            Some(
                Picker::Files
                    | Picker::CompareFile(_)
                    | Picker::Transfer(_)
                    | Picker::TerminalFolder(_)
                    | Picker::RemoveFolder
                    | Picker::ExternalShell
                    | Picker::TerminalProfile(_)
                    | Picker::Terminal(_)
                    | Picker::Runs(_)
                    | Picker::Repositories(_)
                    | Picker::ActiveRepository(_)
                    | Picker::GraphRepository(_)
                    | Picker::GraphNames(_)
                    | Picker::Versions(_)
                    | Picker::ExtensionProfiles(_)
                    | Picker::Installed(_)
                    | Picker::OtherSide(_)
                    | Picker::Places(_)
                    | Picker::Workspaces(_)
                    | Picker::NewExtensionProfile(_)
            )
        ) {
            self.dismiss(w, cx);
        }
        self.coverage.clear(cx);
        if self.is_trusted() {
            self.test_action("closeCoverage", None, cx);
        }
        self.close_history(w, cx);
        self.quick_files = Default::default();
        self.explorer.selection.single(None);
        self.explorer.clipboard = None;
        self.expanded = true;
        self.tree_scroll = Default::default();
        self.watch_project_settings(cx);
        self.reset_recommendations(cx);
        self.find_workspaces(false, w, cx);
        self.refresh_problems();
        self.run_search(cx);
        self.look_again(cx);
        self.refresh_git_gutters(cx);
        self.sync_blame(true, cx);
        self.refresh_timeline(false, cx);
        if let Some(entry) = recent::Entry::project(&self.workspace.project) {
            self.record_recent(entry, cx);
        }
        if self.authority().is_some() {
            self.refresh_folder_tasks(cx);
        }
        self.title(w);
        self.sync_window(w, cx);
        cx.notify();
    }
}
