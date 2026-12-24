//! What outlasts a restart: the version that ran last, and the reminders.
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const FILE: &str = "updates.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    /// The version that ran last.
    pub version: Option<String>,
    /// When the last reminder of an old version came, in seconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reminded: Option<i64>,
    /// An update closed the app. All windows come back, whatever the settings
    /// say.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub returns: bool,
    /// Why the last update did not start. Nobody has read it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

pub fn load(dir: &Path) -> Stored {
    let text = fs::read(dir.join(FILE)).unwrap_or_default();
    // A broken file only means that a reminder comes again.
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Changes what is stored, and returns what was there before.
pub fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<Stored> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("updates.lock"),
        "The state of updates is busy",
    )?;
    let before = load(dir);
    let mut now = before.clone();
    change(&mut now);
    if now != before {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), &now)?;
        crate::long_path::persist(file, dir.join(FILE))?;
    }
    Ok(before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_returns_what_was_there() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(load(dir.path()), Stored::default());
        let set = |stored: &mut Stored| {
            stored.version = Some("1.2.3".into());
            stored.returns = true;
        };
        assert_eq!(change(dir.path(), set)?, Stored::default());
        let before = change(dir.path(), |stored| stored.returns = false)?;
        assert!(before.returns);
        assert_eq!(before.version.as_deref(), Some("1.2.3"));
        let text = fs::read_to_string(dir.path().join(FILE))?;
        assert_eq!(text, "{\"version\":\"1.2.3\"}");
        fs::write(dir.path().join(FILE), "[")?;
        assert_eq!(load(dir.path()), Stored::default());
        Ok(())
    }
}
