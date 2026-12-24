//! The levels that logs have when the app starts, for everything and for
//! single extensions. The extension host reads the same file.
use super::{INFO, entries::NAMES};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

const FILE: &str = "log-levels.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Defaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    extensions: BTreeMap<String, String>,
}

/// The number of a level, by its name.
pub(super) fn number(name: &str) -> Option<usize> {
    NAMES.iter().position(|other| *other == name)
}

impl Defaults {
    pub fn read(profile: &Path) -> Self {
        let text = fs::read_to_string(profile.join(FILE)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// The level for an extension, or for everything else without one.
    pub fn level(&self, extension: Option<&str>) -> usize {
        let own = extension.and_then(|id| self.extensions.get(&id.to_lowercase()));
        let name = own.or(self.default.as_ref());
        name.and_then(|name| number(name)).unwrap_or(INFO)
    }

    pub fn set(&mut self, extension: Option<&str>, level: usize) {
        let name = NAMES[level].to_owned();
        match extension {
            Some(id) => {
                self.extensions.insert(id.to_lowercase(), name);
            }
            None => self.default = Some(name),
        }
    }

    pub fn write(&self, profile: &Path) -> anyhow::Result<()> {
        fs::create_dir_all(profile)?;
        let text = serde_json::to_string_pretty(self)? + "\n";
        Ok(fs::write(profile.join(FILE), text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extension_can_differ_from_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let mut levels = Defaults::read(dir.path());
        assert_eq!(levels, Defaults::default());
        assert_eq!(levels.level(Some("me.tools")), INFO);
        levels.set(None, 4);
        levels.set(Some("Me.Tools"), 1);
        levels.write(dir.path()).unwrap();
        let levels = Defaults::read(dir.path());
        assert_eq!((levels.level(None), levels.level(Some("me.other"))), (4, 4));
        assert_eq!(levels.level(Some("me.tools")), 1);
        fs::write(dir.path().join(FILE), r#"{"default":"loud"}"#).unwrap();
        assert_eq!(Defaults::read(dir.path()).level(None), INFO);
    }
}
