//! Only explicit, confirmed commits may use Git's configured hooks and filters.
use super::*;
use std::io::{Seek, Write};

pub(in crate::workbench::source_control) struct Commit {
    pub root: Arc<Path>,
    pub message: String,
    branch: String,
    head: String,
    staged: Vec<Change>,
}

impl Repository {
    pub(in crate::workbench::source_control) fn prepare_commit(
        &self,
        message: String,
    ) -> Result<Commit> {
        ensure!(!self.branch.is_empty(), "Open a Git repository first.");
        ensure!(
            !self.changes.iter().any(|c| c.conflict),
            "Resolve merge conflicts before committing."
        );
        let staged: Vec<_> = self.changes.iter().filter(|c| c.staged).cloned().collect();
        ensure!(!staged.is_empty(), "Stage changes before committing.");
        ensure!(!message.trim().is_empty(), "Enter a commit message.");
        ensure!(
            !message.contains('\0') && message.len() <= 1024 * 1024,
            "Invalid or oversized commit message."
        );
        Ok(Commit {
            root: staged[0].repo.clone(),
            message,
            branch: self.branch.clone(),
            head: self.head.clone(),
            staged,
        })
    }
}

impl Commit {
    pub(in crate::workbench::source_control) fn count(&self) -> usize {
        self.staged.len()
    }

    fn validate(&self) -> Result<()> {
        // The sidebar may be scoped to a subdirectory. Git commit uses the
        // entire index, including staged submodules hidden from the sidebar.
        let current = Repository::status(&self.root, Path::new("."))?;
        ensure!(
            current.branch == self.branch
                && current.head == self.head
                && !current.changes.iter().any(|change| change.conflict)
                && current.changes.iter().filter(|c| c.staged).eq(&self.staged),
            "Branch or staged changes differ from the preview. Review the repository root before committing."
        );
        let paths = output(
            local_git(&self.root)?.args([
                "diff",
                "--cached",
                "--name-only",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                "--",
            ]),
            LIMIT,
        )?;
        let actual: BTreeSet<_> = paths
            .split(|&byte| byte == 0)
            .filter(|p| !p.is_empty())
            .map(file_path)
            .collect::<Result<_>>()?;
        ensure!(
            actual.len() == self.staged.len()
                && self.staged.iter().all(|change| change
                    .path
                    .strip_prefix(self.root.as_ref())
                    .is_ok_and(|path| actual.contains(path))),
            "The index includes changes outside the preview. Review all staged files in Git first."
        );
        Ok(())
    }

    pub(in crate::workbench::source_control) fn run(&self) -> Result<()> {
        // Use stdin rather than argv so multiline messages, leading switches
        // and private text do not appear in process listings.
        let mut message = tempfile::tempfile()?;
        message.write_all(self.message.as_bytes())?;
        message.rewind()?;
        self.validate()?;
        let mut child = git_process(&self.root)
            .args(["commit", "--quiet", "--file=-"])
            .stdin(message)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("Could not start git commit")?;
        // A hook can write arbitrary amounts. Drain the pipe while retaining
        // a bounded tail, without interrupting a commit that may be in flight.
        let mut errors = child.stderr.take().unwrap();
        let mut tail = Vec::new();
        let mut chunk = [0; 8192];
        let read = loop {
            match errors.read(&mut chunk) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    tail.extend_from_slice(&chunk[..n]);
                    let excess = tail.len().saturating_sub(8192);
                    tail.drain(..excess);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e),
            }
        };
        drop(errors);
        let status = child.wait()?;
        if !status.success() {
            read?;
            let detail = String::from_utf8_lossy(&tail);
            ensure!(!detail.trim().is_empty(), "Git commit failed ({status}).");
            bail!("Git commit failed. {}", detail.trim());
        }
        Ok(())
    }
}
