//! Derive replacements from exact, immutable diff sides. No fuzzy patches,
//! command-line paths supplied by extensions or Git conversion filters.
use super::*;
use crate::{
    document::{FileContents, Stamp},
    workbench::diff::Selection,
};
use std::io::{Seek, Write};
use tempfile::{NamedTempFile, TempPath};

const STALE: &str = "The comparison changed. Reopen the Git diff and review the changes again.";

#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::workbench) struct PartialReview {
    pub change: Change,
    pub root: PathBuf,
    git_dir: PathBuf,
    identities: [PathBuf; 2],
    branch: String,
    head: String,
    detached: bool,
    disk: Option<Stamp>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::workbench) enum Operation {
    Stage,
    Unstage,
    Revert,
}

fn stamp(path: &Path) -> Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file(), "Expected a regular file.");
    Stamp::new(&meta).context("Missing file identity")
}

impl Change {
    pub(in crate::workbench) fn partial_review(&self, root: &Path) -> Result<PartialReview> {
        let path = self.relative()?;
        ensure!(
            self.path.starts_with(root)
                && !self.conflict
                && self.status == "M"
                && self.index.is_some()
                && (!self.staged || self.head.is_some()),
            "Partial changes require a modified, tracked text file."
        );
        let repo = &self.repo;
        let status = Repository::status(repo, path)?;
        ensure!(status.changes.contains(self), STALE);
        let attrs = output(
            git(repo)
                .args([
                    "check-attr",
                    "-z",
                    "filter",
                    "working-tree-encoding",
                    "ident",
                    "--",
                ])
                .arg(path),
            64 * 1024,
        )?;
        let mut attrs = attrs.split(|&b| b == 0).skip(2).step_by(3);
        for _ in 0..3 {
            ensure!(
                matches!(attrs.next(), Some(b"unspecified" | b"unset")),
                "Partial changes are unavailable for files with Git filters."
            );
        }
        let dir = output(
            git(repo).args(["rev-parse", "--absolute-git-dir"]),
            64 * 1024,
        )?;
        let git_dir = crate::workspace::canonicalize(std::str::from_utf8(
            dir.strip_suffix(b"\n").context(STALE)?,
        )?)?;
        let identities = [
            crate::installed::for_workspace(root)?,
            crate::installed::for_workspace(&git_dir)?,
        ];
        let disk = if self.staged {
            None
        } else {
            Some(stamp(self.open_path()?)?)
        };
        Ok(PartialReview {
            root: root.to_owned(),
            change: self.clone(),
            git_dir,
            identities,
            branch: status.branch,
            head: status.head,
            detached: status.detached,
            disk,
        })
    }
}

// Hold Git's usual exclusive index lock from validation through publication.
// Git itself edits a copy via GIT_INDEX_FILE, preserving unrelated entries,
// split-index bookkeeping and the exact stage-zero file mode.
pub(in crate::workbench) struct Update {
    review: PartialReview,
    index: PathBuf,
    original: Stamp,
    lock: TempPath,
    locked: Stamp,
    disk_before: Option<String>,
    revert: Option<(NamedTempFile, String)>,
}

impl PartialReview {
    fn read_disk(&self) -> Result<String> {
        let mut raw = String::new();
        File::open(self.change.open_path()?)?
            .take(LIMIT as u64 + 1)
            .read_to_string(&mut raw)?;
        ensure!(
            raw.len() <= LIMIT && Some(stamp(&self.change.path)?) == self.disk,
            STALE
        );
        Ok(raw)
    }

    fn read_blob(&self, blob: &Blob) -> Result<String> {
        ensure!(matches!(blob.mode.as_str(), "100644" | "100755"), STALE);
        Ok(String::from_utf8(output(
            git(&self.change.repo).args(["cat-file", "blob", &blob.oid]),
            LIMIT,
        )?)?)
    }

    pub(in crate::workbench) fn prepare(
        &self,
        selection: &Selection,
        operation: Operation,
    ) -> Result<Update> {
        let change = &self.change;
        let repo = &change.repo;
        ensure!(
            change.staged == (operation == Operation::Unstage),
            "Invalid Git diff action."
        );
        let path = change.relative()?;
        ensure!(self == &change.partial_review(&self.root)?, STALE);
        let index = self.git_dir.join("index");
        let original = stamp(&index)?;
        let lock = self.git_dir.join("index.lock");
        File::options()
            .write(true)
            .create_new(true)
            .open(&lock)
            .context("Cannot lock the Git index. Finish other Git operations and try again.")?;
        let lock = TempPath::try_from_path(lock)?;
        let entry = change.index.as_ref().context(STALE)?;
        ensure!(
            Repository::index_entry(repo, path)?.as_ref() == Some(entry),
            STALE
        );
        let indexed = self.read_blob(entry)?;
        let (before, after) = if change.staged {
            (
                self.read_blob(change.head.as_ref().context(STALE)?)?,
                indexed,
            )
        } else {
            (indexed, self.read_disk()?)
        };
        let bom = '\u{feff}';
        ensure!(
            before.starts_with(bom) == after.starts_with(bom),
            "The byte order mark changed. Review the whole file."
        );
        let reviewed = (
            before.strip_prefix(bom).unwrap_or(&before),
            after.strip_prefix(bom).unwrap_or(&after),
        );
        ensure!(
            reviewed == selection.sides() && !before.contains('\0') && !after.contains('\0'),
            STALE
        );

        let mut result = selection.splice(operation != Operation::Stage)?;
        ensure!(
            !result.starts_with(bom),
            "This edit would introduce a byte order mark."
        );
        if before.starts_with(bom) {
            result.insert(0, bom);
        }
        ensure!(
            result.len() <= LIMIT,
            "The result exceeds the editor limit."
        );
        ensure!(
            &result
                != if operation == Operation::Stage {
                    &before
                } else {
                    &after
                },
            "The selection is unchanged."
        );

        let revert = if operation == Operation::Revert {
            let meta = fs::symlink_metadata(change.open_path()?)?;
            ensure!(!meta.permissions().readonly(), "The file is read-only.");
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                ensure!(meta.nlink() == 1, "Refusing to replace a hard-linked file.");
            }
            let mut temp = NamedTempFile::new_in(change.path.parent().context(STALE)?)?;
            temp.write_all(result.as_bytes())?;
            temp.as_file().sync_all()?;
            temp.as_file().set_permissions(meta.permissions())?;
            Some((temp, result))
        } else {
            let mut data = tempfile::tempfile()?;
            data.write_all(result.as_bytes())?;
            data.rewind()?;
            let raw = output(
                git(repo).args(["hash-object", "-w", "--stdin"]).stdin(data),
                128,
            )?;
            let oid = std::str::from_utf8(&raw)?.trim_end();
            ensure!(
                oid.len() == entry.oid.len() && oid.bytes().all(|b| b.is_ascii_hexdigit()),
                STALE
            );
            // Stage exact bytes only when Git agrees with the encoding and
            // line endings, including attributes and core.autocrlf.
            if operation == Operation::Stage && result.contains("\r\n") {
                let mut data = tempfile::tempfile()?;
                data.write_all(result.as_bytes())?;
                data.rewind()?;
                let normalized = output(
                    local_git(repo)?
                        .args(["hash-object", "--path"])
                        .arg(path)
                        .arg("--stdin")
                        .stdin(data),
                    128,
                )?;
                ensure!(
                    raw == normalized,
                    "Git would convert the line endings. Stage the whole file."
                );
            }
            ensure!(
                fs::metadata(&index)?.len() <= 128 * 1024 * 1024,
                "Git index too large for partial staging."
            );
            fs::copy(&index, &lock)?;
            let mut update = OsString::from(format!("{},{},", entry.mode, oid));
            update.push(path);
            output(
                local_git(repo)?
                    .env("GIT_INDEX_FILE", lock.as_os_str())
                    .args(["update-index", "--cacheinfo"])
                    .arg(update),
                4096,
            )
            .context("Unable to prepare the new Git index")?;
            fs::set_permissions(&lock, fs::metadata(&index)?.permissions())?;
            None
        };
        ensure!(self == &change.partial_review(&self.root)?, STALE);
        Ok(Update {
            review: self.clone(),
            index,
            original,
            locked: stamp(&lock)?,
            lock,
            disk_before: (!change.staged).then_some(after),
            revert,
        })
    }
}

impl Update {
    // Called after the UI has rechecked trust, editor contents and selection.
    pub(in crate::workbench) fn publish(self) -> Result<Option<(FileContents, FileContents)>> {
        let path = &self.review.change.path;
        self.review.change.relative()?;
        ensure!(
            stamp(&self.index)? == self.original && stamp(&self.lock)? == self.locked,
            STALE
        );
        if let Some(old) = &self.disk_before {
            ensure!(&self.review.read_disk()? == old, STALE);
        }
        if let Some((temp, new)) = self.revert {
            let old = self.disk_before.context(STALE)?;
            let meta = fs::symlink_metadata(path)?;
            #[cfg(unix)]
            ensure!(std::os::unix::fs::MetadataExt::nlink(&meta) == 1, STALE);
            ensure!(
                meta.permissions() == temp.as_file().metadata()?.permissions(),
                STALE
            );
            let new_stamp = Stamp::new(&temp.as_file().metadata()?);
            temp.persist(path)?;
            Ok(Some((
                FileContents::from_disk(old, Encoding::Utf8, self.review.disk),
                FileContents::from_disk(new, Encoding::Utf8, new_stamp),
            )))
        } else {
            self.lock.persist(self.index)?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests;
