//! Folder trust is stored beside the workspace's profile data, never in the
//! repository. Restoring text buffers is independent of starting extensions.
use super::*;
use crate::remote::provided;
use anyhow::{Context as _, Result, ensure};
use parts::banner::Closed;
use std::{fs, io::Write};

pub(super) mod files;
pub(super) mod folders;
mod hosts;
pub(super) mod page;
mod settings;

pub(super) use settings::preferences;

pub(super) const MANAGE: &str = "workbench.trust.manage";

const GRANTED: &[u8] = b"trusted-v1\n";
const RESTRICTED: &[u8] = b"restricted-v1\n";
const BANNER: &str = "banner-closed";
const QUESTION: &str = "security.workspace.trust.startupPrompt";

fn decision(path: &Path) -> Result<Option<bool>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && meta.len() <= 32,
        "Invalid workspace trust file"
    );
    Ok(Some(fs::read(path)? == GRANTED))
}

fn record(path: &Path, choice: bool) -> Result<()> {
    let parent = path.parent().context("Missing trust directory")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(if choice { GRANTED } else { RESTRICTED })?;
    file.as_file().sync_all()?;
    crate::long_path::persist(file, path)?;
    Ok(())
}

fn marker(root: &Path) -> Result<PathBuf> {
    Ok(crate::installed::for_workspace(root)?.with_extension("trust"))
}

/// Where the decision for a window is. Each window without a folder has its
/// own.
fn marker_of(project: &workspace::Project) -> Result<PathBuf> {
    let file = match project.window {
        Some(_) => project.session()?,
        None => project.identity()?,
    };
    Ok(file.with_extension("trust"))
}

/// Nobody has to trust folders that come from an extension. The user has
/// trusted that one.
pub(super) fn vouched(project: &workspace::Project) -> bool {
    !project.folders.is_empty()
        && (project.folders.iter()).all(|folder| provided::is_vouched(&folder.path))
        && (project.file.is_none() || projects::untitled::is_untitled(project))
}

/// Whether nothing more can run because of a new list of folders: only those
/// that nobody has to trust come, go or move. A file with such folders alone
/// still needs it.
pub(super) fn changes_vouched(now: &workspace::Project, next: &workspace::Project) -> bool {
    if now.main().is_none_or(|main| main.is_provided()) {
        return vouched(next);
    }
    let guarded = |project: &workspace::Project| -> Vec<PathBuf> {
        let folders = project.folders.iter().map(|folder| &folder.path);
        let folders = folders.filter(|path| !provided::is_vouched(path));
        folders.cloned().collect()
    };
    (now.has_provided() || next.has_provided()) && guarded(now) == guarded(next)
}

/// A window without a folder is gone for good, and its session with it.
pub(super) fn forget_window(session: &Path) -> Result<()> {
    let _ = fs::remove_file(session.with_extension(BANNER));
    folders::forget(&session.with_extension("trust"))
}

/// Whether a folder that is not open here is trusted, by itself or because of
/// a folder around it.
pub(super) fn trusts(root: &Path) -> bool {
    marker(root).is_ok_and(|marker| match decision(&marker) {
        Ok(Some(trusted)) => trusted,
        Ok(None) => folders::trusts(&marker, root),
        Err(_) => false,
    })
}

/// The same answer as in a window with this folder.
pub(super) fn trust(root: &Path) -> Result<()> {
    folders::trust(&marker(root)?, root)
}

/// What the decision is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scope {
    Window,
    Folder,
    Workspace,
}

impl Scope {
    fn of(project: &workspace::Project) -> Self {
        match project {
            project if project.window.is_some() => Self::Window,
            project if project.multi() => Self::Workspace,
            _ => Self::Folder,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Folder => "folder",
            Self::Workspace => "workspace",
        }
    }
}

/// Trust a window, and everything in its folder if it has just one.
fn keep(marker: &Path, project: &workspace::Project) -> Result<()> {
    let mut memory = folders::memory(marker);
    memory.folder = project.window.is_none() && !project.multi();
    memory.path = match (&project.file, &project.folders[..]) {
        (Some(file), _) => Some(file.clone()),
        (None, [folder]) => Some(folder.path.clone()),
        _ => None,
    };
    folders::remember(marker, &memory)?;
    record(marker, true)
}

#[derive(Default)]
pub(super) struct State {
    pub trusted: bool,
    /// The user turned Restricted Mode off, so everything is trusted.
    pub off: bool,
    /// What the setting said the last time.
    enabled: Option<bool>,
    marker: Option<PathBuf>,
    /// Trust that lasts for this session alone has no decision behind it.
    kept: bool,
    pub prompting: bool,
    /// The files that a window without a folder starts with.
    startup: Vec<PathBuf>,
    memory: folders::Memory,
    pub banner: Closed,
    /// What the page lists.
    pub list: Vec<folders::Entry>,
    /// Most workflows open files from anywhere, and nobody answers there.
    #[cfg(feature = "smoke")]
    pub asks: bool,
}

impl State {
    pub fn new(files: &[crate::cli::StartupEditor]) -> Self {
        Self {
            startup: files.iter().map(|file| file.path().to_owned()).collect(),
            ..Default::default()
        }
    }

    fn mark(&mut self, path: PathBuf) {
        self.banner = Closed {
            now: false,
            before: path.with_extension(BANNER).is_file(),
        };
        self.marker = Some(path);
    }

    /// The banner of this workspace stays closed.
    pub(super) fn close_banner(&mut self) {
        self.banner = Closed {
            now: true,
            before: true,
        };
        if let Some(path) = &self.marker {
            let path = path.with_extension(BANNER);
            let _ = path.parent().map(fs::create_dir_all);
            // At worst the banner shows again.
            let _ = fs::write(path, "");
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
impl State {
    // External CLI requests must not inherit elevated capabilities from an
    // older window after revocation, or a session-only folder decision.
    fn can_receive_files(&self) -> Result<bool> {
        if !self.trusted || self.off {
            return Ok(true);
        }
        let marker = self
            .marker
            .as_deref()
            .context("Missing workspace identity")?;
        Ok(decision(marker)? == Some(true))
    }
}

impl Workbench {
    pub(super) fn check_folder_change(&self) -> Result<()> {
        ensure!(
            !self.trust.prompting,
            "Finish the current trust decision first"
        );
        ensure!(
            self.trust.marker == Some(marker_of(&self.workspace.project)?),
            "The workspace identity changed. Reopen it to review trust."
        );
        Ok(())
    }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub(super) fn trust_lasts(&self) -> Result<bool> {
        Ok(self.trust.can_receive_files()? || self.folders_vouch())
    }

    /// Whether every folder here is trusted because of a folder around it, or
    /// because it was trusted by itself.
    fn folders_vouch(&self) -> bool {
        let project = &self.workspace.project;
        let Some(known) = self.trust.marker.as_deref() else {
            return false;
        };
        let ours = |file: &PathBuf| {
            projects::untitled::is_untitled(project) || folders::trusts(known, file)
        };
        !project.folders.is_empty()
            && project.folders.iter().all(|folder| {
                provided::is_vouched(&folder.path) || folders::trusts(known, &folder.path)
            })
            && project.file.as_ref().is_none_or(ours)
    }

    /// Whether a window without a folder opened for files that nobody trusts.
    fn starts_with_strangers(&self) -> bool {
        let project = &self.workspace.project;
        self.trust.marker.as_deref().is_some_and(|marker| {
            let strange = |file: &PathBuf| !folders::trusts(marker, file);
            project.window.is_some() && self.trust.startup.iter().any(strange)
        })
    }

    /// What counts for this window. None if nobody has decided.
    fn judge(&self, cx: &gpui::App) -> Result<Option<bool>> {
        let marker = self.trust.marker.as_deref().context("Unknown workspace")?;
        if vouched(&self.workspace.project) {
            return Ok(Some(true));
        }
        // What somebody said about this very window counts more than a folder
        // around it.
        if let Some(said) = decision(marker)? {
            return Ok(Some(said));
        }
        if self.workspace.project.window.is_none() {
            return Ok(self.folders_vouch().then_some(true));
        }
        if self.starts_with_strangers() {
            return Ok(Some(false));
        }
        // An answer from before every window had one of its own.
        let shared = crate::installed::without_folder()?.with_extension("trust");
        Ok(Some(match decision(&shared)? {
            Some(said) => said,
            None => windows::preferences(cx)[settings::EMPTY_WINDOW] != false,
        }))
    }

    /// Give a saved copy of this workspace the decision made for these folders.
    pub(super) fn copy_trust(&self, project: &workspace::Project) -> Result<()> {
        let marker = self.trust.marker.as_deref().context("Unknown workspace")?;
        if decision(marker)? == Some(true) {
            keep(&marker_of(project)?, project)?;
        }
        Ok(())
    }

    pub(super) fn move_trust(&mut self, project: &workspace::Project) {
        // A trusted window requires a new affirmative decision in the folder
        // dialog. It applies only to this session. Restricted windows stay so.
        if let Ok(marker) = marker_of(project) {
            self.trust.mark(marker);
        }
        self.trust.kept = false;
    }

    // Only the dedicated smoke executable invocation creates disposable test
    // projects. Building with the feature alone grants no privileges.
    pub(super) fn init_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let result = marker_of(&self.workspace.project).and_then(|marker| {
            self.trust.mark(marker);
            self.judge(cx)
        });
        let preferences = windows::preferences(cx);
        // `--disable-workspace-trust` does the same for one start.
        if preferences[settings::ENABLED] == false || crate::cli::session().trusts_all {
            self.trust.off = true;
            self.hold_trusted(true);
            return;
        }
        let question = preferences[QUESTION].clone();
        let has_folder = self.workspace.project.window.is_none();
        match result {
            Ok(said) if self.authority().is_some() => {
                self.trust.kept = true;
                self.hold_trusted(said == Some(true));
                self.distant.asks_for_trust = match said {
                    Some(said) => !said && question == "always" && has_folder,
                    None => question != "never",
                };
            }
            Ok(Some(true)) => {
                self.hold_trusted(true);
                self.trust.kept = true;
                self.name_trusted();
            }
            Ok(Some(false)) => {
                self.trust.kept = true;
                self.keep_strangers_out();
                if question == "always" && has_folder {
                    cx.defer_here(w, |app, w, cx| app.ask_for_trust(w, cx));
                }
            }
            #[cfg(feature = "smoke")]
            Ok(None)
                if std::env::args_os()
                    .nth(1)
                    .is_some_and(|arg| arg == "--smoke-test") =>
            {
                self.hold_trusted(true);
            }
            Ok(None) => {
                self.trust.kept = true;
                if question != "never" {
                    cx.defer_here(w, |app, w, cx| app.ask_for_trust(w, cx));
                }
            }
            Err(err) => self.message(
                "warn",
                format!("Restricted Mode. Cannot read workspace trust. {err:#}"),
                cx,
            ),
        }
    }

    /// Say what it means when somebody turns Restricted Mode off.
    pub(super) fn tell_trust_off(&mut self, cx: &mut Context<Self>) {
        let enabled = self.settings.user[settings::ENABLED] != false;
        if self
            .trust
            .enabled
            .replace(enabled)
            .is_none_or(|before| before == enabled)
        {
            return;
        }
        const OFF: &str = "Workspace Trust is turned off. Every folder that you open from now on is trusted, and its settings and tasks can run code without a question.";
        match enabled {
            true => self.retract(OFF),
            false => self.message("warn", OFF, cx),
        }
    }

    pub(super) fn require_trust(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_distant("This", cx) {
            return false;
        }
        if !self.trust.trusted {
            self.message(
                "info",
                "Restricted Mode. Use Manage Workspace Trust to enable this action.",
                cx,
            );
            return false;
        }
        if marker_of(&self.workspace.project).ok().as_ref() != self.trust.marker.as_ref() {
            self.message(
                "warn",
                "This folder changed. Reopen it to review workspace trust.",
                cx,
            );
            return false;
        }
        true
    }

    /// The list of trusted folders names those from before it was there.
    fn name_trusted(&mut self) {
        let Some(marker) = &self.trust.marker else {
            return;
        };
        if self.trust.memory.path.is_none()
            && self.workspace.project.window.is_none()
            && decision(marker).is_ok_and(|said| said == Some(true))
        {
            match keep(marker, &self.workspace.project) {
                Ok(()) => self.trust.memory = folders::memory(marker),
                Err(error) => self.log(format!("Could not list a trusted folder. {error:#}")),
            }
        }
    }

    /// The files of a restricted window come back with it, and so does the
    /// mode.
    fn keep_strangers_out(&mut self) {
        if self.starts_with_strangers()
            && let Some(marker) = &self.trust.marker
            && let Err(error) = record(marker, false)
        {
            self.log(format!("Could not save workspace trust. {error:#}"));
        }
    }

    /// Whether the user trusts this window, wherever its folder is.
    pub(super) fn is_trusted(&self) -> bool {
        self.trust.trusted || self.distant.trusted
    }

    /// Trust in another computer allows nothing here. So `trusted` stays off
    /// in its window, and with it whatever would run on this computer. The same
    /// goes for a folder that an extension provides.
    fn hold_trusted(&mut self, trusted: bool) {
        match self.is_off_disk() {
            true => self.distant.trusted = trusted,
            false => self.trust.trusted = trusted,
        }
    }

    pub(super) fn ask_for_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.trust.prompting || self.is_trusted() || self.folder_changes.pending {
            return;
        }
        let folder = self.workspace.project.description();
        let there = format!(
            "{folder}\n\nTrust allows all extensions, tasks, debugging, Git and the settings of the folder. Extensions can run code as your user, on this computer and on the other one. Tasks, debugging and Git run on the other one.\n\nChange this later with Manage Workspace Trust."
        );
        let provided = format!(
            "{folder}\n\nTrust allows all extensions, their tasks, debuggers and tests, and the settings of the folder. Extensions can run code as your user. Git doesn't work in a virtual folder yet, so trust doesn't turn it on.\n\nChange this later with Manage Workspace Trust."
        );
        let detail = format!(
            "{folder}\n\nTrust allows all extensions, tasks, debugging, Git and workspace settings. Extensions can run code as your user. Choose Restricted Mode to browse and edit files without running workspace code. Only extensions that say they support it run there.\n\nChange this later with Manage Workspace Trust."
        );
        let prompt = w.ask(
            PromptLevel::Warning,
            "Do you trust the authors of this workspace?",
            Some(if self.is_virtual() {
                &provided
            } else if self.is_off_disk() {
                &there
            } else {
                &detail
            }),
            &["Restricted Mode", "Trust Workspace"],
            cx,
        );
        self.trust.prompting = true;
        cx.spawn_in(w, async move |this, cx| {
            let choice = prompt.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.trust.prompting = false;
                let Ok(index) = choice else { return };
                if !app.is_trusted() {
                    app.set_trust(index == 1, w, cx);
                }
                app.settle_extensions(w, cx);
            });
        })
        .detach();
    }

    /// The folder around the one that is open here.
    pub(super) fn parent_folder(&self) -> Option<&Path> {
        let project = &self.workspace.project;
        let [folder] = &project.folders[..] else {
            return None;
        };
        let parent = folder.path.parent().filter(|_| !project.multi())?;
        if crate::remote::is(parent) {
            return None;
        }
        // Everything on a disk is too much.
        parent.parent().and(Some(parent))
    }

    /// Closing the question is the last answer.
    fn ask_about_trust(
        &mut self,
        question: &str,
        detail: &str,
        answers: &[&str],
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let last = answers.len() - 1;
        let answers: Vec<_> = (answers.iter().enumerate())
            .map(|(ix, text)| match ix {
                ix if ix == last => gpui::PromptButton::cancel(text.to_string()),
                _ => gpui::PromptButton::new(text.to_string()),
            })
            .collect();
        let answer = w.ask(PromptLevel::Warning, question, Some(detail), &answers, cx);
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await.unwrap_or(last);
            let _ = this.update_here(cx, |app, w, cx| done(app, answer, w, cx));
        })
        .detach();
    }

    /// Keep something about this window for the next time.
    fn remember_trust(
        &mut self,
        change: impl FnOnce(&mut folders::Memory),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.trust.memory);
        if let Some(marker) = &self.trust.marker
            && let Err(error) = folders::remember(marker, &self.trust.memory)
        {
            self.log(format!("Could not remember workspace trust. {error:#}"));
        }
        cx.notify();
    }

    /// Follow the decisions after somebody changed one of them, in all windows
    /// of the app.
    fn review_all_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.review_trust(w, cx);
        for (handle, view) in windows::others(cx.entity_id(), cx) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |app, cx| app.review_trust(w, cx));
                });
            });
        }
    }

    fn review_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.list_trusted();
        cx.notify();
        if self.trust.off {
            return;
        }
        let trusted = self.judge(cx).is_ok_and(|said| said == Some(true));
        if trusted {
            self.trust.kept = true;
        }
        if trusted != self.is_trusted() && self.trust.kept && self.may_turn(trusted, cx) {
            self.turn_trust(trusted, w, cx);
        }
    }

    /// Nothing that needs trust may be under way when it ends.
    fn may_turn(&mut self, trusted: bool, cx: &mut Context<Self>) -> bool {
        if self.trust.trusted && !trusted {
            if !self.can_restart_host(cx) {
                return false;
            }
            if self.git_update.is_some()
                || self.git_commit.running
                || self.gallery.installing.is_some()
            {
                self.message(
                    "info",
                    "Finish Git and extension operations before changing workspace trust.",
                    cx,
                );
                return false;
            }
        }
        true
    }

    pub(super) fn set_trust(&mut self, trusted: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.trust.off || !self.may_turn(trusted, cx) {
            return;
        }
        let project = &self.workspace.project;
        let result = marker_of(project).and_then(|marker| {
            ensure!(
                self.trust.marker.as_ref() == Some(&marker),
                "The folder identity changed. Reopen it first."
            );
            match trusted {
                true => keep(&marker, project),
                false => record(&marker, false),
            }
        });
        if let Err(err) = result {
            self.message(
                "error",
                format!("Could not save workspace trust. {err:#}"),
                cx,
            );
            return;
        }
        if let Some(marker) = &self.trust.marker {
            self.trust.memory = folders::memory(marker);
        }
        self.trust.kept = true;
        // The next window for one of these folders can depend on this one.
        self.review_all_trust(w, cx);
        if self.is_trusted() != trusted {
            self.turn_trust(trusted, w, cx);
        }
    }

    fn turn_trust(&mut self, trusted: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.hold_trusted(trusted);
        if self.is_off_disk() {
            self.trust.banner.now = false;
            self.leave_banner(w, cx);
            self.reload_settings(cx);
            if !trusted {
                self.leave_git_there();
                self.host_task = None;
                self.clear_host(w, cx);
            }
            self.refresh_recommendations(cx);
            // The way to the other computer can lead through an extension.
            // Then the connection goes away for a moment and comes back.
            match self.is_virtual() {
                true => self.follow_trust(w, cx),
                false => self.settle_extensions(w, cx),
            }
            return cx.notify();
        }
        if !trusted && self.trust.memory.outside {
            self.remember_trust(|memory| memory.outside = false, cx);
        }
        self.trust.banner.now = false;
        self.leave_banner(w, cx);
        self.refresh_recommendations(cx);
        self.reload_settings(cx);
        if trusted {
            self.refresh_git(cx);
        } else {
            self.git_task = None;
            self.git_diff = None;
            self.git_merges.retain(|_, merge| merge.is_local());
            self.git = Default::default();
            self.close_history(w, cx);
            self.host_task = None;
            self.clear_host(w, cx);
        }
        self.follow_trust(w, cx);
        cx.notify();
    }
}

#[cfg(feature = "smoke")]
pub(super) fn exercise(w: &mut Window, cx: &mut gpui::App) {
    let project = tempfile::tempdir().unwrap();
    let root = workspace::canonicalize(project.path())
        .unwrap()
        .join("trust-test");
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{"files.autoSave":"afterDelay"}"#,
    )
    .unwrap();
    let key = marker(&root).unwrap();
    record(&key, false).unwrap();
    let package = project.path().join("inspector.vsix");
    super::smoke::sample_archive(&package);
    let dir = crate::installed::for_workspace(&root).unwrap();
    let installed = crate::installed::stage(&package, &dir)
        .unwrap()
        .install()
        .unwrap();
    let file = root.join("notes.ts");
    fs::write(&file, "keep this text").unwrap();
    let view = cx.new(|cx| {
        Workbench::new(
            Launch {
                project: crate::workspace::Project::single(root.clone()),
                files: vec![file.into()],
                extensions: vec![
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme"),
                ],
                disable_extensions: false,
            },
            w,
            cx,
        )
    });
    view.update(cx, |app, cx| {
        assert!(
            !app.trust.trusted
                && app.host.is_some()
                && app.active_terminal().is_none()
                && app.git_task.is_none()
        );
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.installed, vec![installed]);
        let editor = app.tabs[0].doc().unwrap().editor.clone();
        editor.update(cx, |s, cx| s.replace_all("work in progress", w, cx));
        app.changed(0, w, cx);
        assert!(app.tabs[0].dirty());
        app.task_command("buildTask", w, cx);
        app.debug_action("start", w, cx);
        assert!(app.debug.status == host::debug::Status::Idle && !app.tasks.busy());
        assert!(app.settings.workspace.get("files.autoSave").is_none());
        assert!(!app.has_script_tabs());
        app.set_trust(true, w, cx);
        assert_eq!(decision(&key).unwrap(), Some(true));
        assert!(app.host.is_some());
        assert!(app.settings.workspace.get("files.autoSave").is_some());
        app.set_trust(false, w, cx);
        assert_eq!(decision(&key).unwrap(), Some(false));
        assert!(app.host.is_some() && app.tabs.len() == 1 && app.git_task.is_none());
        assert!(app.settings.workspace.get("files.autoSave").is_none());
        assert!(app.tabs[0].dirty());
        assert_eq!(app.tabs[0].doc().unwrap().text.as_ref(), "work in progress");
        app.finish_session(false).unwrap();
        app.session.take();
    });
    drop(view);
    let restored = cx.new(|cx| {
        Workbench::new(
            Launch {
                project: crate::workspace::Project::single(root.clone()),
                files: vec![],
                extensions: vec![],
                disable_extensions: true,
            },
            w,
            cx,
        )
    });
    restored.update(cx, |app, cx| {
        assert!(!app.trust.trusted && app.host.is_none() && app.active_terminal().is_none());
        assert_eq!(app.tabs[0].doc().unwrap().text.as_ref(), "work in progress");
        app.set_trust(true, w, cx);
        assert!(app.trust.trusted && app.host.is_none() && app.installed.is_empty());
        app.finish_session(true).unwrap();
    });
    println!("Restricted Mode, grant and revoke passed");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_by_default_and_persists_both_decisions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("installed/workspace.trust");
        assert_eq!(decision(&file)?, None);
        record(&file, false)?;
        assert_eq!(decision(&file)?, Some(false));
        record(&file, true)?;
        assert_eq!(decision(&file)?, Some(true));
        record(&file, false)?;
        assert_eq!(decision(&file)?, Some(false));
        fs::write(&file, b"trusted-v1\nextra")?;
        assert_eq!(decision(&file)?, Some(false));
        Ok(())
    }

    #[test]
    fn folders_of_extensions_come_and_go_without_a_question() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let here = workspace::canonicalize(dir.path())?;
        let other = here.join("other");
        fs::create_dir(&other)?;
        let far = provided::folder("memfs:/a").unwrap();
        let web = provided::folder("vscode-vfs://github/a/b").unwrap();
        let project = |paths: &[&PathBuf]| {
            let paths = paths.iter().map(|&path| path.clone());
            workspace::Project::open(paths.collect()).unwrap()
        };
        let one = project(&[&here]);
        for next in [project(&[&here, &far]), project(&[&far, &here])] {
            assert!(changes_vouched(&one, &next) && changes_vouched(&next, &one));
        }
        assert!(changes_vouched(
            &project(&[&here, &far]),
            &project(&[&far, &here])
        ));
        for next in [
            &[&here, &web][..],
            &[&here, &other],
            &[&other, &far],
            &[&far],
        ] {
            assert!(!changes_vouched(&one, &project(next)));
        }
        // The first folder decides for the window, so its order counts.
        let both = project(&[&here, &other, &far]);
        assert!(!changes_vouched(&both, &project(&[&other, &here, &far])));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_trust_does_not_follow_a_replacement_folder() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("project");
        fs::create_dir(&root)?;
        let key = marker(&root)?;
        assert_eq!(key, marker(&workspace::canonicalize(&root)?)?);
        fs::rename(&root, dir.path().join("old"))?;
        fs::create_dir(&root)?;
        assert_ne!(key, marker(&root)?);
        Ok(())
    }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    #[test]
    fn external_files_cannot_inherit_revoked_or_session_only_trust() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let marker = dir.path().join("trust");
        let mut state = State {
            marker: Some(marker.clone()),
            trusted: true,
            ..Default::default()
        };
        assert!(!state.can_receive_files()?);
        record(&marker, true)?;
        assert!(state.can_receive_files()?);
        record(&marker, false)?;
        assert!(!state.can_receive_files()?);
        state.trusted = false;
        assert!(state.can_receive_files()?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn aliases_share_an_identity_but_replaced_folders_do_not() -> Result<()> {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("project");
        let alias = dir.path().join("link");
        fs::create_dir(&root)?;
        symlink(&root, &alias)?;
        let key = marker(&root)?;
        assert_eq!(marker(&alias)?, key);
        fs::rename(&root, dir.path().join("old"))?;
        fs::create_dir(&root)?;
        assert_ne!(marker(&root)?, key);
        fs::write(root.join("trust"), GRANTED)?;
        let malicious = dir.path().join("from-repo");
        symlink(root.join("trust"), &malicious)?;
        assert!(decision(&malicious).is_err());
        Ok(())
    }
}
