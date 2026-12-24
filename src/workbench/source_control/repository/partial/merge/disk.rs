//! A missing file is distinct from an empty result. Validate permissions and
//! parent identity again at publication, including for index-only decisions.
use super::*;
use std::fs::Permissions;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Original {
    directory: PathBuf,
    permissions: Option<Permissions>,
}

fn writable(path: &Path) -> Result<Permissions> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.permissions().readonly(),
        "Expected a writable regular file."
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.nlink() == 1 && meta.mode() & 0o7000 == 0,
            "Refusing to change a hard-linked or special file."
        );
    }
    Ok(meta.permissions())
}

impl Original {
    pub(super) fn read(review: &PartialReview) -> Result<Self> {
        let path = &review.change.path;
        review.change.relative()?;
        let parent = path.parent().context(STALE)?;
        ensure!(crate::workspace::canonicalize(parent)? == parent, STALE);
        let directory = crate::installed::for_workspace(parent)?;
        let permissions = if let Some(before) = review.disk {
            ensure!(stamp(path)? == before, STALE);
            Some(writable(path)?)
        } else {
            ensure!(
                fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                STALE
            );
            None
        };
        Ok(Self {
            directory,
            permissions,
        })
    }
}

#[cfg(unix)]
fn file_mode(permissions: &Permissions, executable: bool) -> Permissions {
    use std::os::unix::fs::PermissionsExt;
    let mode = permissions.mode();
    let next = if !executable {
        mode & !0o111
    } else if mode & 0o100 != 0 {
        mode
    } else {
        // Do not grant execute permission to users without read permission.
        mode | ((mode & 0o444) >> 2)
    };
    Permissions::from_mode(next)
}

// Git tracks the executable bit even when the filesystem cannot represent it.
#[cfg(not(unix))]
fn file_mode(permissions: &Permissions, _: bool) -> Permissions {
    permissions.clone()
}

pub(in super::super) struct DiskPlan {
    original: Original,
    pub(in super::super) delete: bool,
    target: Option<Permissions>,
    rename: Option<Arc<Rename>>,
}

pub(super) fn check_temp(
    temp: &NamedTempFile,
    text: &str,
    permissions: &Permissions,
) -> Result<()> {
    ensure!(
        Some(stamp(temp.path())?) == Stamp::new(&temp.as_file().metadata()?)
            && &writable(temp.path())? == permissions
            && fs::metadata(temp.path())?.len() == text.len() as u64
            && fs::read(temp.path())? == text.as_bytes(),
        STALE
    );
    Ok(())
}

impl DiskPlan {
    pub(super) fn deletion(original: Original) -> Self {
        Self {
            original,
            delete: true,
            target: None,
            rename: None,
        }
    }

    pub(in super::super) fn validate(&self, update: &Update) -> Result<()> {
        let review = &update.review;
        ensure!(
            Original::read(review)? == self.original
                && crate::installed::for_workspace(&review.root)? == review.identities[0]
                && crate::installed::for_workspace(&review.git_dir)? == review.identities[1],
            STALE
        );
        if let Some(rename) = &self.rename {
            rename.check_disk(&review.root, &review.git_dir)?;
        }
        if let Some((temp, text)) = &update.replacement {
            check_temp(temp, text, self.target.as_ref().context(STALE)?)?;
        }
        if let Some(temp) = &update.rollback {
            check_temp(
                temp,
                update.disk_before.as_deref().context(STALE)?,
                self.original.permissions.as_ref().context(STALE)?,
            )?;
        }
        Ok(())
    }
}

impl MergeReview {
    pub(super) fn plan_disk(
        &self,
        update: &mut Update,
        result: String,
        choice: Resolution,
    ) -> Result<()> {
        let mut plan = DiskPlan {
            original: self.original.clone(),
            delete: choice == Resolution::Delete,
            target: None,
            rename: self.rename.clone(),
        };
        if self.snapshot.disk.is_some() {
            update.disk_before = Some(self.disk.clone());
        }
        if let Resolution::Keep { executable } = choice {
            if let Some(original) = &self.original.permissions {
                let mode = file_mode(original, executable);
                if self.disk != result || mode != *original {
                    let temp = self.snapshot.temp_file(&result)?;
                    temp.as_file().set_permissions(mode.clone())?;
                    update.rollback = Some(self.snapshot.temp_file(&self.disk)?);
                    update.replacement = Some((temp, result));
                    plan.target = Some(mode);
                }
            } else {
                let mut temp = crate::document::unnamed(self.path().parent().context(STALE)?)?;
                temp.write_all(result.as_bytes())?;
                let mode = file_mode(&temp.as_file().metadata()?.permissions(), executable);
                temp.as_file().set_permissions(mode.clone())?;
                temp.as_file().sync_all()?;
                update.replacement = Some((temp, result));
                plan.target = Some(mode);
            }
        }
        update.merge = Some(plan);
        Ok(())
    }
}

type Published = Result<Option<(FileContents, FileContents)>>;

pub(in super::super) fn publish_creation(
    update: Update,
    commit: impl FnOnce(TempPath, PathBuf) -> Result<()>,
) -> Published {
    let path = &update.review.change.path;
    let (temp, result) = update.replacement.context(STALE)?;
    let after = Stamp::new(&temp.as_file().metadata()?).context(STALE)?;
    crate::long_path::persist_new(temp, path)?;
    if let Err(error) = commit(update.lock, update.index) {
        ensure!(
            stamp(path)? == after && fs::read(path)? == result.as_bytes(),
            "The created file changed. It was not staged or removed."
        );
        fs::remove_file(path).context("The created file was not staged. Unable to remove it.")?;
        return Err(error);
    }
    Ok(Some((
        FileContents::default(),
        FileContents::from_disk(result, Encoding::Utf8, Some(after)),
    )))
}

pub(in super::super) fn publish_delete(
    update: Update,
    commit: impl FnOnce(TempPath, PathBuf) -> Result<()>,
) -> Published {
    let path = &update.review.change.path;
    let Some(before) = update.review.disk else {
        commit(update.lock, update.index)?;
        return Ok(None);
    };
    let text = update.disk_before.context(STALE)?;
    let permissions = update
        .merge
        .and_then(|plan| plan.original.permissions)
        .context(STALE)?;
    // Move the actual file aside on the same volume. If another writer
    // creates a file at the old path, never overwrite it during rollback.
    let mut backup = NamedTempFile::new_in(path.parent().context(STALE)?)?.into_temp_path();
    fs::rename(path, &backup)?;
    // Leave the moved file intact until the index is published, even when
    // restoration fails because a concurrent edit now occupies its path.
    backup.disable_cleanup(true);
    let publish = || -> Result<()> {
        ensure!(
            stamp(&backup)? == before
                && writable(&backup)? == permissions
                && fs::read(&backup)? == text.as_bytes()
                && fs::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            STALE
        );
        commit(update.lock, update.index)
    };
    if let Err(error) = publish() {
        if let Err(mut failure) = crate::long_path::move_to_new(backup, path) {
            // The same file under a long name does not know this yet.
            failure.path.disable_cleanup(true);
            bail!(
                "Deletion not staged. Could not restore the file. Recover it from {}",
                failure.path.display()
            );
        }
        return Err(error);
    }
    backup.disable_cleanup(false);
    Ok(None)
}
