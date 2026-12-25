//! Write a result into the file and leave the conflict in the index.
use super::{
    disk::{Original, check_temp},
    *,
};

pub(in crate::workbench) struct Draft {
    temp: Temp,
    text: String,
    rights: Rights,
}

impl MergeReview {
    pub fn prepare_draft(&self, text: &str) -> Result<Draft> {
        let text = self.styled(text)?;
        self.validate()?;
        let temp = if self.snapshot.disk.is_some() {
            self.snapshot.temp_file(&text)?
        } else {
            Temp::beside(self.path(), &text, None)?
        };
        self.validate()?;
        Ok(Draft {
            rights: temp.metadata()?.rights(),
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
        check_temp(&draft.temp, &draft.text, draft.rights)?;
        let after = draft.temp.metadata()?.stamp();
        if snap.disk.is_some() {
            draft.temp.replace(self.path())?;
        } else {
            draft.temp.settle(self.path())?;
        }
        Ok((
            FileContents::from_disk(self.disk.clone(), Encoding::Utf8, snap.disk),
            FileContents::from_disk(draft.text, Encoding::Utf8, after),
        ))
    }
}
