//! Folder trust is stored beside the workspace's profile data, never in the
//! repository. Restoring text buffers is independent of starting extensions.
use super::*;
use anyhow::{Context as _, Result, ensure};
use parts::banner::Closed;
use std::{fs, io::Write};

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

/// What somebody has said about a folder that is not open here.
pub(super) fn trusts(root: &Path) -> Option<bool> {
    decision(&marker(root).ok()?).ok()?
}

/// The same answer as in a window with this folder.
pub(super) fn trust(root: &Path) -> Result<()> {
    record(&marker(root)?, true)
}

#[derive(Default)]
pub(super) struct State {
    pub trusted: bool,
    marker: Option<PathBuf>,
    pub prompting: bool,
    pub banner: Closed,
}

impl State {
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
    pub(super) fn can_receive_files(&self) -> Result<bool> {
        if !self.trusted {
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
        let marker = self.workspace.project.profile()?.with_extension("trust");
        ensure!(
            self.trust.marker.as_ref() == Some(&marker),
            "The workspace identity changed. Reopen it to review trust."
        );
        Ok(())
    }

    /// Give a saved copy of this workspace the decision made for these folders.
    pub(super) fn copy_trust(&self, project: &workspace::Project) -> Result<()> {
        let marker = self.trust.marker.as_deref().context("Unknown workspace")?;
        if decision(marker)? == Some(true) {
            record(&project.profile()?.with_extension("trust"), true)?;
        }
        Ok(())
    }

    pub(super) fn move_trust(&mut self, profile: &Path) {
        // A trusted window requires a new affirmative decision in the folder
        // dialog. It applies only to this session. Restricted windows stay so.
        self.trust.mark(profile.with_extension("trust"));
    }

    // Only the dedicated smoke executable invocation creates disposable test
    // projects. Building with the feature alone grants no privileges.
    pub(super) fn init_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let result = self
            .workspace
            .project
            .profile()
            .map(|p| p.with_extension("trust"))
            .and_then(|path| {
                self.trust.mark(path.clone());
                decision(&path)
            });
        let question = windows::preferences(cx)[QUESTION].clone();
        match result {
            Ok(Some(trusted)) => {
                self.trust.trusted = trusted;
                if !trusted && question == "always" && self.workspace.project.window.is_none() {
                    cx.defer_here(w, |app, w, cx| app.manage_trust(w, cx));
                }
            }
            // There is no code to distrust.
            Ok(None) if self.workspace.project.window.is_some() => {
                self.trust.trusted =
                    windows::preferences(cx)["security.workspace.trust.emptyWindow"] != false;
            }
            #[cfg(feature = "smoke")]
            Ok(None)
                if std::env::args_os()
                    .nth(1)
                    .is_some_and(|arg| arg == "--smoke-test") =>
            {
                self.trust.trusted = true;
            }
            Ok(None) if question == "never" => {}
            Ok(None) => cx.defer_here(w, |app, w, cx| app.manage_trust(w, cx)),
            Err(err) => self.message(
                "warn",
                format!("Restricted Mode. Cannot read workspace trust. {err:#}"),
                cx,
            ),
        }
    }

    pub(super) fn require_trust(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.trust.trusted {
            self.message(
                "info",
                "Restricted Mode. Use Manage Workspace Trust to enable this action.",
                cx,
            );
            return false;
        }
        if self
            .workspace
            .project
            .profile()
            .map(|p| p.with_extension("trust"))
            .ok()
            .as_ref()
            != self.trust.marker.as_ref()
        {
            self.message(
                "warn",
                "This folder changed. Reopen it to review workspace trust.",
                cx,
            );
            return false;
        }
        true
    }

    pub(super) fn manage_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.trust.prompting || self.folder_changes.pending {
            return;
        }
        let trusted = self.trust.trusted;
        let (question, details, buttons) = if trusted {
            (
                "Switch to Restricted Mode?",
                "This closes the extension host, its panels and extension terminals in this window. Text editors stay open. Reopen other windows for this folder to apply the change there.",
                ["Keep Trusted", "Use Restricted Mode"],
            )
        } else {
            (
                "Do you trust the authors of this workspace?",
                "Trust allows extensions, tasks, debugging, Git and workspace settings. Extensions can run code as your user. Choose Restricted Mode to browse and edit files without running workspace code.",
                ["Restricted Mode", "Trust Workspace"],
            )
        };
        let folder = self.workspace.project.description();
        let detail =
            format!("{folder}\n\n{details}\n\nChange this later with Manage Workspace Trust.");
        let prompt = w.ask(PromptLevel::Warning, question, Some(&detail), &buttons, cx);
        self.trust.prompting = true;
        cx.spawn_in(w, async move |this, cx| {
            let choice = prompt.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.trust.prompting = false;
                let Ok(index) = choice else { return };
                if app.trust.trusted == trusted && (!trusted || index == 1) {
                    app.set_trust(!trusted && index == 1, w, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn set_trust(&mut self, trusted: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.trust.trusted && !trusted {
            if !self.can_restart_host(cx) {
                return;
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
                return;
            }
        }
        let result = self
            .workspace
            .project
            .profile()
            .map(|p| p.with_extension("trust"))
            .and_then(|path| {
                ensure!(
                    self.trust.marker.as_ref() == Some(&path),
                    "The folder identity changed. Reopen it first."
                );
                record(&path, trusted)
            });
        if let Err(err) = result {
            self.message(
                "error",
                format!("Could not save workspace trust. {err:#}"),
                cx,
            );
            return;
        }
        if self.trust.trusted == trusted {
            return;
        }
        self.trust.trusted = trusted;
        self.trust.banner.now = false;
        self.leave_banner(w, cx);
        self.refresh_recommendations(cx);
        self.reload_settings(cx);
        if trusted {
            self.refresh_git(cx);
            if !self.disable_extensions
                && (!self.installed.is_empty()
                    || !self.extension_paths.is_empty()
                    || self.has_script_tabs())
            {
                self.start_host(w, cx);
            }
            self.start_host_soon(w, cx);
        } else {
            self.git_task = None;
            self.git_diff = None;
            self.git_merges.retain(|_, merge| merge.is_local());
            self.git = Default::default();
            self.close_history(w, cx);
            self.host_task = None;
            self.clear_host(w, cx);
        }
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
                && app.host.is_none()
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
        assert!(app.host.is_none());
        assert!(app.settings.workspace.get("files.autoSave").is_none());
        assert!(!app.has_script_tabs());
        app.set_trust(true, w, cx);
        assert_eq!(decision(&key).unwrap(), Some(true));
        assert!(app.host.is_some());
        assert!(app.settings.workspace.get("files.autoSave").is_some());
        app.set_trust(false, w, cx);
        assert_eq!(decision(&key).unwrap(), Some(false));
        assert!(app.host.is_none() && app.tabs.len() == 1 && app.git_task.is_none());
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
