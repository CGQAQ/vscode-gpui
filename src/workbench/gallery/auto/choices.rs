//! Which extensions the user lets update themselves. All workspaces share
//! this, and no project can change it.
use super::kept;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

const FILE: &str = "extension-updates.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Choices {
    /// While updates are off: IDs and publishers that update anyway, and
    /// with a "-" the IDs that don't follow their publisher.
    update: BTreeSet<String>,
    /// While updates are on: IDs that stay as they are.
    keep: BTreeSet<String>,
}

fn publisher(id: &str) -> &str {
    id.split_once('.').map_or(id, |parts| parts.0)
}

impl Choices {
    pub fn follows(&self, publisher: &str) -> bool {
        self.update.contains(&publisher.to_ascii_lowercase())
    }

    /// Whether this one updates itself while updates of all are on or off.
    pub fn wants(&self, on: bool, id: &str) -> bool {
        let id = id.to_ascii_lowercase();
        if on {
            return !self.keep.contains(&id);
        }
        self.update.contains(&id)
            || (self.follows(publisher(&id)) && !self.update.contains(&format!("-{id}")))
    }

    pub fn choose(&mut self, on: bool, id: &str, wanted: bool) {
        let id = id.to_ascii_lowercase();
        if on {
            match wanted {
                true => self.keep.remove(&id),
                false => self.keep.insert(id),
            };
            return;
        }
        let except = format!("-{id}");
        self.update.remove(&id);
        self.update.remove(&except);
        match (self.follows(publisher(&id)), wanted) {
            (false, true) => self.update.insert(id),
            (true, false) => self.update.insert(except),
            _ => false,
        };
    }

    pub fn follow(&mut self, publisher: &str, wanted: bool) {
        let publisher = publisher.to_ascii_lowercase();
        match wanted {
            true => self.update.insert(publisher),
            false => self.update.remove(&publisher),
        };
    }

    pub fn reset(&mut self) {
        self.update.clear();
        self.keep.clear();
    }
}

pub(super) fn load(dir: &Path) -> Result<Choices> {
    kept::load(dir, FILE)
}

pub(super) fn change(dir: &Path, change: impl FnOnce(&mut Choices)) -> Result<Choices> {
    kept::change(dir, FILE, change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn one_extension_differs_from_the_others() {
        let mut choices = Choices::default();
        assert!(choices.wants(true, "Pub.one") && !choices.wants(false, "pub.one"));
        choices.choose(true, "Pub.One", false);
        assert!(!choices.wants(true, "pub.one") && choices.wants(true, "pub.two"));
        choices.choose(true, "pub.one", true);
        assert_eq!(choices, Choices::default());
        choices.choose(false, "pub.one", true);
        assert!(choices.wants(false, "PUB.ONE") && !choices.wants(false, "pub.two"));
        choices.choose(false, "pub.one", false);
        assert_eq!(choices, Choices::default());
    }

    #[test]
    fn a_publisher_brings_all_but_the_excluded_ones() {
        let mut choices = Choices::default();
        choices.follow("Pub", true);
        assert!(choices.follows("pub") && choices.wants(false, "pub.one"));
        assert!(!choices.wants(false, "public.one"));
        choices.choose(false, "pub.one", false);
        assert!(!choices.wants(false, "pub.one") && choices.wants(false, "pub.two"));
        // Chosen again, it only follows its publisher.
        choices.choose(false, "pub.one", true);
        choices.follow("pub", false);
        assert_eq!(choices, Choices::default());
        choices.choose(false, "pub.one", true);
        choices.reset();
        assert_eq!(choices, Choices::default());
    }

    #[test]
    fn two_windows_keep_the_choices_of_each_other() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(load(dir.path())?, Choices::default());
        change(dir.path(), |all| all.choose(false, "a.one", true))?;
        let next = change(dir.path(), |all| all.choose(true, "a.two", false))?;
        assert!(next.wants(false, "a.one") && !next.wants(true, "a.two"));
        assert_eq!(load(dir.path())?, next);
        fs::write(dir.path().join(FILE), "[")?;
        assert!(change(dir.path(), Choices::reset).is_err());
        assert_eq!(fs::read_to_string(dir.path().join(FILE))?, "[");
        Ok(())
    }
}
