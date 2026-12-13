//! Read local commit history without running filters, hooks or external diffs.
use super::*;

#[derive(Clone)]
pub(in crate::workbench) struct Revision {
    repo: Arc<Path>,
    relative: Arc<Path>,
    pub hash: String,
    pub parent: Option<String>,
    pub timestamp: i64,
    pub date: String,
    pub author: String,
    pub subject: String,
}

fn oid(value: &str) -> Result<String> {
    ensure!(
        matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "Unexpected commit ID"
    );
    Ok(value.to_owned())
}

impl Repository {
    pub(in crate::workbench) fn timeline(
        root: &Path,
        path: &Path,
        limit: usize,
    ) -> Result<Vec<Revision>> {
        let Some(repo) = Self::worktree(root) else {
            return Ok(vec![]);
        };
        ensure!(
            path.starts_with(root)
                && fs::symlink_metadata(path)?.is_file()
                && crate::workspace::canonicalize(path)? == path
                && !fs::symlink_metadata(repo.join(".git"))?.is_symlink(),
            "Unsafe Git path"
        );
        let relative = file_path(path.strip_prefix(repo)?.as_os_str().as_encoded_bytes())?;
        let data = output(
            git(repo)
                .args([
                    "log",
                    "-z",
                    "--no-patch",
                    "--no-renames",
                    "--no-decorate",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-show-signature",
                    "--no-notes",
                    "--format=%H%x00%P%x00%ct%x00%cI%x00%an%x00%s",
                ])
                .arg(format!("--max-count={limit}"))
                .args(["HEAD", "--"])
                .arg(relative),
            LIMIT,
        )?;
        let repo: Arc<Path> = repo.into();
        let relative: Arc<Path> = relative.into();
        let data = String::from_utf8_lossy(&data);
        let mut fields = data.split_terminator('\0');
        let mut history = Vec::new();
        while let Some(hash) = fields.next() {
            let mut next = || fields.next().context("Incomplete Git history");
            let parent = next()?.split_whitespace().next().map(oid).transpose()?;
            let timestamp = next()?
                .parse::<i64>()?
                .checked_mul(1000)
                .context("Invalid Git date")?;
            let label = |s: &str| s.chars().filter(|c| !c.is_control()).take(512).collect();
            history.push(Revision {
                repo: repo.clone(),
                relative: relative.clone(),
                hash: oid(hash)?,
                parent,
                timestamp,
                date: label(next()?),
                author: label(next()?),
                subject: label(next()?),
            });
        }
        Ok(history)
    }
}

impl Revision {
    fn snapshot(&self, hash: &str) -> Result<String> {
        let data = output(
            git(&self.repo)
                .args(["ls-tree", "-z", "--full-tree", hash, "--"])
                .arg(self.relative.as_ref()),
            65536,
        )?;
        if data.is_empty() {
            return Ok(String::new());
        }
        let record = data
            .strip_suffix(&[0])
            .context("Incomplete Git tree entry")?;
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .context("Invalid Git tree entry")?;
        ensure!(
            file_path(&record[tab + 1..])? == self.relative.as_ref(),
            "Unexpected Git path"
        );
        let mut metadata = record[..tab].split(|b| *b == b' ');
        let mode = metadata.next().context("Missing file mode")?;
        ensure!(
            metadata.next() == Some(b"blob".as_slice()),
            "Not a regular file"
        );
        let entry = blob(mode, metadata.next().context("Missing Git object")?)?;
        read_blob(&self.repo, entry.as_ref())
    }

    pub(in crate::workbench) fn compare(&self) -> Result<(String, String)> {
        ensure!(
            crate::workspace::canonicalize(&self.repo)? == self.repo.as_ref()
                && !fs::symlink_metadata(self.repo.join(".git"))?.is_symlink(),
            "Git worktree moved"
        );
        let before = self
            .parent
            .as_deref()
            .map(|hash| self.snapshot(hash))
            .transpose()?
            .unwrap_or_default();
        Ok((before, self.snapshot(&self.hash)?))
    }
}

#[cfg(feature = "smoke")]
impl Repository {
    /// The smoke harness owns this disposable directory and its notes.txt.
    pub(in crate::workbench) fn timeline_fixture(root: &Path) {
        assert!(!root.join(".git").exists());
        Self::init_fixture(root);
        output(git(root).args(["add", "--", "notes.txt"]), 4096).unwrap();
        output(
            git(root)
                .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "commit",
                    "--no-gpg-sign",
                    "-qm",
                    "Create notes",
                ]),
            4096,
        )
        .unwrap();
    }
}
