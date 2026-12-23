//! Git status, comparisons, and the commands that change files, the index and
//! commits.
mod actions;
mod branches;
pub(super) mod calls;
pub(super) mod changes;
pub(super) mod commits;
mod flow;
mod folders;
mod git_settings;
pub(super) mod graph;
pub(super) mod groups;
pub(super) mod merge;
mod message;
pub(super) mod message_check;
#[cfg(feature = "smoke")]
pub(super) use repository::partial::merge::fixture as merge_fixture;
mod partial;
mod preferences;
pub(super) use repository::partial::PartialReview;
mod providers;
mod quick;
mod ranges;
mod remote;
pub(super) mod repositories;
mod repository;
pub(super) mod staging;
use super::*;
pub(super) use folders::GitFolders;
#[cfg(feature = "smoke")]
pub(super) use folders::exercise_selection;
pub(super) use git_settings::preferences as git_preferences;
pub(super) use message::CommitBox;
pub(super) use preferences::preferences as change_preferences;
pub(super) use providers::Providers;
pub(crate) use ranges::key_context;
pub(super) use repository::actions::Plan as GitPlan;
#[cfg(feature = "smoke")]
pub(super) use repository::actions::fixture as git_fixture;
pub(super) use repository::{Blame, Branches, Change, Repository, Revision};

impl Workbench {
    // Trusted folders come exclusively from the current native project.
    // A late reply must never reach a replacement host or workspace.
    pub(super) fn git_repositories(&mut self, request_id: u64, cx: &mut Context<Self>) {
        if !self.builtin_languages().git || !self.require_trust(cx) {
            self.reply(request_id, false, Value::Null);
            return;
        }
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let project = self.workspace.project.clone();
        let load = cx.background_spawn(async move {
            let snapshots = project
                .folders
                .iter()
                .filter_map(|folder| Repository::extension_snapshot(&folder.path))
                .collect::<Vec<_>>();
            (project, snapshots)
        });
        cx.spawn(async move |this, cx| {
            let (project, snapshots) = load.await;
            let _ = this.update(cx, |app, cx| {
                let ok = app.workspace.project == project
                    && app.builtin_languages().git
                    && app.require_trust(cx);
                let value = if ok {
                    Value::Array(snapshots)
                } else {
                    Value::Null
                };
                let _ = sender
                    .send(json!({"type":"result","requestId":request_id,"ok":ok,"value":value}));
            });
        })
        .detach();
    }

    pub(super) fn watch_git(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let result = this.update(cx, |app, cx| {
                    // A branch that remembers its editors matters elsewhere too.
                    if (app.side_visible(Sidebar::Git) || app.keeps_working_sets())
                        && app.git_update.is_none()
                        && !app.git_commit.running
                        && app.git_task.is_none()
                    {
                        app.refresh_git(cx);
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        if self.git_update.is_some()
            || self.git_commit.running
            || !self.trust.trusted
            // The folder that dialogs start from may be a repository.
            || self.workspace.project.is_empty()
            || !self.require_trust(cx)
        {
            return;
        }
        self.find_repositories(cx);
        self.look_at_graph(cx);
        let root = self.git_root().to_owned();
        let selected = self.git_folders.selected;
        let load = cx.background_spawn(async move { Repository::load(&root) });
        self.git_task = Some(cx.spawn(async move |this, cx| {
            let git = load.await;
            let _ = this.update(cx, |this, cx| {
                if selected != this.git_folders.selected || !this.trust.trusted {
                    return;
                }
                this.git_task = None;
                if this.git != git {
                    this.git = git;
                    this.send(json!({"type":"gitUpdated"}));
                    this.refresh_git_gutters(cx);
                    this.sync_blame(true, cx);
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn git_command(&mut self, command: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(cx) {
            return;
        }
        if self.workspace.project.is_empty() {
            return self.message("info", "Open a folder first.", cx);
        }
        if self.lines_available(command) {
            return self.lines_command(command, w, cx);
        }
        if partial::handles(command) {
            return self.partial_command(command, None, w, cx);
        }
        if let Some(action) = repository::actions::Action::parse(command) {
            if self.scm.active.is_some() {
                self.select_provider(None, cx);
            }
            return self.start_git_action(action, w, cx);
        }
        if command.starts_with("git.blame.") || command == "git.viewCommit" {
            return self.blame_command(command, w, cx);
        }
        let is_own = command == "git.selectRepository"
            || commits::handles(command)
            || staging::handles(command);
        if self.scm.active.is_some() && is_own {
            self.select_provider(None, cx);
        }
        if command == "git.selectRepository" {
            return self.pick_repository(w, cx);
        }
        if matches!(command, "git.checkout" | "git.branch") {
            return self.pick_branch(command == "git.branch", w, cx);
        }
        if commits::handles(command) {
            return self.commit_command(command, w, cx);
        }
        if staging::handles(command) {
            return self.staging_command(command, w, cx);
        }
        let path = match self.tabs.get(self.active) {
            Some(Tab::Diff(editor, _)) => editor.git.as_ref().map(|(path, _)| path.as_path()),
            _ => self.active_path(),
        };
        let staged = command == "git.openStaged";
        let Some(change) = self
            .git
            .changes
            .iter()
            .find(|c| c.staged == staged && Some(c.path.as_path()) == path)
            .cloned()
        else {
            self.message(
                "info",
                if staged {
                    "No staged changes for this file."
                } else {
                    "No unstaged changes for this file."
                },
                cx,
            );
            return;
        };
        self.compare_change(change, false, w, cx);
    }

    /// Whether a command belongs into the list of all commands now.
    pub(super) fn git_command_listed(&self, id: &str) -> bool {
        match id {
            // Buttons and menus run these for what they stand next to.
            "git.stageChange"
            | "git.stageFile"
            | "git.unstageFile"
            | "git.restoreCommitTemplate" => false,
            "git.stageSelectedRanges" | "git.revertSelectedRanges" => {
                self.partial_available(id) || self.lines_available(id)
            }
            id if commits::handles(id) && id.ends_with("NoVerify") => {
                self.git_setting_on("allowNoVerifyCommit")
            }
            _ => self.partial_available(id),
        }
    }

    pub(super) fn open_change(&mut self, change: &Change, w: &mut Window, cx: &mut Context<Self>) {
        match change.open_path() {
            Ok(path) => {
                self.open_file(path, None, w, cx);
            }
            Err(err) => self.message("error", format!("{err:#}"), cx),
        }
    }

    pub(super) fn comparison_encoding(&self, path: &Path) -> document::Encoding {
        self.index(path)
            .and_then(|ix| self.tabs[ix].doc())
            .map(|doc| doc.saved.format().fallback())
            .unwrap_or_else(|| self.settings.default_encoding(Some(path)).encoding)
    }

    pub(super) fn compare_change(
        &mut self,
        change: Change,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if change.conflict {
            return self.open_merge(change, w, cx);
        }
        self.load_comparison(change, None, keeps_focus, w, cx);
    }

    fn load_comparison(
        &mut self,
        change: Change,
        refresh: Option<u64>,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        if !self.git.changes.contains(&change) {
            return;
        }
        let fallback = self.comparison_encoding(&change.path);
        let buffer = self
            .index(&change.path)
            .and_then(|ix| self.tabs[ix].doc())
            .filter(|doc| !change.staged && doc.dirty())
            .map(|doc| (doc.text.clone(), doc.format()));
        let source = change.clone();
        let root = self.git_root().to_owned();
        let rules = self.diff_rules(&change.path);
        let model = cx.background_spawn(async move {
            let saved = buffer.is_none();
            let (before, after, encoding) = source.compare_as(
                buffer.map(|(text, format)| (text.to_string(), format)),
                fallback,
            )?;
            let review = if saved && encoding.encoding == document::Encoding::Utf8 {
                source.partial_review(&root).ok()
            } else {
                None
            };
            anyhow::Ok((diff::Prepared::with(before, after, rules), encoding, review))
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = model.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if !app.require_trust(cx) || refresh.is_some_and(|v| !matches!(app.tabs.get(app.active), Some(Tab::Diff(editor, _)) if editor.version == v)) {
                    return;
                }
                let (prepared, encoding, review) = match result {
                    Ok(ready) => ready,
                    Err(err) => {
                        app.message("error", format!("{} • {err:#}", name(&change.path)), cx);
                        return;
                    }
                };
                let Ok(uri) = url::Url::from_file_path(&change.path) else {
                    return;
                };
                let indexed = uri.as_str().replacen("file:", "code-gpui-index:", 1);
                let (origin, target, label) = if change.staged {
                    (
                        uri.as_str().replacen("file:", "code-gpui-head:", 1),
                        indexed,
                        "Index",
                    )
                } else if change.conflict {
                    (
                        uri.as_str().replacen("file:", "code-gpui-ours:", 1),
                        uri.into(),
                        "Working Tree • Conflict",
                    )
                } else {
                    (indexed, uri.into(), "Working Tree")
                };
                let title = format!("{} ({label})", name(&change.path));
                let mut editor = diff::DiffEditor::new(title, origin, target, prepared);
                editor.encoding = encoding;
                editor.enable_partial(review);
                editor.git = Some((change.path, change.staged));
                let placement = host::Placement {
                    preserve_focus: keeps_focus,
                    ..Default::default()
                };
                app.show_diff(editor, placement, w, cx);
            });
        }));
    }
}
