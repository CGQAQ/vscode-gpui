//! Git status, comparisons, and the commands that change files, the index and
//! commits.
pub(crate) mod api;
pub(super) mod artifacts;
mod branch_names;
mod branch_settings;
mod branches;
pub(super) mod calls;
pub(super) mod cards;
pub(super) mod changes;
pub(super) mod commits;
pub(super) mod elsewhere;
pub(super) mod files;
pub(super) mod finding;
mod finding_settings;
mod flow;
mod folders;
mod git_settings;
pub(super) mod graph;
pub(super) mod ground;
pub(super) mod groups;
pub(super) mod helper;
mod helper_settings;
mod limit_settings;
pub(super) mod limits;
pub(super) mod marks;
pub(super) mod merge;
mod message;
pub(super) mod message_check;
mod migrating;
#[cfg(feature = "smoke")]
pub(super) use repository::partial::merge::fixture as merge_fixture;
mod partial;
mod preferences;
pub(super) mod protection;
pub(super) use repository::partial::PartialReview;
mod providers;
mod quick;
mod ranges;
mod ref_changes;
pub(super) mod ref_rows;
mod remote;
pub(super) mod repositories;
pub(super) mod repository;
mod repository_settings;
pub(super) mod several;
pub(super) mod staging;
pub(super) mod start;
pub(super) mod stash_tab;
mod stashes;
pub(super) mod syncing;
mod there;
pub(super) mod working;
mod worktrees;
use super::*;
pub(super) use folders::GitFolders;
#[cfg(feature = "smoke")]
pub(super) use folders::exercise_selection;
pub(super) use git_settings::preferences as git_preferences;
use media::{compare::Versions, pair::Origin};
pub(super) use message::CommitBox;
pub(super) use preferences::preferences as change_preferences;
pub(super) use providers::Providers;
pub(crate) use ranges::key_context;
#[cfg(feature = "smoke")]
pub(super) use repository::FOREIGN;
#[cfg(feature = "smoke")]
pub(super) use repository::fixture as git_fixture;
pub(super) use repository::{Blame, Change, Repository, Revision, versions};
pub(super) use there::{Changes as GitChanges, is_there};
use view_locations::Inner;

/// For the worktree on screen, which its main repository has to delete.
const DELETE_TREE: &str = "git.deleteWorktree2";

/// The title and the addresses of a comparison of a changed file.
pub(super) fn named(change: &Change) -> Option<(String, [String; 2])> {
    let uri = crate::address::of(&change.path)?;
    let of = |scheme| crate::address::with(scheme, &change.path).unwrap_or_default();
    let indexed = of("code-gpui-index:");
    let (addresses, label) = if change.staged {
        ([of("code-gpui-head:"), indexed], "Index")
    } else {
        let now = match change.is_submodule() {
            true => of("code-gpui-submodule:"),
            false => uri,
        };
        match change.conflict {
            true => ([of("code-gpui-ours:"), now], "Working Tree • Conflict"),
            false => ([indexed, now], "Working Tree"),
        }
    };
    Some((format!("{} ({label})", name(&change.path)), addresses))
}

impl Workbench {
    // Trusted folders come exclusively from the current native project.
    // A late reply must never reach a replacement host or workspace.
    pub(super) fn git_repositories(&mut self, request_id: u64, cx: &mut Context<Self>) {
        if !self.builtin_languages().git || !self.git_may_run() || !self.require_git(cx) {
            self.reply(request_id, false, Value::Null);
            return;
        }
        // What an extension has just opened should be there too.
        if !self.repositories.finding.looked || self.repositories.finding.task.is_some() {
            // There may be some.
            self.find_repositories(cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |app, cx| app.git_repositories(request_id, cx));
            })
            .detach();
            return;
        }
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let project = self.workspace.project.clone();
        let roots = self.known_roots().into_iter();
        let roots: Vec<_> = roots.map(|root| (self.reading(&root), root)).collect();
        let load = cx.background_spawn(async move {
            let snapshots = roots
                .iter()
                .filter_map(|(reading, root)| Repository::extension_snapshot(root, *reading))
                .collect::<Vec<_>>();
            (project, snapshots)
        });
        cx.spawn(async move |this, cx| {
            let (project, mut snapshots) = load.await;
            let _ = this.update(cx, |app, cx| {
                let ok = app.workspace.project == project
                    && app.builtin_languages().git
                    && app.git_may_run()
                    && app.require_git(cx);
                for row in &mut snapshots {
                    let root = row["root"].as_str().map(PathBuf::from).unwrap_or_default();
                    row["selected"] = (app.repositories.shown_root() == Some(&root)).into();
                    row["message"] = app.message_of(&root, cx).into();
                }
                let value = if ok {
                    Value::Array(snapshots)
                } else {
                    Value::Null
                };
                let mut reply =
                    json!({"type":"result","requestId":request_id,"ok":ok,"value":value});
                crate::remote::to_host(&mut reply);
                let _ = sender.send(reply);
            });
        })
        .detach();
    }

    pub(super) fn watch_git(&mut self, cx: &mut Context<Self>) {
        self.apply_git_settings(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let result = this.update(cx, |app, cx| {
                    app.fetch_sometimes(cx);
                    // Another computer says by itself when something changes.
                    if app.authority().is_some() {
                        return vec![];
                    }
                    if app.git_is_followed() && !app.git_is_writing() && app.git_task.is_none() {
                        app.refresh_git(cx);
                    }
                    app.other_followed()
                });
                let Ok(others) = result else { break };
                Self::read_others(&this, others, cx).await;
            }
        })
        .detach();
    }

    /// Whether something on screen depends on the state of a repository.
    fn git_is_followed(&self) -> bool {
        // A branch that remembers its editors matters elsewhere too.
        self.side_visible(Sidebar::Git)
            || self.graph.visible
            || self.inner_open(Inner::Repositories)
            || self.keeps_working_sets()
            || self.follows_git()
    }

    async fn read_others(
        this: &gpui::WeakEntity<Self>,
        others: Vec<PathBuf>,
        cx: &mut gpui::AsyncApp,
    ) {
        for root in others {
            let Ok(reading) = this.update(cx, |app, _| app.reading(&root)) else {
                return;
            };
            let from = root.clone();
            let load = cx.background_spawn(async move { Repository::load_as(&from, reading) });
            let repo = load.await;
            let _ = this.update(cx, |app, cx| app.update_lists_of(&root, &repo, cx));
        }
    }

    /// Look for changes after something happened that may have made some.
    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        self.ignored_names.forget();
        let is_known = !self.git.branch.is_empty();
        if is_known && !self.git_setting_on("autorefresh") {
            return;
        }
        if self.git.limited.is_none() {
            return self.read_git(cx);
        }
        // Reading so many changes for each saved file would take too long.
        if !self.git_is_writing() && self.git_may_run() && self.require_git(cx) {
            self.find_repositories(cx);
            self.look_at_graph(cx);
        }
    }

    pub(super) fn read_git(&mut self, cx: &mut Context<Self>) {
        if self.git_is_writing() || !self.git_may_run() || !self.require_git(cx) {
            return;
        }
        self.find_repositories(cx);
        self.look_at_graph(cx);
        self.read_shown(cx);
    }

    /// Read the state of the repository on screen.
    fn read_shown(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.repositories.shown_root().map(Path::to_owned) else {
            return;
        };
        let selected = self.repositories.shown;
        let asked = root.clone();
        let reading = self.reading(&root);
        let load = cx.background_spawn(async move { Repository::load_as(&root, reading) });
        self.git_task = Some(cx.spawn(async move |this, cx| {
            let git = load.await;
            let _ = this.update(cx, |this, cx| {
                if selected != this.repositories.shown || !this.git_may_run() {
                    return;
                }
                this.git_task = None;
                this.check_limit(&asked, &git, cx);
                if this.git_folders.asked.as_ref() != Some(&asked) {
                    this.git_folders.asked = Some(asked);
                    cx.notify();
                }
                if this.git != git {
                    this.git = git;
                    this.send(json!({"type":"gitUpdated"}));
                    this.refresh_git_gutters(cx);
                    this.sync_blame(true, cx);
                    cx.notify();
                }
                this.update_git_lists(cx);
            });
        }));
    }

    pub(super) fn git_command(&mut self, command: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_git(cx) {
            return;
        }
        if !self.git_enabled(self.git_root()) {
            let text = "Git is turned off. The setting git.enabled turns it on.";
            return self.message("info", text, cx);
        }
        if start::handles(command) {
            self.start_git(command, &Value::Null, None, w, cx);
            return;
        }
        if finding::handles(command) {
            return self.finding_command(command, w, cx);
        }
        if command == "git.showOutput" {
            return self.files_command(command, w, cx);
        }
        if helper::handles(command) {
            return self.editor_message_command(command, None, w, cx);
        }
        if self.workspace.project.is_empty() && self.repositories.all.is_empty() {
            return self.message("info", "Open a folder first.", cx);
        }
        if self.lines_available(command) {
            return self.lines_command(command, w, cx);
        }
        if partial::handles(command) {
            return self.partial_command(command, None, w, cx);
        }
        if command.starts_with("git.blame.") || command == "git.viewCommit" {
            return self.blame_command(command, w, cx);
        }
        let is_own = command == "git.selectRepository"
            || branches::handles(command)
            || commits::handles(command)
            || files::handles(command)
            || staging::handles(command)
            || worktrees::handles(command);
        if self.scm.active.is_some() && is_own {
            self.select_provider(None, cx);
        }
        if command == "git.selectRepository" {
            return self.pick_repository(w, cx);
        }
        if branches::handles(command) {
            return self.branch_command(command, None, w, cx);
        }
        if commits::handles(command) {
            return self.commit_command(command, w, cx);
        }
        if artifacts::handles(command) {
            return self.artifact_command(command, w, cx);
        }
        if stash_tab::handles(command) {
            return self.stash_tab_command(command, None, w, cx);
        }
        if files::reveals(command) {
            return self.reveal_changed_file(command, w, cx);
        }
        if command == migrating::MIGRATE {
            return self.migrate_changes(w, cx);
        }
        if command == DELETE_TREE {
            let root = self.git_root().to_owned();
            return self.worktree_row("git.deleteWorktree", root, w, cx);
        }
        if command == "git.acceptMerge" {
            return self.merge_command(merge::ACCEPT, w, cx);
        }
        if command == elsewhere::COMPARE {
            if self.enter_selected(w, cx) {
                self.compare_with_main(w, cx);
            }
            return;
        }
        if command.starts_with("git.timeline.") {
            return self.git_row_command(command, w, cx);
        }
        if staging::handles(command) {
            return self.staging_command(command, w, cx);
        }
        if several::handles(command) {
            return self.view_group(command, w, cx);
        }
        if files::handles(command) {
            return self.files_command(command, w, cx);
        }
        if worktrees::handles(command) {
            return self.worktree_command(command, None, w, cx);
        }
        let path = match self.front_tab() {
            Some(Tab::Diff(editor, _)) => editor.git.as_ref().map(|(path, _)| path.as_path()),
            Some(Tab::Images(pair)) => pair.origin.git.as_ref().map(|(path, _)| path.as_path()),
            _ => self.active_path(),
        };
        let path = path.map(Path::to_owned);
        if (path.as_ref()).is_some_and(|path| !self.enter_around(path, w, cx)) {
            return;
        }
        let staged = command == "git.openStaged";
        let Some(change) = self
            .git
            .changes
            .iter()
            .find(|c| c.staged == staged && Some(&c.path) == path.as_ref())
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
        if id.starts_with("git.") && !self.git_enabled(self.git_root()) {
            return false;
        }
        match id {
            // Buttons and menus run these for what they stand next to.
            "git.stageChange"
            | "git.stageFile"
            | "git.unstageFile"
            | "git.restoreCommitTemplate"
            | helper::ACCEPT
            | helper::DISCARD
            // The same as the command of VS Code.
            | "git.open"
            | "git.openFile2"
            | "git.fetchRef"
            | "git.acceptMerge"
            | DELETE_TREE
            | "git.pullRef"
            | "git.pushRef" => false,
            id if id.starts_with("git.timeline.")
                || artifacts::handles(id)
                || stash_tab::handles(id)
                || files::reveals(id) =>
            {
                false
            }
            migrating::MIGRATE => !self.git.branch.is_empty(),
            elsewhere::COMPARE => self.change_of_worktree().is_some(),
            "git.stageSelectedRanges" | "git.revertSelectedRanges" => {
                self.partial_available(id) || self.lines_available(id)
            }
            id if finding::handles(id) => self.finding_command_fits(id),
            "git.viewUntrackedChanges" => self.untracked() == groups::Untracked::Separate,
            id if branches::handles(id) => self.branch_command_fits(id),
            id if files::handles(id) || worktrees::handles(id) => self.file_command_fits(id),
            id if commits::handles(id) && id.ends_with("NoVerify") => {
                self.git_setting_on("allowNoVerifyCommit")
            }
            _ => self.partial_available(id),
        }
    }

    pub(super) fn open_change(&mut self, change: &Change, w: &mut Window, cx: &mut Context<Self>) {
        if change.is_submodule() {
            return self.show_submodule(change, w, cx);
        }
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
        if change.conflict && !change.is_submodule() {
            // Pictures can't be merged line by line.
            if self.compares_images(&change.path) || !self.git_setting_on(merge::offer::SETTING) {
                return self.open_change(&change, w, cx);
            }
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
        if !self.require_git(cx) {
            return;
        }
        if !self.git.changes.contains(&change) {
            return;
        }
        if self.git.foreseen {
            return self.compare_soon(change, refresh, keeps_focus, w, cx);
        }
        let is_file = !change.is_submodule();
        if is_file && refresh.is_none() && self.change_in_pages(&change, false, keeps_focus, w, cx)
        {
            self.git_diff = None;
            return;
        }
        if is_file && self.compares_images(&change.path) {
            return self.compare_pictures(change, keeps_focus, w, cx);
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
            let _ = this.update_here(cx, |app, w, cx| {
                if !app.require_git(cx) || refresh.is_some_and(|v| !matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.version == v)) {
                    return;
                }
                let (prepared, encoding, review) = match result {
                    Ok(ready) => ready,
                    Err(err) => {
                        let binary = custom::compared::is_binary(&err);
                        if !binary || !app.change_in_pages(&change, true, keeps_focus, w, cx) {
                            let text = format!("{} • {err:#}", name(&change.path));
                            app.message("error", text, cx);
                        }
                        return;
                    }
                };
                let Some((title, [origin, target])) = named(&change) else {
                    return;
                };
                let mut editor = diff::DiffEditor::new(title, origin, target, prepared);
                editor.encoding = encoding;
                editor.enable_partial(review);
                editor.timeline_path = Some(change.path.clone());
                editor.git = Some((change.path, change.staged));
                let placement = host::Placement {
                    preserve_focus: keeps_focus,
                    ..Default::default()
                };
                app.show_diff(editor, placement, w, cx);
            });
        }));
    }

    /// The list is ahead of Git, which has not said yet what is staged.
    fn compare_soon(
        &mut self,
        change: Change,
        refresh: Option<u64>,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let is_same =
                |other: &&Change| (&other.path, other.staged) == (&change.path, change.staged);
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let done = this.update_here(cx, |app, w, cx| {
                    if app.git.foreseen {
                        return false;
                    }
                    if let Some(change) = app.git.changes.iter().find(is_same).cloned() {
                        app.load_comparison(change, refresh, keeps_focus, w, cx);
                    }
                    true
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        }));
    }

    fn compare_pictures(
        &mut self,
        change: Change,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = change.clone();
        let read = cx.background_spawn(async move { source.pictures() });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let sources = read.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if !app.require_git(cx) {
                    return;
                }
                let sources = match sources {
                    Ok(sources) => sources,
                    Err(err) => {
                        let text = format!("{} • {err:#}", name(&change.path));
                        return app.message("error", text, cx);
                    }
                };
                let Some((title, addresses)) = named(&change) else {
                    return;
                };
                let versions = Versions {
                    title,
                    addresses,
                    sources,
                    origin: Origin {
                        timeline: Some(change.path.clone()),
                        git: Some((change.path, change.staged)),
                        ..Default::default()
                    },
                };
                let placement = host::Placement {
                    preserve_focus: keeps_focus,
                    ..Default::default()
                };
                app.show_images(versions, placement, w, cx);
            });
        }));
    }
}
