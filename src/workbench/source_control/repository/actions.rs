//! Each approval is bound to one worktree, branch tip and operation. The
//! transport client uses a temporary ref namespace and no repository config.
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) mod fixture;
mod remote;
#[cfg(test)]
mod tests;
use super::*;
use remote::Remote;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::workbench) enum Action {
    Fetch,
    Pull,
    Push,
    Stash,
    StashUntracked,
    Apply,
}

impl Action {
    pub(in crate::workbench) fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "git.fetch" => Self::Fetch,
            "git.pull" => Self::Pull,
            "git.push" => Self::Push,
            "git.stash" => Self::Stash,
            "git.stashIncludeUntracked" => Self::StashUntracked,
            "git.stashApply" => Self::Apply,
            _ => return None,
        })
    }

    pub(in crate::workbench) fn label(self) -> &'static str {
        match self {
            Self::Fetch => "Fetch",
            Self::Pull => "Pull",
            Self::Push => "Push",
            Self::Stash | Self::StashUntracked => "Stash",
            Self::Apply => "Apply Stash",
        }
    }

    pub(in crate::workbench) fn changes_files(self) -> bool {
        !matches!(self, Self::Fetch | Self::Push)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Plan {
    pub action: Action,
    pub root: PathBuf,
    identity: [PathBuf; 2],
    branch: String,
    head: String,
    remote: Option<Remote>,
    stash_tip: Option<String>,
    edits: Vec<Change>,
    fingerprint: [u8; 32],
    pub stashes: Vec<(String, String)>,
}

fn displayable(value: &str) -> bool {
    !value
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn line(command: &mut Command) -> Result<String> {
    let bytes = output(command, 16384)?;
    let raw = bytes.strip_suffix(b"\n").context("Missing Git value")?;
    let value = std::str::from_utf8(raw)?;
    ensure!(
        !value.is_empty() && displayable(value),
        "Unexpected Git value"
    );
    Ok(value.to_owned())
}

fn oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|ch| ch.is_ascii_hexdigit())
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_./-+".contains(&ch))
}

fn ref_tip(root: &Path, name: &str) -> Result<Option<String>> {
    let refs = output(
        git(root).args([
            "for-each-ref",
            "--format=%(refname) %(objectname) %(symref)",
            name,
        ]),
        65536,
    )?;
    for row in std::str::from_utf8(&refs)?.lines() {
        if let Some(rest) = row.strip_prefix(name).and_then(|s| s.strip_prefix(' ')) {
            let id = rest.trim_end();
            ensure!(oid(id), "A direct Git reference is required.");
            return Ok(Some(id.to_owned()));
        }
    }
    Ok(None)
}

fn state_guard(root: &Path, git_dir: &Path) -> Result<()> {
    for marker in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_START",
        "index.lock",
    ] {
        ensure!(
            !git_dir.join(marker).try_exists()?,
            "Finish the current Git operation first."
        );
    }
    // Git status normally hides submodule changes. Never run a worktree
    // operation that would silently skip them or overwrite ignored data.
    let files = output(git(root).args(["ls-files", "--stage", "-z"]), LIMIT)?;
    ensure!(
        !files.split(|b| *b == 0).any(|r| r.starts_with(b"160000 ")),
        "Use Git directly for worktrees with submodules."
    );
    Ok(())
}

// A status code and a pathname alone do not detect continued editing.
fn fingerprint(edits: &[Change]) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut remaining = 128 * 1024 * 1024u64;
    for item in edits {
        item.relative()?;
        match fs::symlink_metadata(&item.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                hasher.update([0]);
            }
            result => {
                let meta = result?;
                ensure!(meta.is_file(), "Stash supports regular files only.");
                let stamp = crate::document::Stamp::new(&meta).context("Unknown file identity")?;
                hasher.update(format!("{stamp:?}{:?}", meta.permissions()));
                let mut data = File::open(&item.path)?.take(remaining + 1);
                let len = std::io::copy(&mut data, &mut hasher)?;
                ensure!(
                    len <= remaining && Some(stamp) == crate::document::Stamp::read(&item.path),
                    "File changed during review or stash exceeds 128 MiB."
                );
                remaining -= len;
            }
        }
    }
    Ok(hasher.finalize().into())
}

// Git stash apply can overwrite an ignored file with a staged addition.
// Validate paths introduced by each tree, including the optional third
// parent used by --include-untracked, without following a worktree link.
fn require_absent(root: &Path, paths: &[u8]) -> Result<()> {
    for raw in paths.split(|byte| *byte == 0).filter(|row| !row.is_empty()) {
        let path = file_path(raw)?;
        let mut at = root.to_owned();
        for part in path.components() {
            at.push(part);
            match fs::symlink_metadata(&at) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                result => ensure!(
                    at != root.join(path) && result?.is_dir(),
                    "An existing file or directory would be overwritten. Move it aside first."
                ),
            }
        }
    }
    Ok(())
}

fn protect_stash(root: &Path, id: &str) -> Result<()> {
    let parents = line(git(root).args(["rev-list", "--parents", "-1", id]))?;
    let ids = parents.split(' ').collect::<Vec<_>>();
    ensure!(
        matches!(ids.len(), 3 | 4) && ids[0] == id && ids.iter().all(|v| oid(v)),
        "Invalid stash."
    );
    for tree in [id, ids[2]] {
        let additions = output(
            git(root).args([
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--name-only",
                "--diff-filter=A",
                "-z",
                "HEAD",
                tree,
                "--",
            ]),
            LIMIT,
        )?;
        require_absent(root, &additions)?;
    }
    if let Some(extra) = ids.get(3) {
        require_absent(
            root,
            &output(
                git(root).args(["ls-tree", "--name-only", "-rz", extra]),
                LIMIT,
            )?,
        )?;
    }
    Ok(())
}

fn stashes(root: &Path) -> Result<Vec<(String, String)>> {
    let bytes = output(
        git(root).args(["stash", "list", "-n", "100", "--format=%H%x00%gs"]),
        256 * 1024,
    )?;
    std::str::from_utf8(&bytes)?
        .lines()
        .map(|line| {
            let (sha, message) = line.split_once('\0').context("Invalid stash")?;
            ensure!(oid(sha), "Invalid stash commit");
            Ok((
                sha.to_owned(),
                message
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(150)
                    .collect(),
            ))
        })
        .collect()
}

impl Plan {
    pub(in crate::workbench) fn prepare(root: &Path, action: Action) -> Result<Self> {
        ensure!(
            crate::workspace::canonicalize(root)? == root
                && Repository::worktree(root) == Some(root),
            "Open the Git worktree root as a workspace folder first."
        );
        ensure!(
            root.to_str().is_some_and(displayable),
            "The worktree path cannot be shown safely."
        );
        let status = Repository::status(root, Path::new("."))?;
        ensure!(
            oid(&status.head) && !status.detached && safe_name(&status.branch),
            "Select a named local branch with at least one commit."
        );
        let git_dir = line(git(root).args(["rev-parse", "--absolute-git-dir"]))?;
        let git_dir = crate::workspace::canonicalize(&git_dir)?;
        let identity = [
            crate::installed::for_workspace(root)?,
            crate::installed::for_workspace(&git_dir)?,
        ];
        let mut edits = vec![];
        if action.changes_files() {
            state_guard(root, &git_dir)?;
            ensure!(
                !status.changes.iter().any(|change| change.conflict),
                "Resolve conflicts first."
            );
            if matches!(action, Action::Pull | Action::Apply) {
                ensure!(
                    status.changes.is_empty(),
                    "Commit or stash changes and untracked files first."
                );
            } else {
                edits = status
                    .changes
                    .into_iter()
                    .filter(|change| action == Action::StashUntracked || change.status != "U")
                    .collect();
                ensure!(!edits.is_empty(), "No matching changes to stash.");
                ensure!(
                    edits.len() <= 2048,
                    "Use Git directly to stash more than 2,048 changes."
                );
                // Clean filters may transform or discard the only working copy.
                for group in edits.chunks(32) {
                    let attrs = output(
                        git(root).args(["check-attr", "-z", "filter", "--"]).args(
                            group
                                .iter()
                                .map(|c| c.relative())
                                .collect::<Result<Vec<_>>>()?,
                        ),
                        LIMIT,
                    )?;
                    let filters = attrs
                        .split(|b| *b == 0)
                        .skip(2)
                        .step_by(3)
                        .collect::<Vec<_>>();
                    ensure!(
                        filters.len() == group.len()
                            && filters
                                .iter()
                                .all(|v| matches!(*v, b"unspecified" | b"unset")),
                        "Stash filtered files in Git directly."
                    );
                }
            }
        }
        let remote = if matches!(action, Action::Fetch | Action::Pull | Action::Push) {
            Some(Remote::resolve(root, &status.branch, action)?)
        } else {
            None
        };
        let stash_tip = if remote.is_none() {
            ref_tip(root, "refs/stash")?
        } else {
            None
        };
        let stashes = if action == Action::Apply {
            let items = stashes(root)?;
            ensure!(!items.is_empty(), "No stashes found.");
            items
        } else {
            vec![]
        };
        Ok(Self {
            action,
            root: root.into(),
            identity,
            branch: status.branch,
            head: status.head,
            remote,
            stash_tip,
            fingerprint: fingerprint(&edits)?,
            edits,
            stashes,
        })
    }

    pub(in crate::workbench) fn review(&self, index: usize) -> Result<String> {
        let mut text = format!(
            "Worktree  {}\nBranch  {}\nCommit  {}",
            self.root.display(),
            self.branch,
            self.head
        );
        if let Some(remote) = &self.remote {
            text.push_str(&remote.description(self.action));
        } else if self.action == Action::Apply {
            let (id, _) = self.stashes.get(index).context("Choose a stash first.")?;
            text.push_str(&format!("\nApply stash@{{{index}}}  {id}\n\nRestore files and staged changes. The stash will be kept even if there are conflicts."));
        } else {
            let scope = if self.action == Action::Stash {
                "tracked changes only. Untracked files will stay in place"
            } else {
                "tracked and untracked files. Untracked files may contain private data"
            };
            let paths = self.edits.iter().map(|c| &c.path).collect::<BTreeSet<_>>();
            text.push_str(&format!("\n\nSave {} files to a local stash and remove their edits from the worktree and index. This includes {scope}. Ignored files are excluded.",paths.len()));
        }
        if self.action.changes_files() {
            text.push_str("\nGit may run configured file filters.");
        }
        Ok(text)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            Self::prepare(&self.root, self.action)? == *self,
            "The repository, remote or files changed. Review the action again."
        );
        Ok(())
    }

    pub(in crate::workbench) fn run(&self, index: usize) -> Result<String> {
        self.check()?;
        if let Some(remote) = &self.remote {
            return remote.transfer(self);
        }
        // Stash supplies its own root pathspec (:/) to clean. Passing the
        // global literal flag would silently leave untracked files behind.
        // No user-controlled pathspec is supplied to this command.
        let mut command = process(&self.root, false);
        command.args(["-c", "core.hooksPath=/dev/null"]);
        command.args([
            "-c",
            "commit.gpgSign=false",
            "-c",
            "rerere.enabled=false",
            "stash",
        ]);
        if self.action == Action::Apply {
            let (sha, _) = self.stashes.get(index).context("Choose a stash first.")?;
            protect_stash(&self.root, sha)?;
            output(command.args(["apply", "--index", sha]), 65536).context(
                "Stash could not be fully applied. Check for conflicts. The stash was kept.",
            )?;
            Ok("Applied stash. The saved copy is still available.".into())
        } else {
            // A staged deletion can leave an ignored replacement on disk.
            let deleted = output(
                git(&self.root).args([
                    "diff",
                    "--cached",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    "--name-only",
                    "--diff-filter=D",
                    "-z",
                    "HEAD",
                    "--",
                ]),
                LIMIT,
            )?;
            require_absent(&self.root, &deleted)?;
            command.arg("push");
            if self.action == Action::StashUntracked {
                command.arg("--include-untracked");
            }
            output(&mut command, 65536)
                .context("Stash did not finish. Check the worktree and stash list.")?;
            ensure!(
                ref_tip(&self.root, "refs/stash")? != self.stash_tip,
                "No new stash was created."
            );
            Ok("Saved changes to a local stash.".into())
        }
    }
}
