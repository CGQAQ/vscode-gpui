//! Which versions the user wants of each installed extension. This lies
//! beside the packages, and is no reason to install anything.
use super::*;
use serde::Serialize;
use std::collections::BTreeSet;

const FILE: &str = "channels.json";
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Channels {
    /// Updates of these include pre-releases.
    pre_release: BTreeSet<String>,
    /// The user chose the version of these, so no update comes by itself.
    pinned: BTreeSet<String>,
}

/// What an installation says about later versions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wish {
    /// The next versions of the same kind.
    #[default]
    Next,
    Releases,
    PreReleases,
    /// This version, which is a pre-release or not.
    Exactly(bool),
}

impl Channels {
    pub fn previews(&self, id: &str) -> bool {
        self.pre_release.contains(&id.to_ascii_lowercase())
    }

    pub fn pinned(&self, id: &str) -> bool {
        self.pinned.contains(&id.to_ascii_lowercase())
    }

    pub fn wish(&mut self, id: &str, wish: Wish) {
        let id = id.to_ascii_lowercase();
        let set = |list: &mut BTreeSet<String>, listed: bool| match listed {
            true => list.insert(id.clone()),
            false => list.remove(&id),
        };
        match wish {
            Wish::Next => {}
            Wish::Releases => {
                set(&mut self.pre_release, false);
            }
            Wish::PreReleases => {
                set(&mut self.pre_release, true);
            }
            Wish::Exactly(preview) => {
                set(&mut self.pre_release, preview);
            }
        }
        set(&mut self.pinned, matches!(wish, Wish::Exactly(_)));
    }

    /// Someone turned automatic updates on for it.
    pub fn unpin(&mut self, id: &str) {
        self.pinned.remove(&id.to_ascii_lowercase());
    }

    pub fn forget(&mut self, id: &str) {
        self.wish(id, Wish::Releases);
    }

    /// The same choice about an extension as in another folder.
    fn follow(&mut self, other: &Self, id: &str) {
        let wish = match (other.pinned(id), other.previews(id)) {
            (true, previews) => Wish::Exactly(previews),
            (false, true) => Wish::PreReleases,
            (false, false) => Wish::Releases,
        };
        self.wish(id, wish);
    }
}

pub fn read(dir: &Path) -> Result<Channels> {
    let path = dir.join(FILE);
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Channels::default()),
        other => other?,
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Invalid list of extension versions"
    );
    crate::small_file::read(File::open(path)?.take(MAX_BYTES + 1))
        .context("Cannot read which versions of extensions to use")
}

/// A new profile starts with the same choices.
pub(super) fn copy(from: &Path, to: &Path) -> Result<()> {
    let channels = read(from)?;
    if channels != Channels::default() {
        fs::write(to.join(FILE), serde_json::to_vec(&channels)?)?;
    }
    Ok(())
}

/// These extensions go from one folder to another, with what the user chose.
pub(super) fn pass(from: &Path, to: &Path, ids: &[&str]) -> Result<()> {
    let from = read(from)?;
    change_locked(to, |all| ids.iter().for_each(|id| all.follow(&from, id)))?;
    Ok(())
}

/// Callers hold the install lock.
pub fn change_locked(dir: &Path, change: impl FnOnce(&mut Channels)) -> Result<Channels> {
    let before = read(dir)?;
    let mut next = before.clone();
    change(&mut next);
    if next != before {
        let mut file = NamedTempFile::new_in(dir)?;
        crate::small_file::write(&mut file, &next)?;
        crate::document::replace(file, &dir.join(FILE))?;
    }
    Ok(next)
}

pub fn change(dir: &Path, change: impl FnOnce(&mut Channels)) -> Result<Channels> {
    let _lock = plan::lock(dir)?;
    change_locked(dir, change)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installation_decides_which_updates_come_later() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        assert_eq!(read(dir)?, Channels::default());
        change(dir, |all| all.wish("Pub.Tool", Wish::PreReleases))?;
        let next = change(dir, |all| all.wish("pub.tool", Wish::Next))?;
        assert!(next.previews("PUB.tool") && !next.pinned("pub.tool"));
        let next = change(dir, |all| all.wish("pub.tool", Wish::Exactly(false)))?;
        assert!(!next.previews("pub.tool") && next.pinned("pub.tool"));
        assert_eq!(read(dir)?, next);
        // An update that the user asks for ends the wish for one version.
        let next = change(dir, |all| all.wish("pub.tool", Wish::Next))?;
        assert_eq!(next, Channels::default());
        change(dir, |all| all.wish("pub.tool", Wish::Exactly(true)))?;
        assert!(read(dir)?.previews("pub.tool"));
        assert_eq!(
            change(dir, |all| all.forget("pub.tool"))?,
            Channels::default()
        );
        assert!(list(dir)?.is_empty());
        fs::write(dir.join(FILE), "broken")?;
        assert!(change(dir, |all| all.unpin("pub.tool")).is_err());
        Ok(())
    }
}
