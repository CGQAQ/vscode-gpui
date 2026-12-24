//! Git as the user would run it in a terminal: with their hooks, filters,
//! signing tools and credentials. Only for what somebody asked for.
use super::*;
use std::{
    ffi::OsStr,
    io::{Seek, Write},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// These would send a command to another repository than the one on screen.
const REDIRECTS: [&str; 12] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// Windows allows 32,767 characters for a whole command.
const MOST: usize = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Reason {
    Authentication,
    BadName,
    Conflict,
    DirtyWorktree,
    EmptyMessage,
    /// A worktree has files that would be lost.
    HasChanges,
    /// Another worktree has this branch.
    InWorktree,
    LeaseRejected,
    Locked,
    NameTaken,
    NoName,
    NoUpstream,
    NotMerged,
    PickConflict,
    PickEmpty,
    PushRejected,
    StashConflict,
    /// Somebody did not want to wait for it.
    Stopped,
    TagClash,
    Unborn,
    Other,
}

/// Why Git did not do it, and what it wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Failure {
    pub reason: Reason,
    pub stdout: String,
    pub stderr: String,
}

pub(super) type Done<T = ()> = std::result::Result<T, Failure>;

fn reason(stderr: &str) -> Reason {
    let has = |text: &str| stderr.contains(text);
    if has("Another git process seems to be running in this repository")
        || has("If no other git process is currently running")
    {
        Reason::Locked
    } else if stderr.to_lowercase().contains("authentication failed") {
        Reason::Authentication
    } else if has("commit your changes or stash them") {
        Reason::DirtyWorktree
    } else if has("You are on a branch yet to be born") {
        Reason::Unborn
    } else if has("Aborting commit due to empty commit message") {
        Reason::EmptyMessage
    } else {
        Reason::Other
    }
}

impl Failure {
    pub(super) fn new(stdout: String, stderr: String) -> Self {
        Self {
            reason: reason(&stderr),
            stdout,
            stderr,
        }
    }

    pub(super) fn because(mut self, reason: Reason) -> Self {
        self.reason = reason;
        self
    }

    pub fn level(&self) -> &'static str {
        match self.reason {
            Reason::Conflict | Reason::PickConflict | Reason::StashConflict => "warn",
            Reason::EmptyMessage | Reason::PickEmpty => "info",
            _ => "error",
        }
    }

    pub fn text(&self) -> String {
        let text = match self.reason {
            Reason::DirtyWorktree => "Please clean your repository working tree before checkout.",
            Reason::PushRejected => {
                "Can't push refs to remote. Try running \"Pull\" first to integrate your changes."
            }
            Reason::LeaseRejected => {
                "Can't force push refs to remote. The tip of the remote-tracking branch has been updated since the last checkout. Try running \"Pull\" first to pull the latest changes from the remote branch first."
            }
            Reason::BadName => "Invalid branch name",
            Reason::PickEmpty => "The changes are already present in the current branch.",
            Reason::PickConflict => {
                "There were merge conflicts while cherry picking the changes. Resolve the conflicts before committing them."
            }
            Reason::StashConflict => {
                "There are merge conflicts while applying the stash. Please resolve them before committing your changes."
            }
            Reason::Conflict => {
                "There are merge conflicts. Please resolve them before committing your changes."
            }
            Reason::Authentication => {
                let (_, rest) = (self.stderr)
                    .split_once("Authentication failed for '")
                    .unwrap_or_default();
                return match rest.split_once('\'') {
                    Some((remote, _)) => {
                        format!("Failed to authenticate to git remote:\n\n{remote}")
                    }
                    None => "Failed to authenticate to git remote.".into(),
                };
            }
            Reason::NoName => {
                "Make sure you configure your \"user.name\" and \"user.email\" in git."
            }
            Reason::EmptyMessage => "Commit operation was cancelled due to empty commit message.",
            _ => return self.hint(),
        };
        text.into()
    }

    /// The line that tells most about it.
    fn hint(&self) -> String {
        let all = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let mut lines = all
            .lines()
            .map(|line| line.strip_prefix("error: ").unwrap_or(line).trim_end())
            .filter(|line| !line.is_empty() && !line.starts_with("> husky"));
        let line = if self.stdout.is_empty() {
            lines.next()
        } else {
            lines.next_back()
        };
        line.map_or_else(|| "Git error".into(), |line| format!("Git: {line}"))
    }
}

/// What `git commit` does besides writing down what is staged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct CommitOptions {
    pub amend: bool,
    pub empty: bool,
    pub no_verify: bool,
    pub sign: bool,
    pub sign_off: bool,
    /// Git may not guess a name and an address.
    pub own_name: bool,
    /// Git starts its editor for the message.
    pub editor: bool,
    /// The editor shows the changes below the message.
    pub verbose: bool,
}

/// The last commit.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Last {
    pub parents: usize,
    pub message: String,
}

pub(in crate::workbench) struct Tool {
    top: PathBuf,
    /// The open folder, seen from the top.
    scope: PathBuf,
    /// Lets Git ask in the window.
    env: Vec<(&'static str, String)>,
    journal: Option<Arc<journal::Journal>>,
    stop: Option<Arc<AtomicBool>>,
}

impl Tool {
    pub fn new(root: &Path) -> Done<Self> {
        let found = || {
            let root = crate::workspace::canonicalize(root)?;
            let top = Repository::worktree(&root).context("No Git repository found.")?;
            ensure!(
                !fs::symlink_metadata(top.join(".git"))?.is_symlink(),
                "Unsafe Git directory"
            );
            let scope = root.strip_prefix(top)?.to_owned();
            anyhow::Ok(Self {
                scope,
                ..Self::outside(top)
            })
        };
        found().map_err(|error| Failure::new(String::new(), format!("{error:#}")))
    }

    /// For what needs no repository yet.
    pub fn outside(folder: &Path) -> Self {
        Self {
            top: folder.to_owned(),
            scope: PathBuf::new(),
            env: vec![],
            journal: None,
            stop: None,
        }
    }

    /// Git can ask for a message or a password with this environment.
    pub fn asking(self, env: Vec<(&'static str, String)>) -> Self {
        Self { env, ..self }
    }

    /// Write down what it does.
    pub fn noting(self, journal: Arc<journal::Journal>) -> Self {
        let journal = Some(journal);
        Self { journal, ..self }
    }

    /// Git ends as soon as somebody wants it to.
    pub fn stopping(self, stop: Option<Arc<AtomicBool>>) -> Self {
        Self { stop, ..self }
    }

    /// The same for another worktree. Nobody can stop it halfway.
    pub(super) fn elsewhere(&self, root: &Path) -> Done<Self> {
        let (env, journal) = (self.env.clone(), self.journal.clone());
        Ok(Self {
            env,
            journal,
            ..Self::new(root)?
        })
    }

    /// The folder that the repository is in.
    pub fn top(&self) -> &Path {
        &self.top
    }

    pub(super) fn command(&self) -> Command {
        let mut git = program::git();
        for name in REDIRECTS {
            git.env_remove(name);
        }
        only_for_tests(&mut git, &self.top);
        git.current_dir(&self.top)
            .stdin(Stdio::null())
            .env("LANGUAGE", "en")
            .env("LC_ALL", "en_US.UTF-8")
            .env("LANG", "en_US.UTF-8")
            .env("GIT_PAGER", "cat")
            // Nobody could answer in a terminal.
            .env("GIT_TERMINAL_PROMPT", "0")
            .envs(self.env.iter().map(|(name, value)| (name, value)));
        git
    }

    fn once(&self, args: &[&OsStr], input: Option<&[u8]>, editor: bool) -> Done<Vec<u8>> {
        let start = Instant::now();
        let run = || {
            let mut git = self.command();
            git.args(args);
            if editor {
                git.env("GIT_EDITOR", "true");
            }
            if let Some(input) = input {
                // Not an argument, which other processes could read.
                let mut file = tempfile::tempfile()?;
                file.write_all(input)?;
                file.rewind()?;
                git.stdin(file);
            }
            match &self.stop {
                Some(stop) => process::output(git, stop),
                None => git.output().map(Some),
            }
        };
        let output = run().map_err(|error| {
            Failure::new(String::new(), format!("Could not start Git. {error}"))
        })?;
        let Some(output) = output else {
            return Err(Failure::new(String::new(), String::new()).because(Reason::Stopped));
        };
        if let Some(journal) = &self.journal {
            journal.add(args, start.elapsed(), &output);
        }
        if output.status.success() {
            return Ok(output.stdout);
        }
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        Err(Failure::new(text(output.stdout), text(output.stderr)))
    }

    pub(super) fn bytes(
        &self,
        args: &[&OsStr],
        input: Option<&[u8]>,
        editor: bool,
    ) -> Done<Vec<u8>> {
        for attempt in 1..=10u64 {
            match self.once(args, input, editor) {
                // Another Git, maybe in a terminal, is about to finish.
                Err(error) if error.reason == Reason::Locked => {
                    std::thread::sleep(Duration::from_millis(attempt * attempt * 50));
                }
                done => return done,
            }
        }
        self.once(args, input, editor)
    }

    pub(super) fn run(&self, args: &[&str]) -> Done<String> {
        let args: Vec<_> = args.iter().map(OsStr::new).collect();
        let bytes = self.bytes(&args, None, false)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The names of files as Git writes them.
    fn names(&self, paths: &[PathBuf]) -> Vec<OsString> {
        let names = paths.iter().filter_map(|path| {
            let path = path.strip_prefix(&self.top).ok()?;
            let path = file_path(path.as_os_str().as_encoded_bytes()).ok()?;
            #[cfg(windows)]
            let path = path.to_str()?.replace('\\', "/");
            Some(path.into())
        });
        names.collect()
    }

    fn each(&self, args: &[&str], paths: &[PathBuf]) -> Done {
        let names = self.names(paths);
        let mut rest = names.as_slice();
        while !rest.is_empty() {
            let mut length = 0;
            let fits = |name: &&OsString| {
                length += name.len() + 1;
                length <= MOST
            };
            let count = rest.iter().take_while(fits).count().max(1);
            let mut all = vec![OsStr::new("--literal-pathspecs")];
            all.extend(args.iter().map(OsStr::new));
            all.push(OsStr::new("--"));
            all.extend(rest[..count].iter().map(OsString::as_os_str));
            self.bytes(&all, None, false)?;
            rest = &rest[count..];
        }
        Ok(())
    }

    fn everything(&self, args: &[&str]) -> Done {
        let mut all = vec![OsStr::new("--literal-pathspecs")];
        all.extend(args.iter().map(OsStr::new));
        all.push(OsStr::new("--"));
        all.push(if self.scope.as_os_str().is_empty() {
            OsStr::new(".")
        } else {
            self.scope.as_os_str()
        });
        self.bytes(&all, None, false).map(|_| ())
    }

    pub fn add(&self, paths: &[PathBuf], tracked: bool) -> Done {
        self.each(&["add", if tracked { "-u" } else { "-A" }], paths)
    }

    pub fn add_all(&self, tracked: bool) -> Done {
        self.everything(&["add", if tracked { "-u" } else { "-A" }])
    }

    pub fn remove(&self, paths: &[PathBuf]) -> Done {
        self.each(&["rm", "-q"], paths)
    }

    /// Leave files out of the next commit, whatever is on the disk.
    pub fn forget(&self, paths: &[PathBuf]) -> Done {
        self.each(&["rm", "-q", "--cached", "-f", "--ignore-unmatch"], paths)
    }

    /// Give a file another name, in the next commit as well.
    pub fn rename(&self, from: &Path, to: &Path) -> Done {
        let names = self.names(&[from.to_owned(), to.to_owned()]);
        let [from, to] = names.as_slice() else {
            let text = "The new name has to be inside the repository.".into();
            return Err(Failure::new(String::new(), text));
        };
        let args = [OsStr::new("mv"), OsStr::new("--"), from, to];
        self.bytes(&args, None, false).map(|_| ())
    }

    /// All that the next commit contains, also what no list shows.
    pub fn staged_paths(&self) -> Done<Vec<PathBuf>> {
        let args = [
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=none",
            "--",
        ];
        let names = self.bytes(&args.map(OsStr::new), None, false)?;
        let paths = names.split(|&byte| byte == 0).filter(|p| !p.is_empty());
        Ok(paths
            .filter_map(|path| Some(self.top.join(file_path(path).ok()?)))
            .collect())
    }

    fn has_head(&self) -> bool {
        self.run(&["rev-parse", "-q", "--verify", "HEAD"]).is_ok()
    }

    /// Take these files, or all of them, out of the next commit.
    pub fn unstage(&self, paths: Option<&[PathBuf]>) -> Done {
        let args: &[&str] = if self.has_head() {
            &["reset", "-q", "HEAD"]
        } else {
            // Before the first commit there is nothing to go back to.
            &["rm", "-q", "--cached", "-r", "-f", "--ignore-unmatch"]
        };
        let done = match paths {
            Some(paths) => self.each(args, paths),
            None => self.everything(args),
        };
        match done {
            // It works, although it does not say so.
            Err(error) if error.stdout.contains(": needs merge") => Ok(()),
            done => done,
        }
    }

    /// Bring files back as they are staged.
    pub fn restore(&self, paths: &[PathBuf]) -> Done {
        match self.each(&["checkout", "-q"], paths) {
            Err(error) if error.reason == Reason::Unborn => Ok(()),
            done => done,
        }
    }

    pub fn delete_untracked(&self, paths: &[PathBuf]) -> Done {
        self.each(&["clean", "-f", "-q"], paths)
    }

    /// Say what is wrong if it is only the name of the user.
    pub(super) fn explain(&self, error: Failure) -> Failure {
        let known = error.reason != Reason::Other
            || error.stderr.contains("because you have unmerged files");
        let has = |key| self.run(&["config", "--get-all", key]).is_ok();
        if known || (has("user.name") && has("user.email")) {
            return error;
        }
        error.because(Reason::NoName)
    }

    pub fn commit(&self, message: Option<&str>, options: &CommitOptions) -> Done {
        let mut args = vec![];
        if options.own_name {
            args.extend(["-c", "user.useConfigOnly=true"]);
        }
        args.extend(["commit", "--quiet"]);
        if !options.editor {
            args.push("--allow-empty-message");
            if message.is_some() || !options.amend {
                args.extend(["--file", "-"]);
            } else {
                args.push("--no-edit");
            }
        }
        for (wanted, arg) in [
            (options.amend, "--amend"),
            (options.sign_off, "--signoff"),
            (options.sign, "-S"),
            (options.empty, "--allow-empty"),
            (options.no_verify, "--no-verify"),
            (options.verbose, "--verbose"),
        ] {
            if wanted {
                args.push(arg);
            }
        }
        let args: Vec<_> = args.iter().map(OsStr::new).collect();
        let input = message.unwrap_or_default().as_bytes();
        let done = self.bytes(&args, Some(input), false);
        done.map(|_| ()).map_err(|error| self.explain(error))
    }

    pub fn continue_rebase(&self) -> Done {
        let args = ["rebase", "--continue"].map(OsStr::new);
        let done = self.bytes(&args, None, true);
        done.map(|_| ()).map_err(|error| self.explain(error))
    }

    /// Nothing before the first commit.
    pub fn last_commit(&self) -> Done<Option<Last>> {
        if !self.has_head() {
            return Ok(None);
        }
        let text = self.run(&["log", "-1", "--format=%P%n%B", "HEAD"])?;
        let (parents, message) = text.split_once('\n').unwrap_or_default();
        Ok(Some(Last {
            parents: parents.split_whitespace().count(),
            message: message.trim_end_matches('\n').into(),
        }))
    }

    /// Take the last commit back. Its changes stay staged, except those of
    /// the very first one.
    pub fn undo_commit(&self, last: &Last) -> Done {
        if last.parents > 0 {
            return self.run(&["reset", "--soft", "HEAD~"]).map(|_| ());
        }
        self.run(&["update-ref", "-d", "HEAD"])?;
        self.unstage(None)
    }

    /// Stage a text that is not the one on the disk.
    pub fn stage_bytes(&self, path: &Path, bytes: &[u8]) -> Done {
        let Some(name) = self.names(&[path.to_owned()]).pop() else {
            let text = "The file is not in this repository.".into();
            return Err(Failure::new(String::new(), text));
        };
        let args = ["hash-object", "--stdin", "-w", "--path"].map(OsStr::new);
        let mut args = Vec::from(args);
        args.push(&name);
        let hash = self.bytes(&args, Some(bytes), false)?;
        let hash = String::from_utf8_lossy(&hash).trim().to_owned();
        let args = ["--literal-pathspecs", "ls-tree", "HEAD", "--"].map(OsStr::new);
        let mut args = Vec::from(args);
        args.push(&name);
        let known = self.bytes(&args, None, false).unwrap_or_default();
        let known = String::from_utf8_lossy(&known);
        let mode = known.split(' ').next().filter(|mode| !mode.is_empty());
        let args = ["update-index", "--add", "--cacheinfo"].map(OsStr::new);
        let mut args = Vec::from(args);
        let mode = mode.unwrap_or("100644");
        args.extend([OsStr::new(mode), OsStr::new(&hash), &name]);
        self.bytes(&args, None, false).map(|_| ())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use fixture::run;

    pub(in super::super) fn repo() -> (tempfile::TempDir, PathBuf, Tool) {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        let root = root.join("repo");
        fs::create_dir(&root).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
        ] {
            run(&root, &["config", key, value]);
        }
        let tool = Tool::new(&root).unwrap();
        (dir, root, tool)
    }

    fn states(root: &Path) -> Vec<(String, String, bool)> {
        let changes = Repository::load(root).changes.into_iter();
        let state = |change: Change| {
            let name = change.path.strip_prefix(root).unwrap();
            let name = name.to_string_lossy().replace('\\', "/");
            (name, change.status, change.staged)
        };
        changes.map(state).collect()
    }

    fn state(name: &str, status: &str, staged: bool) -> (String, String, bool) {
        (name.into(), status.into(), staged)
    }

    fn options() -> CommitOptions {
        CommitOptions {
            own_name: true,
            ..Default::default()
        }
    }

    #[test]
    fn failures_say_what_visual_studio_code_says() {
        let failure = |stdout: &str, stderr: &str| Failure::new(stdout.into(), stderr.into());
        let hint = |stdout, stderr| failure(stdout, stderr).text();
        assert_eq!(hint("", "error: one\nhint: two\n"), "Git: one");
        assert_eq!(hint("out", "error: one\nfatal: two\n"), "Git: fatal: two");
        assert_eq!(hint("first\nlast\n", ""), "Git: last");
        assert_eq!(hint("", ""), "Git error");
        let text = "fatal: Authentication failed for 'https://example.invalid/a.git/'";
        assert_eq!(
            hint("", text),
            "Failed to authenticate to git remote:\n\nhttps://example.invalid/a.git/"
        );
        let locked = "Another git process seems to be running in this repository, e.g.";
        assert_eq!(failure("", locked).reason, Reason::Locked);
        let text = "Aborting commit due to empty commit message.";
        assert_eq!(failure("", text).level(), "info");
    }

    #[test]
    fn stages_and_unstages_before_and_after_the_first_commit() {
        let (_dir, root, git) = repo();
        fs::create_dir(root.join("sub")).unwrap();
        // Git must not read this name as a pattern.
        for name in ["[a].txt", "a.txt", "sub/b.txt"] {
            fs::write(root.join(name), "one\n").unwrap();
        }
        git.add(&[root.join("[a].txt")], false).unwrap();
        assert_eq!(states(&root)[0], state("[a].txt", "A", true));
        assert_eq!(states(&root).len(), 3);
        fs::write(root.join("[a].txt"), "two\n").unwrap();
        git.unstage(None).unwrap();
        assert!(states(&root).iter().all(|(_, status, _)| status == "U"));
        // An open folder below the top only gets its own files.
        let inner = Tool::new(&root.join("sub")).unwrap();
        inner.add_all(false).unwrap();
        assert_eq!(states(&root)[0], state("sub/b.txt", "A", true));
        assert_eq!(states(&root).iter().filter(|row| row.2).count(), 1);
        git.add_all(false).unwrap();
        git.commit(Some("First"), &options()).unwrap();
        assert!(states(&root).is_empty());

        fs::write(root.join("a.txt"), "two\n").unwrap();
        fs::write(root.join("new.txt"), "new\n").unwrap();
        git.add_all(true).unwrap();
        assert_eq!(
            states(&root),
            [state("a.txt", "M", true), state("new.txt", "U", false)]
        );
        git.unstage(Some(&[root.join("a.txt")])).unwrap();
        assert_eq!(states(&root)[0], state("a.txt", "M", false));
        git.restore(&[root.join("a.txt")]).unwrap();
        git.delete_untracked(&[root.join("new.txt")]).unwrap();
        assert!(states(&root).is_empty());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "one\n");
    }

    #[test]
    fn many_files_need_more_than_one_command() {
        let (_dir, root, git) = repo();
        let name = "n".repeat(150);
        let paths: Vec<_> = (0..450)
            .map(|ix| root.join(format!("{name}{ix}")))
            .collect();
        for path in &paths {
            fs::write(path, "").unwrap();
        }
        git.add(&paths, false).unwrap();
        let states = states(&root);
        assert_eq!(states.iter().filter(|row| row.2).count(), 450);
    }

    #[test]
    fn commits_with_each_option_and_undoes_them() {
        let (_dir, root, git) = repo();
        assert_eq!(git.last_commit().unwrap(), None);
        fs::write(root.join("a.txt"), "one\n").unwrap();
        git.add_all(false).unwrap();
        // Lines that look like comments or arguments belong to the message.
        git.commit(Some("--amend\n\n# Body\n"), &options()).unwrap();
        let last = git.last_commit().unwrap().unwrap();
        assert_eq!(
            (last.parents, last.message.as_str()),
            (0, "--amend\n\n# Body")
        );

        let empty = CommitOptions {
            empty: true,
            sign_off: true,
            ..options()
        };
        git.commit(Some("Empty"), &empty).unwrap();
        let last = git.last_commit().unwrap().unwrap();
        assert_eq!(last.parents, 1);
        let signed = "Empty\n\nSigned-off-by: Test <test@example.invalid>";
        assert_eq!(last.message, signed);
        let amend = CommitOptions {
            amend: true,
            empty: true,
            ..options()
        };
        git.commit(None, &amend).unwrap();
        assert_eq!(git.last_commit().unwrap().unwrap().message, signed);
        git.commit(Some("Other"), &amend).unwrap();
        assert_eq!(run(&root, &["rev-list", "--count", "HEAD"]), "2");

        let last = git.last_commit().unwrap().unwrap();
        git.undo_commit(&last).unwrap();
        let last = git.last_commit().unwrap().unwrap();
        assert_eq!(last.message, "--amend\n\n# Body");
        git.undo_commit(&last).unwrap();
        assert_eq!(git.last_commit().unwrap(), None);
        assert_eq!(states(&root), [state("a.txt", "U", false)]);
    }

    #[test]
    fn hooks_run_unless_someone_skips_them() {
        let (_dir, root, git) = repo();
        let hook = root.join(".git/hooks/pre-commit");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, "#!/bin/sh\necho 'Not today' >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(root.join("a.txt"), "one\n").unwrap();
        git.add_all(false).unwrap();
        let error = git.commit(Some("One"), &options()).unwrap_err();
        assert_eq!(error.text(), "Git: Not today");
        let skip = CommitOptions {
            no_verify: true,
            ..options()
        };
        git.commit(Some("One"), &skip).unwrap();
        assert_eq!(git.last_commit().unwrap().unwrap().message, "One");
    }

    #[test]
    fn a_commit_needs_a_name() {
        let (_dir, root, git) = repo();
        run(&root, &["config", "--unset", "user.name"]);
        let error = git.commit(
            Some("One"),
            &CommitOptions {
                empty: true,
                ..options()
            },
        );
        assert_eq!(error.unwrap_err().reason, Reason::NoName);
    }

    #[test]
    fn a_text_is_staged_without_the_file() {
        let (_dir, root, git) = repo();
        let path = root.join("a.txt");
        fs::write(&path, "disk\n").unwrap();
        git.stage_bytes(&path, b"other\n").unwrap();
        assert_eq!(run(&root, &["show", ":a.txt"]), "other");
        assert_eq!(fs::read_to_string(&path).unwrap(), "disk\n");
        let outside = root.with_file_name("b.txt");
        assert!(git.stage_bytes(&outside, b"").is_err());
    }
}
