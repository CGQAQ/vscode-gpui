use super::*;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Remote {
    name: String,
    branch: String,
    target: String,
    protocol: &'static str,
    local_identity: Option<PathBuf>,
    tracking: String,
    previous: Option<String>,
    same_transport: bool,
}

fn endpoint(target: &str) -> Result<(&'static str, Option<PathBuf>)> {
    ensure!(
        target.len() <= 1024 && !target.contains(char::is_control),
        "Invalid Git destination."
    );
    let local = Path::new(target);
    if local.is_absolute() {
        #[cfg(windows)]
        ensure!(
            matches!(local.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_))),
            "Use a local drive."
        );
        ensure!(
            !target.starts_with("//")
                && !target.starts_with("\\\\")
                && crate::workspace::canonicalize(local).is_ok_and(|p| p == local)
                && local.is_dir(),
            "Select a canonical local remote directory."
        );
        return Ok(("file", Some(crate::installed::for_workspace(local)?)));
    }
    let invalid = "Use one HTTPS or SSH remote without embedded credentials, or an absolute local repository path.";
    ensure!(
        target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._/:@+".contains(&b)),
        "{invalid}"
    );
    let (protocol, rest) = if let Some(rest) = target.strip_prefix("https://") {
        ("https", rest)
    } else if let Some(rest) = target.strip_prefix("ssh://git@") {
        ("ssh", rest)
    } else if let Some(rest) = target.strip_prefix("git@") {
        let (host, path) = rest.split_once(':').context(invalid)?;
        ensure!(
            safe_name(host) && !host.contains('/') && !path.starts_with('-'),
            "{invalid}"
        );
        ("ssh", rest)
    } else {
        bail!("{invalid}")
    };
    ensure!(!rest.contains('@') && !rest.starts_with('-'), "{invalid}");
    if !target.starts_with("git@") {
        let url = url::Url::parse(target).ok().context(invalid)?;
        ensure!(
            url.host_str().is_some()
                && url.path().len() > 1
                && url.as_str() == target
                && url.port() != Some(0),
            "{invalid}"
        );
    }
    Ok((protocol, None))
}

fn isolated(root: &Path) -> Command {
    let mut cmd = git(root);
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root)
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env_remove("SSH_ASKPASS")
        .env_remove("NETRC")
        .args([
            "-c",
            "credential.helper=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.sslVerify=true",
            "-c",
            "http.lowSpeedTime=20",
            "-c",
            "http.lowSpeedLimit=1",
            "-c",
            "transfer.fsckObjects=true",
        ]);
    cmd
}

fn transfer_status(command: &mut Command, push: bool) -> Result<()> {
    // Never interpolate Git diagnostics. Transport failures can contain
    // server-provided text, paths, auth challenges or remote URLs.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = command.spawn().context("Could not start Git transfer.")?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(120) {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "{}",
                if push {
                    "Push failed. Check access and fetch the remote branch before trying again."
                } else {
                    "Fetch failed. Check the remote branch, transport and permissions."
                }
            );
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    #[cfg(unix)]
    // SAFETY: the child owns this new process group and has not been reaped.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    bail!("Git transfer timed out. Verify the remote state before retrying.")
}

impl Remote {
    pub(super) fn resolve(root: &Path, current: &str, action: Action) -> Result<Self> {
        let push = action == Action::Push;
        let bytes = output(git(root).args(["config", "--null", "--list"]), 1024 * 1024)?;
        let read = |key: &str| -> Result<Option<String>> {
            let mut found = bytes
                .split(|b| *b == 0)
                .filter_map(|row| row.strip_prefix(key.as_bytes())?.strip_prefix(b"\n"));
            let Some(value) = found.next() else {
                return Ok(None);
            };
            ensure!(
                found.next().is_none(),
                "Ambiguous remote settings. Use a single upstream branch."
            );
            Ok(Some(std::str::from_utf8(value)?.to_owned()))
        };
        if action == Action::Pull {
            ensure!(
                read(&format!("branch.{current}.mergeoptions"))?.is_none(),
                "Use Git directly for custom branch merge options."
            );
        }
        let mut name =
            read(&format!("branch.{current}.remote"))?.unwrap_or_else(|| "origin".into());
        let mut branch = match read(&format!("branch.{current}.merge"))? {
            Some(refname) => refname
                .strip_prefix("refs/heads/")
                .context("An upstream branch is required.")?
                .to_owned(),
            None => current.to_owned(),
        };
        if push
            && let Some(other) =
                read(&format!("branch.{current}.pushremote"))?.or(read("remote.pushdefault")?)
            && other != name
        {
            name = other;
            branch = current.to_owned();
        }
        ensure!(
            safe_name(&name) && name != "." && safe_name(&branch) && branch != "HEAD",
            "Choose a simple named remote and branch."
        );
        let tracking = format!("refs/remotes/{name}/{branch}");
        output(git(root).args(["check-ref-format", &tracking]), 128)
            .context("Invalid tracking ref.")?;
        let mut cmd = git(root);
        cmd.args(["remote", "get-url", "--all"]);
        if push {
            cmd.arg("--push");
        }
        let target = line(cmd.arg(&name)).context("Configure one remote URL for this branch.")?;
        let (protocol, local_identity) = endpoint(&target)?;
        let same_transport = push
            && line(git(root).args(["remote", "get-url", "--all", &name]))
                .ok()
                .as_ref()
                == Some(&target);
        Ok(Self {
            name,
            branch,
            target,
            protocol,
            local_identity,
            previous: ref_tip(root, &tracking)?,
            tracking,
            same_transport,
        })
    }

    pub(super) fn description(&self, action: Action) -> String {
        let consequence = match action {
            Action::Fetch => {
                "Download and advance this tracking branch only. Files and the local branch stay unchanged."
            }
            Action::Pull => {
                "Fetch this branch, then fast-forward the clean local branch and worktree. Divergence stops the update."
            }
            _ => {
                "Publish this commit and its reachable history to this one branch, creating it if absent. No force or tags. Local pre-push hooks will not run."
            }
        };
        let auth = match self.protocol {
            "ssh" => "SSH may use your agent or default keys with known hosts only.",
            "https" => "HTTPS uses no saved Git credentials and will not prompt for a password.",
            _ => "The local repository may run server hooks. Only continue if you trust it.",
        };
        format!(
            "\nRemote  {}\nBranch  {}\nEndpoint  {}\n\n{consequence}\n{auth}",
            self.name, self.branch, self.target
        )
    }

    pub(super) fn transfer(&self, plan: &Plan) -> Result<String> {
        let root = &plan.root;
        let push = plan.action == Action::Push;
        if cfg!(test)
            || (cfg!(feature = "smoke")
                && std::env::args_os().nth(1).as_deref()
                    == Some(std::ffi::OsStr::new("--smoke-test")))
        {
            ensure!(
                self.protocol == "file",
                "Tests may use only local Git remotes."
            );
        }
        // Only share the object database. Repository-local client settings,
        // push mirrors, URL rewrites and refspecs cannot broaden this transfer.
        let objects = line(git(root).args([
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ]))?;
        let objects = crate::workspace::canonicalize(objects)?;
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let format = if plan.head.len() == 64 {
            "--object-format=sha256"
        } else {
            "--object-format=sha1"
        };
        output(
            isolated(dir).args(["init", "--bare", "--template=", format]),
            8192,
        )?;
        let mut cmd = isolated(dir);
        cmd.env("GIT_ALLOW_PROTOCOL", self.protocol)
            .env("GIT_OBJECT_DIRECTORY", &objects);
        if self.protocol == "ssh" {
            cmd.env("GIT_SSH_COMMAND","ssh -F /dev/null -o BatchMode=yes -o StrictHostKeyChecking=yes -o ForwardAgent=no -o ClearAllForwardings=yes -o ConnectTimeout=15");
        }
        if push {
            let spec = format!("{}:refs/heads/{}", plan.head, self.branch);
            transfer_status(
                cmd.args([
                    "push",
                    "--no-force",
                    "--no-follow-tags",
                    "--recurse-submodules=no",
                    "--",
                    &self.target,
                    &spec,
                ]),
                true,
            )?;
            let mut message = format!(
                "Pushed {} to {}/{}.",
                &plan.head[..10],
                self.name,
                self.branch
            );
            if self.same_transport {
                let expected = self
                    .previous
                    .clone()
                    .unwrap_or_else(|| "0".repeat(plan.head.len()));
                if plan.check().is_err()
                    || (self.previous.is_some()
                        && output(
                            git(root).args(["merge-base", "--is-ancestor", &expected, &plan.head]),
                            128,
                        )
                        .is_err())
                    || output(
                        git(root).args([
                            "update-ref",
                            "--no-deref",
                            &self.tracking,
                            &plan.head,
                            &expected,
                        ]),
                        128,
                    )
                    .is_err()
                {
                    message.push_str(" Local tracking changed. Fetch to refresh it.");
                }
            }
            return Ok(message);
        }
        // Let fetch negotiate from the last known tip without offering
        // unrelated local refs to the remote.
        if let Some(old) = &self.previous {
            output(
                isolated(dir).env("GIT_OBJECT_DIRECTORY", &objects).args([
                    "update-ref",
                    "refs/heads/base",
                    old,
                ]),
                128,
            )?;
        }
        let spec = format!("refs/heads/{}:refs/heads/download", self.branch);
        transfer_status(
            cmd.args([
                "fetch",
                "--no-tags",
                "--no-auto-maintenance",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "--",
                &self.target,
                &spec,
            ]),
            false,
        )?;
        let next = ref_tip(dir, "refs/heads/download")?.context("Missing downloaded branch.")?;
        plan.check()?;
        let ancestor = |old: &str, new: &str| {
            output(
                git(root).args(["merge-base", "--is-ancestor", old, new]),
                128,
            )
            .is_ok()
        };
        let expected = self
            .previous
            .clone()
            .unwrap_or_else(|| "0".repeat(next.len()));
        if let Some(old) = &self.previous {
            ensure!(
                ancestor(old, &next),
                "Remote branch was rewritten. The tracking ref was not changed."
            );
        }
        output(
            git(root).args(["update-ref", "--no-deref", &self.tracking, &next, &expected]),
            128,
        )
        .context("Tracking branch changed during fetch.")?;
        let message = format!("Fetched {}/{} at {}.", self.name, self.branch, &next[..10]);
        if plan.action == Action::Fetch {
            return Ok(message);
        }
        if ancestor(&next, &plan.head) {
            return Ok(format!("{message} Local branch already up to date."));
        }
        ensure!(
            ancestor(&plan.head, &next),
            "{message} Branches diverged. Resolve them in Git."
        );
        output(
            git(root).args([
                "merge",
                "--ff-only",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--no-edit",
                "--no-stat",
                "--no-gpg-sign",
                &next,
            ]),
            65536,
        )
        .context(
            "Fetched the branch. Fast-forward stopped. Check local changes and ignored files.",
        )?;
        Ok(format!(
            "Fast-forwarded {} to {}.",
            plan.branch,
            &next[..10]
        ))
    }
}
