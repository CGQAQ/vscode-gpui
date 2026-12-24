//! Which messages stay quiet. All windows share it.
use super::model::{Level, Source};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::Path,
};

const FILE: &str = "notifications.json";
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sender {
    pub label: String,
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Quiet {
    pub do_not_disturb: bool,
    /// Extensions that have sent a message, by their IDs.
    pub sources: BTreeMap<String, Sender>,
    /// Messages that the user does not want to see again.
    pub never: BTreeSet<String>,
}

impl Quiet {
    /// Errors always show up.
    pub fn silences(&self, level: Level, source: Option<&Source>) -> bool {
        level != Level::Error && (self.do_not_disturb || source.is_some_and(|s| self.mutes(s)))
    }

    pub fn mutes(&self, source: &Source) -> bool {
        let sender = source.id.as_ref().and_then(|id| self.sources.get(id));
        sender.is_some_and(|sender| sender.quiet)
    }

    /// Whether a message comes from someone new, or with a new name.
    pub fn is_news(&self, source: &Source) -> bool {
        (source.id.as_ref())
            .is_some_and(|id| self.sources.get(id).is_none_or(|s| s.label != source.label))
    }

    pub fn meet(&mut self, source: &Source) {
        if let Some(id) = &source.id {
            let sender = self.sources.entry(id.clone()).or_default();
            sender.label.clone_from(&source.label);
        }
    }

    /// The ID, the name and whether it is quiet, by name.
    pub fn listed(&self) -> Vec<(&str, &str, bool)> {
        let sources = self.sources.iter();
        let mut list: Vec<_> = sources
            .map(|(id, sender)| (id.as_str(), sender.label.as_str(), sender.quiet))
            .collect();
        list.sort_by_cached_key(|(id, label, _)| (label.to_lowercase(), id.to_owned()));
        list
    }
}

pub fn read(dir: &Path) -> Result<Quiet> {
    match File::open(dir.join(FILE)) {
        Ok(file) => {
            ensure!(
                file.metadata()?.len() <= MAX_BYTES,
                "The file of notification sources is too large"
            );
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Quiet::default()),
        Err(error) => Err(error.into()),
    }
}

pub fn change(dir: &Path, change: impl FnOnce(&mut Quiet)) -> Result<Quiet> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("notifications.lock"),
        "Another window changes the notifications",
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

    fn source(id: &str, label: &str) -> Source {
        Source {
            id: Some(id.into()),
            label: label.into(),
        }
    }

    #[test]
    fn errors_get_through_all_filters() {
        let mut quiet = Quiet::default();
        let git = source("vscode.git", "Git");
        assert!(!quiet.silences(Level::Warning, Some(&git)));
        quiet.meet(&git);
        quiet.sources.get_mut("vscode.git").unwrap().quiet = true;
        assert!(quiet.silences(Level::Warning, Some(&git)));
        assert!(!quiet.silences(Level::Error, Some(&git)));
        assert!(!quiet.silences(Level::Info, Some(&source("a.b", "B"))));
        assert!(!quiet.silences(Level::Info, None));
        quiet.do_not_disturb = true;
        assert!(quiet.silences(Level::Info, None));
        assert!(!quiet.silences(Level::Error, None));
    }

    #[test]
    fn a_source_keeps_its_choice_when_its_name_changes() {
        let mut quiet = Quiet::default();
        let old = source("a.b", "beta");
        assert!(quiet.is_news(&old));
        quiet.meet(&old);
        assert!(!quiet.is_news(&old));
        quiet.sources.get_mut("a.b").unwrap().quiet = true;
        let new = source("a.b", "Zeta");
        assert!(quiet.is_news(&new));
        quiet.meet(&new);
        quiet.meet(&source("x.y", "alpha"));
        assert_eq!(
            quiet.listed(),
            [("x.y", "alpha", false), ("a.b", "Zeta", true)]
        );
        let nameless = Source {
            id: None,
            label: "Extension".into(),
        };
        assert!(!quiet.is_news(&nameless));
        quiet.meet(&nameless);
        assert_eq!(quiet.sources.len(), 2);
    }

    #[test]
    fn windows_share_what_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(read(dir).unwrap(), Quiet::default());
        change(dir, |state| state.do_not_disturb = true).unwrap();
        change(dir, |state| state.meet(&source("a.b", "B"))).unwrap();
        let state = read(dir).unwrap();
        assert!(state.do_not_disturb);
        assert!(state.sources.contains_key("a.b"));
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(read(dir).is_err());
        assert!(!change(dir, |_| {}).unwrap().do_not_disturb);
    }
}
