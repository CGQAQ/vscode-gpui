//! Derive replacements from exact, immutable diff sides. No fuzzy patches,
//! command-line paths supplied by extensions or Git conversion filters.
pub(in crate::workbench) mod merge;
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
        ensure!(
            !self.conflict
                && self.status == "M"
                && self.index.is_some()
                && (!self.staged || self.head.is_some()),
            "Partial changes require a modified, tracked text file."
        );
        self.checked_review(root)
    }

    fn checked_review(&self, root: &Path) -> Result<PartialReview> {
        let path = self.relative()?;
        ensure!(self.path.starts_with(root), STALE);
        let repo = &self.repo;
        // Git finds the old name only if it may look at that file too. What
        // is left of a file with a new name does not matter here.
        let old = self.from.as_ref().map(|old| old.strip_prefix(repo));
        let scope: Vec<_> = std::iter::once(path).chain(old.transpose()?).collect();
        let similarity = if self.from.is_some() { 1 } else { 50 };
        let reading = Reading {
            most: 0,
            similarity,
        };
        let status = Repository::status(repo, &scope, reading)?;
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
                "Review operations are unavailable for files with Git filters."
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
        let disk = if self.staged || (self.conflict && !self.path.try_exists()?) {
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
    replacement: Option<(NamedTempFile, String)>,
    rollback: Option<NamedTempFile>,
    merge: Option<merge::DiskPlan>,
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
        let mut update = self.lock()?;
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

        update.disk_before = (!change.staged).then_some(after);
        if operation == Operation::Revert {
            update.replacement = Some((self.temp_file(&result)?, result));
        } else {
            let input = if operation == Operation::Stage {
                IndexInput::PartialSelection
            } else {
                IndexInput::RestoredBlob
            };
            update.write_index(entry, &result, input)?;
        }
        ensure!(self == &change.partial_review(&self.root)?, STALE);
        Ok(update)
    }

    fn temp_file(&self, result: &str) -> Result<NamedTempFile> {
        let change = &self.change;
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
        Ok(temp)
    }

    fn lock(&self) -> Result<Update> {
        let index = self.git_dir.join("index");
        let original = stamp(&index)?;
        let lock = self.git_dir.join("index.lock");
        File::options()
            .write(true)
            .create_new(true)
            .open(&lock)
            .context("Cannot lock the Git index. Finish other Git operations and try again.")?;
        let lock = TempPath::try_from_path(lock)?;
        Ok(Update {
            review: self.clone(),
            index,
            original,
            locked: stamp(&lock)?,
            lock,
            disk_before: None,
            replacement: None,
            rollback: None,
            merge: None,
        })
    }
}

enum IndexInput {
    RestoredBlob,
    PartialSelection,
    MergeResult,
}

impl Update {
    fn write_index(&mut self, entry: &Blob, result: &str, input: IndexInput) -> Result<()> {
        let repo = &self.review.change.repo;
        let path = self.review.change.relative()?;
        let mut data = tempfile::tempfile()?;
        data.write_all(result.as_bytes())?;
        data.rewind()?;
        let mut hash = local_git(repo)?;
        hash.args(["hash-object", "-w", "--stdin"]);
        if matches!(input, IndexInput::MergeResult) {
            hash.arg("--path").arg(path);
        }
        let raw = output(hash.stdin(data), 128)?;
        let oid = std::str::from_utf8(&raw)?.trim_end();
        ensure!(
            oid.len() == entry.oid.len() && oid.bytes().all(|b| b.is_ascii_hexdigit()),
            STALE
        );
        // Stage exact bytes only when Git agrees with the encoding and
        // line endings, including attributes and core.autocrlf.
        if matches!(input, IndexInput::PartialSelection) && result.contains("\r\n") {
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
        let mut update = OsString::from(format!("{},{},", entry.mode, oid));
        update.push(path);
        self.edit_index(Some(update))
    }

    fn edit_index(&mut self, entry: Option<OsString>) -> Result<()> {
        let mut cmd = local_git(&self.review.change.repo)?;
        cmd.arg("update-index");
        if let Some(entry) = entry {
            cmd.arg("--cacheinfo").arg(entry);
        } else {
            cmd.args(["--force-remove", "--"])
                .arg(self.review.change.relative()?);
        }
        self.edit_index_copy(cmd)
    }

    fn edit_index_copy(&mut self, mut cmd: Command) -> Result<()> {
        let index = &self.index;
        let lock = &self.lock;
        ensure!(
            fs::metadata(index)?.len() <= 128 * 1024 * 1024,
            "Git index too large for partial staging."
        );
        fs::copy(index, lock)?;
        cmd.env("GIT_INDEX_FILE", lock.as_os_str());
        output(&mut cmd, 4096).context("Unable to prepare the new Git index")?;
        fs::set_permissions(lock, fs::metadata(index)?.permissions())?;
        self.locked = stamp(lock)?;
        Ok(())
    }

    // Called after the UI has rechecked trust, editor contents and selection.
    pub(in crate::workbench) fn publish(self) -> Result<Option<(FileContents, FileContents)>> {
        self.publish_with(|lock, index| Ok(crate::long_path::move_to(lock, index)?))
    }

    fn publish_with(
        self,
        commit: impl FnOnce(TempPath, PathBuf) -> Result<()>,
    ) -> Result<Option<(FileContents, FileContents)>> {
        let path = &self.review.change.path;
        self.review.change.relative()?;
        ensure!(
            stamp(&self.index)? == self.original && stamp(&self.lock)? == self.locked,
            STALE
        );
        if let Some(old) = &self.disk_before {
            ensure!(&self.review.read_disk()? == old, STALE);
        }
        if let Some(plan) = &self.merge {
            plan.validate(&self)?;
            if plan.delete {
                return merge::publish_delete(self, commit);
            }
            if self.review.disk.is_none() {
                return merge::publish_creation(self, commit);
            }
        }
        if let Some((temp, new)) = self.replacement {
            let old = self.disk_before.context(STALE)?;
            let meta = fs::symlink_metadata(path)?;
            #[cfg(unix)]
            ensure!(std::os::unix::fs::MetadataExt::nlink(&meta) == 1, STALE);
            ensure!(
                self.merge.is_some()
                    || meta.permissions() == temp.as_file().metadata()?.permissions(),
                STALE
            );
            let new_stamp = Stamp::new(&temp.as_file().metadata()?);
            crate::long_path::persist(temp, path)?;
            // For merge results, publish the locked index only after replacing
            // the file. Restore the reviewed working copy if publication fails,
            // unless another writer has already taken over the path.
            if let Some(rollback) = self.rollback
                && let Err(error) = commit(self.lock, self.index)
            {
                ensure!(
                    new_stamp.is_some()
                        && stamp(path).ok() == new_stamp
                        && fs::read(path)? == new.as_bytes(),
                    "Result saved but not staged. The file changed during completion."
                );
                crate::long_path::persist(rollback, path)
                    .context("Result saved but not staged. Could not restore the conflict file.")?;
                return Err(error);
            }
            Ok(Some((
                FileContents::from_disk(old, Encoding::Utf8, self.review.disk),
                FileContents::from_disk(new, Encoding::Utf8, new_stamp),
            )))
        } else {
            commit(self.lock, self.index)?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests;
