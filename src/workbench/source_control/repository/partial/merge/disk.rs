//! A missing file is distinct from an empty result. Validate permissions and
//! parent identity again at publication, including for index-only decisions.
use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Original {
    directory: PathBuf,
    permissions: Option<Rights>,
}

fn writable(path: &Path) -> Result<Rights> {
    let meta = files::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.rights().readonly,
        "Expected a writable regular file."
    );
    let is_special = meta.rights().mode.is_some_and(|mode| mode & 0o7000 != 0);
    ensure!(
        meta.links() == 1 && !is_special,
        "Refusing to change a hard-linked or special file."
    );
    Ok(meta.rights())
}

impl Original {
    pub(super) fn read(review: &PartialReview) -> Result<Self> {
        let path = &review.change.path;
        review.change.relative()?;
        let parent = path.parent().context(STALE)?;
        ensure!(files::canonicalize(parent)? == parent, STALE);
        let directory = crate::installed::for_workspace(parent)?;
        let permissions = if let Some(before) = review.disk {
            ensure!(stamp(path)? == before, STALE);
            Some(writable(path)?)
        } else {
            ensure!(
                files::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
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

fn file_mode(rights: Rights, executable: bool) -> Rights {
    // Git tracks the executable bit even when the filesystem cannot represent it.
    let Some(mode) = rights.mode else {
        return rights;
    };
    let next = if !executable {
        mode & !0o111
    } else if mode & 0o100 != 0 {
        mode
    } else {
        // Do not grant execute permission to users without read permission.
        mode | ((mode & 0o444) >> 2)
    };
    Rights {
        mode: Some(next),
        ..rights
    }
}

pub(in super::super) struct DiskPlan {
    original: Original,
    pub(in super::super) delete: bool,
    target: Option<Rights>,
    rename: Option<Arc<Rename>>,
}

pub(super) fn check_temp(temp: &Temp, text: &str, rights: Rights) -> Result<()> {
    ensure!(
        writable(temp.path())? == rights && files::read(temp.path())? == text.as_bytes(),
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
            check_temp(temp, text, self.target.context(STALE)?)?;
        }
        if let Some(temp) = &update.rollback {
            check_temp(
                temp,
                update.disk_before.as_deref().context(STALE)?,
                self.original.permissions.context(STALE)?,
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
            if let Some(original) = self.original.permissions {
                let mode = file_mode(original, executable);
                if self.disk != result || mode != original {
                    let temp = self.snapshot.temp_with(&result, mode)?;
                    update.rollback = Some(self.snapshot.temp_file(&self.disk)?);
                    update.replacement = Some((temp, result));
                    plan.target = Some(mode);
                }
            } else {
                let temp = Temp::beside(self.path(), &result, None)?;
                let mode = file_mode(temp.metadata()?.rights(), executable);
                files::set_rights(temp.path(), mode)?;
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
    commit: impl FnOnce(Temp, PathBuf) -> Result<()>,
) -> Published {
    let path = &update.review.change.path;
    let (temp, result) = update.replacement.context(STALE)?;
    let after = stamp(temp.path())?;
    temp.settle(path)?;
    if let Err(error) = commit(update.lock, update.index) {
        ensure!(
            stamp(path)? == after && files::read(path)? == result.as_bytes(),
            "The created file changed. It was not staged or removed."
        );
        files::remove_file(path)
            .context("The created file was not staged. Unable to remove it.")?;
        return Err(error);
    }
    Ok(Some((
        FileContents::default(),
        FileContents::from_disk(result, Encoding::Utf8, Some(after)),
    )))
}

pub(in super::super) fn publish_delete(
    update: Update,
    commit: impl FnOnce(Temp, PathBuf) -> Result<()>,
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
    // Leave the moved file intact until the index is published, even when
    // restoration fails because a concurrent edit now occupies its path.
    let backup = Temp::aside(path)?;
    let publish = || -> Result<()> {
        ensure!(
            stamp(backup.path())? == before
                && writable(backup.path())? == permissions
                && files::read(backup.path())? == text.as_bytes()
                && files::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            STALE
        );
        commit(update.lock, update.index)
    };
    if let Err(error) = publish() {
        if let Err(place) = backup.back(path) {
            bail!(
                "Deletion not staged. Could not restore the file. Recover it from {}",
                remote::label(&place)
            );
        }
        return Err(error);
    }
    backup.discard();
    Ok(None)
}
