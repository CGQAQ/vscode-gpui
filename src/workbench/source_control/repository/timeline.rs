//! Read local commit history without running filters, hooks or external diffs.
use super::*;

#[derive(Clone)]
pub(in crate::workbench) struct Revision {
    repo: Arc<Path>,
    relative: Arc<Path>,
    previous: Arc<Path>,
    pub hash: String,
    pub parent: Option<String>,
    pub timestamp: i64,
    pub date: String,
    pub author: String,
    pub subject: String,
    /// All lines of it.
    pub message: String,
}

pub(super) fn oid(value: &str) -> Result<String> {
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
        authored: bool,
    ) -> Result<Vec<Revision>> {
        ahead::reading("history", path, || {
            let Some(repo) = Self::worktree(root) else {
                return Ok(vec![]);
            };
            ensure!(
                path.starts_with(root)
                    && (files::symlink_metadata(path)?.is_file()
                        || files::exists(path.join(".git")))
                    && files::canonicalize(path)? == path
                    && !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
                "Unsafe Git path"
            );
            let relative = file_path(path.strip_prefix(repo)?.as_os_str().as_encoded_bytes())?;
            Self::file_history(repo, relative, "HEAD", limit, authored)
        })
    }

    // A blame entry can refer to a path that has since been renamed, removed
    // or reused. Resolve its immutable commit and never open that path on disk.
    #[cfg(test)]
    pub(super) fn blame_revision(root: &Path, blame: &Blame) -> Result<Revision> {
        let Blame::Commit { hash, path, .. } = blame else {
            bail!("Uncommitted lines have no revision");
        };
        let repo = Self::worktree(root).context("No Git worktree")?;
        ensure!(
            files::canonicalize(repo)? == repo
                && !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
            "Git worktree moved"
        );
        let relative = file_path(path.strip_prefix(repo)?.as_os_str().as_encoded_bytes())?;
        let revision = Self::file_history(repo, relative, &oid(hash)?, 1, false)?
            .pop()
            .context("Missing Git revision")?;
        ensure!(revision.hash == *hash, "Unexpected Git revision");
        Ok(revision)
    }

    fn file_history(
        repo: &Path,
        relative: &Path,
        start: &str,
        limit: usize,
        authored: bool,
    ) -> Result<Vec<Revision>> {
        let date = if authored { "%at%x00%aI" } else { "%ct%x00%cI" };
        let data = output(
            git(repo)
                .args([
                    "log",
                    "-z",
                    "--name-status",
                    "--follow",
                    "--find-renames=50%",
                    "-l1000",
                    "--no-color",
                    "--no-decorate",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-show-signature",
                    "--no-notes",
                ])
                .arg(format!(
                    "--format=commit:%H%x00%P%x00{date}%x00%an%x00%s%x00%B"
                ))
                .arg(format!("--max-count={limit}"))
                .args([start, "--"])
                .file(relative),
            LIMIT,
        )?;
        history(repo, relative, &data)
    }
}

// --name-status -z separates paths with NUL, including names with tabs,
// newlines and non-UTF8 bytes. Only decode the display fields as text.
// A merge may have no name record, so remember the last known path too.
fn history(repo: &Path, relative: &Path, data: &[u8]) -> Result<Vec<Revision>> {
    let repo: Arc<Path> = repo.into();
    let mut path: Arc<Path> = relative.into();
    let mut fields = data.split(|&b| b == 0).peekable();
    let mut entries = Vec::new();
    while let Some(header) = fields.next() {
        if header.is_empty() && fields.peek().is_none() {
            break;
        }
        let hash = oid(std::str::from_utf8(
            header
                .strip_prefix(b"commit:")
                .context("Invalid Git history header")?,
        )?)?;
        let mut next = || fields.next().context("Incomplete Git history");
        let parent = std::str::from_utf8(next()?)?
            .split_whitespace()
            .next()
            .map(oid)
            .transpose()?;
        let timestamp = std::str::from_utf8(next()?)?
            .parse::<i64>()?
            .checked_mul(1000)
            .context("Invalid Git date")?;
        let label = |raw: &[u8]| {
            String::from_utf8_lossy(raw)
                .chars()
                .filter(|c| !c.is_control())
                .take(512)
                .collect()
        };
        let date = label(next()?);
        let author = label(next()?);
        let subject = label(next()?);
        let message = String::from_utf8_lossy(next()?).trim_end().to_owned();
        let mut previous = path.clone();
        while let Some(status) = fields.next_if(|s| !s.is_empty() && !s.starts_with(b"commit:")) {
            let code = status.strip_prefix(b"\n").unwrap_or(status);
            let mut read_path = || told(fields.next().context("Missing Git history path")?);
            let first = read_path()?;
            if matches!(code.first(), Some(b'R' | b'C')) {
                let new = read_path()?;
                if new == path.as_ref() {
                    previous = first.into();
                }
            }
        }
        entries.push(Revision {
            repo: repo.clone(),
            relative: path,
            previous: previous.clone(),
            hash,
            parent,
            timestamp,
            date,
            author,
            subject,
            message,
        });
        path = previous;
    }
    Ok(entries)
}

impl Revision {
    /// A file in a commit whose other details nobody asks for.
    pub(super) fn of(
        repo: &Path,
        previous: &Path,
        relative: &Path,
        hash: String,
        parent: Option<String>,
    ) -> Self {
        Self {
            repo: repo.into(),
            relative: relative.into(),
            previous: previous.into(),
            hash,
            parent,
            timestamp: 0,
            date: String::new(),
            author: String::new(),
            subject: String::new(),
            message: String::new(),
        }
    }

    pub(in crate::workbench) fn paths(&self) -> (PathBuf, PathBuf) {
        (
            self.repo.join(&*self.previous),
            self.repo.join(&*self.relative),
        )
    }

    pub(in crate::workbench) fn description(&self) -> String {
        if self.previous == self.relative {
            self.relative.display().to_string()
        } else {
            format!("{} → {}", self.previous.display(), self.relative.display())
        }
    }

    fn snapshot(&self, hash: &str, path: &Path, fallback: Encoding) -> Result<String> {
        let entry = Self::tree_entry(&self.repo, hash, path)?;
        read_blob(&self.repo, entry.as_ref(), fallback)
    }

    pub(super) fn tree_entry(repo: &Path, hash: &str, path: &Path) -> Result<Option<Blob>> {
        let data = output(
            git(repo)
                .args(["ls-tree", "-z", "--full-tree", hash, "--"])
                .file(path),
            65536,
        )?;
        if data.is_empty() {
            return Ok(None);
        }
        let record = data
            .strip_suffix(&[0])
            .context("Incomplete Git tree entry")?;
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .context("Invalid Git tree entry")?;
        ensure!(
            file_path(&record[tab + 1..])? == path,
            "Unexpected Git path"
        );
        let mut metadata = record[..tab].split(|b| *b == b' ');
        let mode = metadata.next().context("Missing file mode")?;
        ensure!(
            matches!(metadata.next(), Some(b"blob" | b"commit")),
            "Not a regular file"
        );
        blob(mode, metadata.next().context("Missing Git object")?)
    }

    #[cfg(test)]
    pub(super) fn compare(&self) -> Result<(String, String)> {
        self.compare_as(Encoding::Utf8)
    }

    pub(in crate::workbench) fn compare_as(&self, fallback: Encoding) -> Result<(String, String)> {
        ahead::reading("revision", &self.repo, || {
            ensure!(
                files::canonicalize(&self.repo)? == self.repo.as_ref()
                    && !files::symlink_metadata(self.repo.join(".git"))?.is_symlink(),
                "Git worktree moved"
            );
            let before = self
                .parent
                .as_deref()
                .map(|hash| self.snapshot(hash, &self.previous, fallback))
                .transpose()?
                .unwrap_or_default();
            Ok((before, self.snapshot(&self.hash, &self.relative, fallback)?))
        })
    }
}

impl Revision {
    /// The picture before and after this commit.
    pub(in crate::workbench) fn pictures(&self) -> Result<[Option<Source>; 2]> {
        ensure!(
            files::canonicalize(&self.repo)? == self.repo.as_ref()
                && !files::symlink_metadata(self.repo.join(".git"))?.is_symlink(),
            "Git worktree moved"
        );
        let read = |hash: &str, path: &Path| {
            let entry = Self::tree_entry(&self.repo, hash, path)?;
            read_picture(&self.repo, &self.repo.join(path), entry.as_ref())
        };
        let parent = self.parent.as_deref();
        let before = parent.map(|hash| read(hash, &self.previous));
        Ok([
            before.transpose()?.flatten(),
            read(&self.hash, &self.relative)?,
        ])
    }
}

#[cfg(all(test, unix))]
#[test]
fn git_history_parses_raw_paths_separately_from_display_fields() -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let data = b"commit:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\0\0\
        999\0date\0me\0subject\0subject\n\0\nR100\0commit:\xff\t\n\0file.txt\0";
    let revisions = history(Path::new("/repo"), Path::new("file.txt"), data)?;
    assert_eq!(
        revisions[0].paths().0.as_os_str().as_bytes(),
        b"/repo/commit:\xff\t\n"
    );
    Ok(())
}

#[cfg(feature = "smoke")]
impl Repository {
    /// The smoke harness owns this disposable directory and its notes.txt.
    pub(in crate::workbench) fn timeline_fixture(root: &Path) {
        use std::fs;
        assert!(!root.join(".git").exists());
        Self::init_fixture(root);
        fs::write(root.join("before.txt"), "abc 😀  \nold\n").unwrap();
        let commit = |message: &str, date: &str| {
            output(
                git(root).env("GIT_COMMITTER_DATE", date).args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "commit",
                    "--no-gpg-sign",
                    "-qm",
                    message,
                ]),
                4096,
            )
            .unwrap()
        };
        output(git(root).args(["add", "--", "before.txt"]), 4096).unwrap();
        commit("Create notes", "2000-01-01T00:00:00Z");
        fs::remove_file(root.join("before.txt")).unwrap();
        output(
            git(root).args(["add", "-A", "--", "before.txt", "notes.txt"]),
            4096,
        )
        .unwrap();
        commit("Rename notes", "2000-01-02T00:00:00Z");
    }
}
