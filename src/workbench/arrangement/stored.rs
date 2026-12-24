//! The part of the layout that is the same in every window of a profile.
use super::Alignment;
use anyhow::{Result, ensure};
use std::{
    fs::{self, File},
    path::Path,
};

const FILE: &str = "layout.json";
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stored {
    pub alignment: Alignment,
    /// Where the activity bar was before it was hidden.
    #[serde(skip_serializing_if = "Option::is_none")]
    activity_bar: Option<String>,
    /// Whether the Accounts button is there. It is, unless somebody hid it.
    #[serde(skip_serializing_if = "Option::is_none")]
    accounts: Option<bool>,
}

impl Stored {
    pub fn activity_bar(&self) -> &str {
        match self.activity_bar.as_deref() {
            Some(place @ ("top" | "bottom")) => place,
            _ => "default",
        }
    }

    pub fn set_activity_bar(&mut self, place: &str) {
        self.activity_bar = Some(place.to_owned());
    }

    pub fn accounts(&self) -> bool {
        self.accounts != Some(false)
    }

    pub fn set_accounts(&mut self, shown: bool) {
        self.accounts = (!shown).then_some(false);
    }
}

pub fn read(dir: &Path) -> Result<Stored> {
    match File::open(dir.join(FILE)) {
        Ok(file) => {
            ensure!(
                file.metadata()?.len() <= MAX_BYTES,
                "The layout file is too large"
            );
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

pub fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<Stored> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("layout.lock"),
        "The layout is in use by another window",
    )?;
    // A broken file starts anew.
    let mut state = read(dir).unwrap_or_default();
    change(&mut state);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &state)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_share_the_alignment_and_the_place_of_a_hidden_bar() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(read(dir).unwrap(), Stored::default());
        assert_eq!(Stored::default().activity_bar(), "default");
        change(dir, |state| state.alignment = Alignment::Justify).unwrap();
        change(dir, |state| state.set_activity_bar("top")).unwrap();
        let state = read(dir).unwrap();
        assert_eq!(state.alignment, Alignment::Justify);
        assert_eq!(state.activity_bar(), "top");
        assert!(state.accounts());
        assert!(
            !change(dir, |state| state.set_accounts(false))
                .unwrap()
                .accounts()
        );
        assert!(!read(dir).unwrap().accounts());
        assert!(
            change(dir, |state| state.set_accounts(true))
                .unwrap()
                .accounts()
        );
        // A newer version may store more, or places that this one lacks.
        fs::write(dir.join(FILE), r#"{"activityBar":"middle","other":1}"#).unwrap();
        assert_eq!(read(dir).unwrap().activity_bar(), "default");
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(read(dir).is_err());
        let state = change(dir, |state| state.alignment = Alignment::Left).unwrap();
        assert_eq!(state.alignment, Alignment::Left);
    }
}
