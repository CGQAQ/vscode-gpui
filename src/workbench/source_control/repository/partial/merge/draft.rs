//! Write a result into the file and leave the conflict in the index.
use super::{
    disk::{Original, check_temp},
    *,
};
use std::fs::Permissions;

pub(in crate::workbench) struct Draft {
    temp: NamedTempFile,
    text: String,
    permissions: Permissions,
}

impl MergeReview {
    pub fn prepare_draft(&self, text: &str) -> Result<Draft> {
        let text = self.styled(text)?;
        self.validate()?;
        let temp = if self.snapshot.disk.is_some() {
            self.snapshot.temp_file(&text)?
        } else {
            let mut temp = crate::document::unnamed(self.path().parent().context(STALE)?)?;
            temp.write_all(text.as_bytes())?;
            temp.as_file().sync_all()?;
            temp
        };
        self.validate()?;
        Ok(Draft {
            permissions: temp.as_file().metadata()?.permissions(),
            temp,
            text,
        })
    }

    /// The file before and after.
    pub fn publish_draft(&self, draft: Draft) -> Result<(FileContents, FileContents)> {
        let snap = &self.snapshot;
        ensure!(
            self.original == Original::read(snap)?
                && (snap.disk.is_none() || self.disk == snap.read_disk()?),
            STALE
        );
        check_temp(&draft.temp, &draft.text, &draft.permissions)?;
        let after = Stamp::new(&draft.temp.as_file().metadata()?);
        if snap.disk.is_some() {
            crate::long_path::persist(draft.temp, self.path())?;
        } else {
            crate::long_path::persist_new(draft.temp, self.path())?;
        }
        Ok((
            FileContents::from_disk(self.disk.clone(), Encoding::Utf8, snap.disk),
            FileContents::from_disk(draft.text, Encoding::Utf8, after),
        ))
    }
}
