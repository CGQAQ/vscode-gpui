//! The files that were open, newest first, and the commands that ran.
use anyhow::{Result, ensure};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

const MOST_FILES: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Visit {
    File(PathBuf),
    /// A tab that nothing opens again once it is closed.
    Tab(String),
}

#[derive(Default)]
pub struct Opened(Vec<Visit>);

impl Opened {
    pub fn add(&mut self, visit: Visit) {
        if self.0.first() != Some(&visit) {
            self.0.retain(|old| *old != visit);
            self.0.insert(0, visit);
            self.0.truncate(MOST_FILES);
        }
    }

    pub fn remove(&mut self, visit: &Visit) {
        self.0.retain(|old| old != visit);
    }

    /// Follow a renamed file or folder, or forget a deleted one.
    pub fn remap(&mut self, old: &Path, new: Option<&Path>) {
        let visits = std::mem::take(&mut self.0);
        for visit in visits {
            let next = match &visit {
                Visit::File(path) => match (path.strip_prefix(old), new) {
                    (Ok(rest), Some(new)) if rest.as_os_str().is_empty() => {
                        Visit::File(new.to_owned())
                    }
                    (Ok(rest), Some(new)) => Visit::File(new.join(rest)),
                    (Ok(_), None) => continue,
                    (Err(_), _) => visit,
                },
                Visit::Tab(_) => visit,
            };
            if !self.0.contains(&next) {
                self.0.push(next);
            }
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &Visit> {
        self.0.iter()
    }

    /// What a later session can use.
    pub fn files(&self) -> Vec<PathBuf> {
        let file = |visit: &Visit| match visit {
            Visit::File(path) if path.to_str().is_some() => Some(path.clone()),
            _ => None,
        };
        self.0.iter().filter_map(file).collect()
    }

    /// Files of an earlier session come after those of this one.
    pub fn recall(&mut self, files: Vec<PathBuf>) {
        for path in files.into_iter().filter(|path| path.is_absolute()) {
            let visit = Visit::File(path);
            if self.0.len() < MOST_FILES && !self.0.contains(&visit) {
                self.0.push(visit);
            }
        }
    }
}

const FILE: &str = "quick-open.json";
const MAX_BYTES: u64 = 256 * 1024;
const MOST_COMMANDS: usize = 1_000;

/// What all windows of a profile share.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stored {
    /// The commands that ran, newest first.
    pub commands: Vec<String>,
    /// `::0` is the first character.
    pub zero_offset: bool,
    /// The list is in the middle of the window.
    pub centered: bool,
    /// The simple file dialog leaves out names like `.git`.
    pub hide_dots: bool,
    /// Where the last download went.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloads: Option<PathBuf>,
}

pub fn stored(dir: &Path) -> Result<Stored> {
    match File::open(dir.join(FILE)) {
        Ok(file) => {
            let size = file.metadata()?.len();
            ensure!(size <= MAX_BYTES, "The Quick Open history is too large");
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

pub fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<Stored> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("quick-open.lock"),
        "The Quick Open history is busy",
    )?;
    // Another window may have run a command. A broken file starts anew.
    let mut state = stored(dir).unwrap_or_default();
    change(&mut state);
    state.commands.truncate(MOST_COMMANDS);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &state)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(state)
}

pub fn used(ids: &mut Vec<String>, id: &str) {
    ids.retain(|old| old != id);
    ids.insert(0, id.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:\\work" } else { "/work" })
    }

    fn file(name: &str) -> Visit {
        Visit::File(root().join(name))
    }

    fn opened(names: &[&str]) -> Opened {
        let mut opened = Opened::default();
        for name in names.iter().rev() {
            opened.add(file(name));
        }
        opened
    }

    #[test]
    fn files_move_to_the_front_and_follow_renames() {
        let mut list = opened(&["a.rs", "src/b.rs", "src/c.rs"]);
        list.add(file("src/c.rs"));
        list.add(Visit::Tab("7".into()));
        list.add(file("src/c.rs"));
        let expected = [file("src/c.rs"), Visit::Tab("7".into()), file("a.rs")];
        assert_eq!(list.0[..3], expected);
        assert_eq!(list.files().len(), 3);
        list.remap(&root().join("src"), Some(&root().join("lib")));
        assert_eq!(list.0[0], file("lib/c.rs"));
        assert_eq!(list.0[3], file("lib/b.rs"));
        // A file that takes the place of another stays once.
        list.remap(&root().join("lib/b.rs"), Some(&root().join("a.rs")));
        assert_eq!(list.0.len(), 3);
        list.remap(&root().join("lib"), None);
        assert_eq!(list.0, [Visit::Tab("7".into()), file("a.rs")]);
        list.remove(&file("a.rs"));
        assert!(list.files().is_empty());
    }

    #[test]
    fn an_earlier_session_comes_last_and_the_list_has_an_end() {
        let mut list = opened(&["a.rs", "b.rs"]);
        list.recall(vec![root().join("b.rs"), root().join("c.rs"), "x".into()]);
        assert_eq!(list.0, [file("a.rs"), file("b.rs"), file("c.rs")]);
        for ix in 0..300 {
            list.add(file(&format!("{ix}")));
        }
        assert_eq!(list.0.len(), MOST_FILES);
        assert_eq!(list.0[0], file("299"));
    }

    #[test]
    fn windows_share_the_commands_and_the_choices() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(stored(dir).unwrap(), Stored::default());
        for id in ["one", "two", "three", "one"] {
            change(dir, |state| used(&mut state.commands, id)).unwrap();
        }
        change(dir, |state| state.zero_offset = true).unwrap();
        let state = stored(dir).unwrap();
        assert_eq!(state.commands, ["one", "three", "two"]);
        assert!(state.zero_offset && !state.centered);
        // A newer version may store more.
        fs::write(dir.join(FILE), r#"{"commands":["a"],"other":1}"#).unwrap();
        assert_eq!(stored(dir).unwrap().commands, ["a"]);
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(stored(dir).is_err());
        let state = change(dir, |state| used(&mut state.commands, "b"));
        assert_eq!(state.unwrap().commands, ["b"]);
    }
}
