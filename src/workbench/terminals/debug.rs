//! Private debug terminals share the native PTY and task review UI, but they
//! have no extension terminal ID or data stream. Approval is single-use.
use super::{file_commands::external, *};
use crate::host::{tasks::Review, terminals::DebugRequest};
use std::fs;

#[derive(PartialEq, Eq)]
struct Identity {
    path: PathBuf,
    #[cfg(unix)]
    inode: (u64, u64),
    #[cfg(unix)]
    changed: Option<(i64, i64)>,
    #[cfg(windows)]
    created: u64,
    executable: Option<(u64, std::time::SystemTime)>,
}

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    path.is_absolute()
}

impl Identity {
    fn read(path: &Path, executable: bool) -> Option<Self> {
        if !local(path) {
            return None;
        }
        let path = workspace::canonicalize(path).ok()?;
        if !local(&path) || path.to_str().is_none() {
            return None;
        }
        let meta = fs::metadata(&path).ok()?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        let executable = if executable {
            if !meta.is_file() {
                return None;
            }
            #[cfg(unix)]
            if meta.mode() & 0o111 == 0 {
                return None;
            }
            #[cfg(windows)]
            if !path.extension()?.eq_ignore_ascii_case("exe")
                || path.file_name()?.eq_ignore_ascii_case("cmd.exe")
            {
                return None;
            }
            Some((meta.len(), meta.modified().ok()?))
        } else if meta.is_dir() {
            None
        } else {
            return None;
        };
        Some(Self {
            path,
            executable,
            #[cfg(unix)]
            inode: (meta.dev(), meta.ino()),
            #[cfg(unix)]
            changed: executable.map(|_| (meta.ctime(), meta.ctime_nsec())),
            #[cfg(windows)]
            created: meta.creation_time(),
        })
    }
}

fn program(config: &DebugRequest, cwd: &Path) -> Option<(PathBuf, Identity)> {
    let requested = Path::new(config.args.first()?);
    fn candidate(path: PathBuf) -> Option<(PathBuf, Identity)> {
        #[cfg(windows)]
        let path = if path.extension().is_none() {
            path.with_extension("exe")
        } else {
            path
        };
        #[cfg(windows)]
        if !path.extension()?.eq_ignore_ascii_case("exe") {
            return None;
        }
        path.to_str()?;
        Some((path.clone(), Identity::read(&path, true)?))
    }
    if requested.is_absolute() {
        return candidate(requested.to_owned());
    }
    if requested.parent()?.as_os_str() != "" {
        return candidate(cwd.join(requested));
    }
    let search = match config.env.iter().find(|(key, _)| {
        if cfg!(windows) {
            key.eq_ignore_ascii_case("PATH")
        } else {
            *key == "PATH"
        }
    }) {
        Some((_, path)) => std::ffi::OsString::from(path.as_ref()?),
        None => crate::shell_env::var("PATH")?,
    };
    std::env::split_paths(&search).find_map(|dir| candidate(cwd.join(dir).join(requested)))
}

/// What no program can start with.
pub(super) fn sound(config: &DebugRequest, windows: bool) -> bool {
    let mut names = std::collections::BTreeSet::new();
    let is_new = |name: &String| !windows || names.insert(name.to_uppercase());
    !config.args.is_empty()
        && config.args.len() <= 512
        && !config.args[0].is_empty()
        && !config.args.iter().any(|arg| arg.contains('\0'))
        && config.env.len() <= 256
        && config.env.iter().all(|(name, value)| {
            !name.is_empty()
                && !name.contains(['\0', '='])
                && !value.as_ref().is_some_and(|value| value.contains('\0'))
        })
        && config.env.keys().all(is_new)
}

/// The variables as the review lists them.
pub(super) fn listed(env: &BTreeMap<String, Option<String>>) -> impl Iterator<Item = String> {
    env.iter().map(|(key, value)| match value {
        Some(value) => format!("Set  {key:?} = {value:?}"),
        None => format!("Remove  {key:?}"),
    })
}

/// The name of its terminal.
pub(super) fn title(config: &DebugRequest) -> String {
    match config.title.trim() {
        "" => "Debug".into(),
        _ => format!("Debug · {:?}", config.title),
    }
}

pub(super) struct Reservation {
    config: DebugRequest,
    project: workspace::Project,
    directory: Identity,
    program: PathBuf,
    target: Identity,
    approved: bool,
}

impl Reservation {
    fn prepare(config: DebugRequest, project: &workspace::Project) -> Option<Self> {
        if !sound(&config, cfg!(windows)) {
            return None;
        }
        // portable-pty supplies SHELL on Unix even when the builder omits
        // it. Refuse an unrepresentable removal instead of changing its meaning.
        #[cfg(unix)]
        if matches!(config.env.get("SHELL"), Some(None)) {
            return None;
        }
        let directory = Identity::read(&config.cwd, false)?;
        if !project.is_empty() {
            project.folder(&directory.path)?;
        }
        let (program, target) = program(&config, &directory.path)?;
        Some(Self {
            config,
            directory,
            program,
            target,
            project: project.clone(),
            approved: false,
        })
    }

    fn review(&self) -> Box<Review> {
        let mut command = self.config.args.clone();
        command[0] = self.program.to_string_lossy().into_owned();
        let mut environment = Vec::new();
        if self.program != self.target.path {
            environment.push(format!("Resolved executable  {:?}", self.target.path));
        }
        environment.extend(listed(&self.config.env));
        Box::new(Review {
            debug_terminal: true,
            folder_token: None,
            run: None,
            input_command: false,
            step: 1,
            total: 1,
            more: false,
            name: match self.config.external {
                true => "External Terminal",
                false => "Integrated Terminal",
            }
            .into(),
            source: format!("{} · {}", self.config.adapter, self.config.session),
            command,
            definition: None,
            cwd: self.directory.path.to_string_lossy().into_owned(),
            environment,
        })
    }

    fn current(&self, project: &workspace::Project) -> bool {
        self.approved
            && &self.project == project
            && Identity::read(&self.config.cwd, false).as_ref() == Some(&self.directory)
            && program(&self.config, &self.directory.path)
                .is_some_and(|(path, identity)| path == self.program && identity == self.target)
    }
}

fn answer(reviews: &mut BTreeMap<u64, Reservation>, id: u64, approved: bool) -> bool {
    let Some(review) = reviews.get_mut(&id) else {
        return false;
    };
    if approved {
        review.approved = true;
    } else {
        reviews.remove(&id);
    }
    true
}

impl Terminals {
    pub(in crate::workbench) fn answer_debug(&mut self, id: u64, approved: bool) -> bool {
        self.debugged.answer(id, approved) || answer(&mut self.reviews, id, approved)
    }
}

impl Workbench {
    pub(in crate::workbench) fn review_debug_terminal(
        &mut self,
        id: u64,
        config: DebugRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.authority().is_some() || config.far {
            return self.review_debugged(id, config, w, cx);
        }
        if !self.require_trust(cx)
            || self.terminals.reviews.len() >= 32
            || self.terminals.reviews.contains_key(&id)
        {
            self.reply(id, false, Value::Null);
            return;
        }
        let Some(plan) = Reservation::prepare(config, &self.workspace.project) else {
            self.reply(id, false, Value::Null);
            self.message("warn", "Cannot review this debug terminal. Choose a local executable and a working directory inside a trusted workspace folder.", cx);
            return;
        };
        let review = plan.review();
        self.terminals.reviews.insert(id, plan);
        self.review_task(id, review, w, cx);
    }

    pub(in crate::workbench) fn start_debug_terminal(
        &mut self,
        request: u64,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.authority().is_some() {
            return self.start_debugged(request, id, w, cx);
        }
        let Some(plan) = self.terminals.reviews.remove(&id) else {
            self.reply(request, false, Value::Null);
            return;
        };
        if !self.require_trust(cx) || !plan.current(&self.workspace.project) {
            self.reply(request, false, Value::Null);
            self.message(
                "warn",
                "The debug terminal no longer matches the review. Start debugging again.",
                cx,
            );
            return;
        }
        if plan.config.external {
            let started = self.debug_outside(&plan, cx);
            self.reply(request, started, Value::Null);
            return;
        }
        let Ok(terminal) =
            Terminal::open_debug(&plan.directory.path, &plan.program, &plan.config, w, cx)
        else {
            self.reply(request, false, Value::Null);
            self.message("warn", "The debug terminal could not start.", cx);
            return;
        };
        let Some(pid) = terminal
            .read(cx)
            .pid()
            .filter(|pid| (1..=i32::MAX as u32).contains(pid))
        else {
            terminal.update(cx, |term, cx| term.stop_task(cx));
            self.reply(request, false, Value::Null);
            return;
        };
        self.configure_terminal(&terminal, cx);
        let key = Id::Debug(id);
        let name = title(&plan.config);
        let folder = plan
            .project
            .folder(&plan.directory.path)
            .map_or(&plan.directory.path, |folder| &folder.path)
            .clone();
        let _focus = self.track_terminal_focus(key, &terminal, w, cx);
        self.terminals.panes.insert(
            key,
            Pane {
                _focus,
                panel_only: true,
                face: label::Face::new(Some(name), Some("debug")),
                folder,
                choice: None,
                terminal,
                fixes: None,
                bell: None,
                task: None,
                added: Default::default(),
                told: Default::default(),
                hidden: None,
            },
        );
        self.terminals.layout.open(key, None);
        self.terminals.layout.selected = Some(key);
        self.show_bottom(Bottom::Terminal, w, cx);
        self.reply(request, true, json!(pid));
    }

    /// The debugger gets no process ID, as the terminal does not tell it.
    fn debug_outside(&mut self, plan: &Reservation, cx: &mut Context<Self>) -> bool {
        let shell = self.outside();
        let run = external::Run {
            program: &plan.program,
            args: &plan.config.args[1..],
            folder: &plan.directory.path,
            env: &plan.config.env,
        };
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            let started = shell.run(&run).is_ok();
            self.explorer.shown.push(plan.program.clone());
            return started;
        }
        match shell.run(&run) {
            Ok(command) => self.open_outside(&shell, command, cx),
            Err(error) => {
                let text = format!("Could not start {}. {error}", shell.program);
                self.message("error", text, cx);
                false
            }
        }
    }

    pub(in crate::workbench) fn close_debug_terminal(
        &mut self,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminals.debugged.forget(id) || self.terminals.reviews.remove(&id).is_some() {
            self.task_event(host::tasks::TaskEvent::InputDone { id, ok: true }, w, cx);
        }
        self.remove_terminal(Id::Debug(id), false, w, cx);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn setup() -> (tempfile::TempDir, workspace::Project, DebugRequest) {
        let temp = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(temp.path()).unwrap();
        let dir = root.join("workspace");
        fs::create_dir_all(dir.join("bin")).unwrap();
        let path = dir.join("bin").join("run me");
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let request = serde_json::from_value(json!({
            "args":["run me", "two words", "", "$HOME", "x\ny"],
            "cwd":dir, "adapter":"synthetic", "session":"test", "title":"Debug", "external":false,
            "env":{"PATH":"bin", "REMOVE":null,"SECRET":"fake-value"}
        }))
        .unwrap();
        (temp, workspace::Project::single(dir), request)
    }

    #[test]
    fn only_one_approved_review_can_match_the_checked_file_identities() {
        let (_temp, project, request) = setup();
        assert!(!format!("{request:?}").contains("fake-value"));
        let plan = Reservation::prepare(request, &project).unwrap();
        assert!(!plan.current(&project));
        let executable = plan.directory.path.join("bin/run me");
        let review = plan.review();
        assert_eq!(review.command[0], executable.to_str().unwrap());
        assert_eq!(review.command[2], "");
        assert!(
            review
                .environment
                .iter()
                .any(|s| s.contains("Remove") && s.contains("REMOVE"))
        );
        assert!(review.environment.iter().any(|s| s.contains("fake-value")));
        let mut reviews = BTreeMap::from([(7, plan)]);
        assert!(!answer(&mut reviews, 6, true));
        assert!(answer(&mut reviews, 7, true));
        let plan = reviews.remove(&7).unwrap();
        assert!(!answer(&mut reviews, 7, true));
        assert!(plan.current(&project));
        fs::rename(&executable, executable.with_extension("old")).unwrap();
        fs::copy(executable.with_extension("old"), &executable).unwrap();
        assert!(!plan.current(&project));
    }

    #[test]
    fn cwd_escape_symlink_retarget_and_folder_replacement_invalidate_approval() {
        let (_temp, project, mut request) = setup();
        let original = request.cwd.clone();
        let link = original.join("link");
        symlink(original.parent().unwrap(), &link).unwrap();
        request.cwd = link.clone();
        assert!(Reservation::prepare(request, &project).is_none());
        let (_temp, project, request) = setup();
        let mut plan = Reservation::prepare(request, &project).unwrap();
        plan.approved = true;
        let folder = plan.directory.path.clone();
        fs::rename(&folder, folder.with_extension("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        symlink(folder.with_extension("old").join("bin"), folder.join("bin")).unwrap();
        assert!(!plan.current(&project));
    }

    #[test]
    fn missing_or_removed_path_and_unsupported_environment_never_fall_back() {
        for (key, value) in [
            ("PATH", None),
            ("PATH", Some("missing".into())),
            ("SHELL", None),
        ] {
            let (_temp, project, mut request) = setup();
            request.env.insert(key.into(), value);
            assert!(Reservation::prepare(request, &project).is_none());
        }
    }
}
