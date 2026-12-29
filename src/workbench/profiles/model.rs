//! The list of profiles and which folders use them. Every process reads and
//! changes the same file.
use super::recent::Entry;
use crate::profile_lock::ProfileLock;
use crate::workbench::locale::{phrase, say};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

pub(in crate::workbench) const DEFAULT: &str = "__default__profile__";
const FILE: &str = "profiles.json";
const IN_USE: &str = "in-use.lock";
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_FOLDERS: usize = 4000;

/// What a profile has of its own. Everything else comes from Default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Part {
    Settings,
    Keys,
    Snippets,
    Tasks,
    Extensions,
}

pub(in crate::workbench) const PARTS: usize = 5;

impl Part {
    pub const ALL: [Self; PARTS] = [
        Self::Settings,
        Self::Keys,
        Self::Snippets,
        Self::Tasks,
        Self::Extensions,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Settings => say("Settings"),
            Self::Keys => say("Keyboard Shortcuts"),
            Self::Snippets => say("Snippets"),
            Self::Tasks => say("Tasks"),
            Self::Extensions => say("Extensions"),
        }
    }

    /// Its file, or the folder with its files.
    pub fn file(self) -> &'static str {
        match self {
            Self::Settings => "settings.json",
            Self::Keys => "keybindings.json",
            Self::Snippets => "snippets",
            Self::Tasks => "tasks.json",
            Self::Extensions => "extensions",
        }
    }
}

/// The parts that a profile takes from the default one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workbench) struct Shared {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    settings: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keybindings: bool,
    // Profiles from before they had these shared them, and still do.
    #[serde(default = "yes")]
    snippets: bool,
    #[serde(default = "yes")]
    tasks: bool,
    #[serde(default = "yes")]
    extensions: bool,
}

fn yes() -> bool {
    true
}

impl Shared {
    pub fn has(self, part: Part) -> bool {
        match part {
            Part::Settings => self.settings,
            Part::Keys => self.keybindings,
            Part::Snippets => self.snippets,
            Part::Tasks => self.tasks,
            Part::Extensions => self.extensions,
        }
    }

    pub fn set(&mut self, part: Part, on: bool) {
        match part {
            Part::Settings => self.settings = on,
            Part::Keys => self.keybindings = on,
            Part::Snippets => self.snippets = on,
            Part::Tasks => self.tasks = on,
            Part::Extensions => self.extensions = on,
        }
    }

    fn everything(self) -> bool {
        Part::ALL.into_iter().all(|part| self.has(part))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Profile {
    pub id: String,
    pub name: String,
    /// The name of a codicon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, rename = "useDefaultFlags")]
    pub shared: Shared,
    /// It goes away with its last window.
    #[serde(skip)]
    pub temporary: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: DEFAULT.into(),
            name: "Default".into(),
            icon: None,
            shared: Shared::default(),
            temporary: false,
        }
    }
}

impl Profile {
    pub fn new(name: &str, icon: Option<String>, shared: Shared) -> Self {
        Self {
            id: super::windows::window_id(),
            name: name.trim().into(),
            icon,
            shared,
            temporary: false,
        }
    }

    pub fn is_default(&self) -> bool {
        self.id == DEFAULT
    }

    /// The folder with the profile's own files.
    pub fn folder(&self, data: &Path) -> PathBuf {
        if self.is_default() {
            data.into()
        } else {
            home(data).join(&self.id)
        }
    }

    pub fn file(&self, data: &Path, part: Part) -> PathBuf {
        let folder = if self.shared.has(part) {
            data.into()
        } else {
            self.folder(data)
        };
        folder.join(part.file())
    }

    /// The folder with what extensions store in this profile. A profile from
    /// before there was one gets it from the extension host.
    pub fn state(&self, data: &Path) -> PathBuf {
        self.folder(data).join("state")
    }

    fn valid(&self) -> bool {
        folder_name(&self.id) && !self.name.trim().is_empty() && self.name.len() <= 1024
    }
}

fn home(data: &Path) -> PathBuf {
    data.join("profiles")
}

pub(super) fn list(data: &Path) -> PathBuf {
    home(data).join(FILE)
}

fn folder_name(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Use {
    folder: Entry,
    profile: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Registry {
    #[serde(default)]
    profiles: Vec<Profile>,
    #[serde(default)]
    folders: Vec<Use>,
}

impl Registry {
    /// The default profile comes first, the others in the order they were made.
    pub fn all(&self) -> Vec<Profile> {
        std::iter::once(Profile::default())
            .chain(self.profiles.iter().cloned())
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Profile> {
        if id == DEFAULT {
            return Some(Profile::default());
        }
        self.profiles.iter().find(|p| p.id == id).cloned()
    }

    pub fn named(&self, name: &str) -> Option<Profile> {
        self.all().into_iter().find(|p| p.name == name)
    }

    /// Why a profile can't be like this.
    pub fn problem(&self, name: &str, shared: Shared, own: Option<&str>) -> Option<String> {
        let name = name.trim();
        let taken = |p: &Profile| p.name == name && Some(p.id.as_str()) != own;
        if name.is_empty() {
            return Some(say("Profile name is required and must be a non-empty value.").into());
        }
        if self.all().iter().any(taken) {
            return Some(phrase(&format!("Profile with name {name} already exists.")).into_owned());
        }
        shared
            .everything()
            .then(|| "The profile should contain at least one configuration.".into())
    }

    pub fn add(&mut self, profile: Profile) -> Result<()> {
        if let Some(problem) = self.problem(&profile.name, profile.shared, None) {
            anyhow::bail!(problem);
        }
        ensure!(
            profile.valid() && !profile.temporary,
            "Invalid profile name."
        );
        self.profiles.push(profile);
        Ok(())
    }

    pub fn change(&mut self, profile: Profile) -> Result<()> {
        ensure!(!profile.is_default(), "Cannot rename the default profile");
        if let Some(problem) = self.problem(&profile.name, profile.shared, Some(&profile.id)) {
            anyhow::bail!(problem);
        }
        ensure!(profile.valid(), "Invalid profile name.");
        let old = self.profiles.iter_mut().find(|p| p.id == profile.id);
        let old = old.with_context(|| format!("Profile '{}' does not exist", profile.name))?;
        *old = profile;
        Ok(())
    }

    /// Its folders have no profile then.
    pub fn remove(&mut self, id: &str) -> Result<()> {
        ensure!(id != DEFAULT, "Cannot delete the default profile");
        self.profiles.retain(|p| p.id != id);
        self.folders.retain(|used| used.profile != id);
        Ok(())
    }

    /// The profile of a folder or a workspace.
    pub fn of(&self, folder: &Entry) -> Option<Profile> {
        let used = self.folders.iter().find(|used| used.folder == *folder)?;
        self.get(&used.profile)
    }

    /// The folders and workspaces that use a profile.
    pub fn folders(&self, id: &str) -> impl Iterator<Item = &Entry> {
        let used = self.folders.iter().filter(move |used| used.profile == id);
        used.map(|used| &used.folder)
    }

    pub fn associate(&mut self, folder: Entry, id: &str) {
        match self.folders.iter_mut().find(|used| used.folder == folder) {
            Some(used) if used.profile == id => {}
            Some(used) => used.profile = id.into(),
            None => self.folders.push(Use {
                folder,
                profile: id.into(),
            }),
        }
        // Forget the oldest ones that Default takes anyway.
        let mut excess = self.folders.len().saturating_sub(MAX_FOLDERS);
        self.folders.retain(|used| {
            let drop = excess > 0 && used.profile == DEFAULT;
            excess -= usize::from(drop);
            !drop
        });
    }

    pub fn forget(&mut self, folder: &Entry) {
        self.folders.retain(|used| used.folder != *folder);
    }

    pub fn reset(&mut self) {
        self.folders.clear();
    }

    fn repair(&mut self) {
        let mut seen = vec![Profile::default()];
        self.profiles.retain(|p| {
            let fine = p.valid() && !seen.iter().any(|old| old.id == p.id || old.name == p.name);
            if fine {
                seen.push(p.clone());
            }
            fine
        });
        self.folders.retain(|used| {
            used.folder.valid() && seen.iter().any(|profile| profile.id == used.profile)
        });
    }
}

pub(in crate::workbench) fn load(data: &Path) -> Result<Registry> {
    let path = list(data);
    let text = match fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(error) => return Err(error.into()),
        Ok(meta) => {
            ensure!(
                meta.len() <= MAX_BYTES as u64,
                "The list of profiles is too large"
            );
            fs::read(&path)?
        }
    };
    let mut registry: Registry =
        serde_json::from_slice(&text).context("Cannot read the list of profiles")?;
    registry.repair();
    Ok(registry)
}

/// Change the list as it is on disk now.
pub(in crate::workbench) fn edit<T>(
    data: &Path,
    change: impl FnOnce(&mut Registry) -> Result<T>,
) -> Result<T> {
    let home = home(data);
    fs::create_dir_all(&home)?;
    let mut tries = 0;
    let _lock = loop {
        match ProfileLock::acquire(home.join("profiles.lock"), "The list of profiles is in use") {
            Ok(lock) => break lock,
            Err(error) if tries == 50 => return Err(error),
            Err(_) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let mut registry = load(data)?;
    let before = registry.clone();
    let result = change(&mut registry)?;
    if registry != before {
        let bytes = serde_json::to_vec_pretty(&registry)?;
        ensure!(
            bytes.len() <= MAX_BYTES,
            "The list of profiles is too large"
        );
        let mut file = tempfile::NamedTempFile::new_in(&home)?;
        std::io::Write::write_all(file.as_file_mut(), &bytes)?;
        crate::document::replace(file, &list(data))?;
    }
    Ok(result)
}

/// Delete the files of one profile.
pub(super) fn discard(data: &Path, id: &str) -> Result<()> {
    ensure!(folder_name(id), "Not the folder of a profile");
    let path = home(data).join(id);
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(meta) => {
            ensure!(meta.is_dir(), "{} is not a folder", path.display());
            Ok(fs::remove_dir_all(path)?)
        }
    }
}

/// Delete the folders that no profile has. Returns how many.
pub(super) fn clean_up(data: &Path) -> Result<usize> {
    // No other window adds a profile in the meantime.
    edit(data, |registry| {
        let mut found = 0;
        for item in fs::read_dir(home(data))? {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            if !item.file_type()?.is_dir() || !folder_name(&name) || registry.get(&name).is_some() {
                continue;
            }
            let lock = item.path().join(IN_USE);
            if lock.exists() && ProfileLock::acquire(&lock, "In use").is_err() {
                continue;
            }
            discard(data, &name)?;
            found += 1;
        }
        Ok(found)
    })
}

/// A profile that goes away with its last window.
pub(super) struct Temporary {
    pub profile: Profile,
    /// Every window with the profile has a copy.
    pub life: Rc<()>,
    lock: ProfileLock,
}

impl Temporary {
    pub fn new(data: &Path, others: &[Self]) -> Result<Self> {
        let number = |name: &str| name.strip_prefix("Temp ")?.parse::<u64>().ok();
        let last = others.iter().filter_map(|t| number(&t.profile.name)).max();
        let profile = Profile {
            temporary: true,
            ..Profile::new(
                &format!("Temp {}", last.unwrap_or(0) + 1),
                None,
                Shared::default(),
            )
        };
        let folder = profile.folder(data);
        fs::create_dir_all(profile.state(data))?;
        let lock = ProfileLock::acquire(folder.join(IN_USE), "In use")?;
        Ok(Self {
            profile,
            life: Rc::new(()),
            lock,
        })
    }

    pub fn discard(self, data: &Path) -> Result<()> {
        drop(self.lock);
        discard(data, &self.profile.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(parts: &[Part]) -> Shared {
        let mut shared = Shared::default();
        parts.iter().for_each(|&part| shared.set(part, true));
        shared
    }

    #[test]
    fn names_and_contents_are_checked_as_in_vs_code() -> Result<()> {
        let mut registry = Registry::default();
        let rust = Profile::new(" Rust ", None, Shared::default());
        assert_eq!(rust.name, "Rust");
        registry.add(rust.clone())?;
        let problem = |name, parts: &[Part], own| registry.problem(name, shared(parts), own);
        assert_eq!(
            problem(" ", &[], None).as_deref(),
            Some("Profile name is required and must be a non-empty value.")
        );
        assert_eq!(
            problem("Rust", &[], None).as_deref(),
            Some("Profile with name Rust already exists.")
        );
        assert!(problem("Default", &[], None).is_some());
        assert_eq!(
            problem("Go", &Part::ALL, None).as_deref(),
            Some("The profile should contain at least one configuration.")
        );
        assert_eq!(problem("Rust", &[Part::Keys], Some(&rust.id)), None);
        assert!(registry.change(Profile::default()).is_err());
        assert!(registry.remove(DEFAULT).is_err());
        registry.change(Profile {
            name: "Rust 2".into(),
            ..rust.clone()
        })?;
        assert_eq!(registry.get(&rust.id).unwrap().name, "Rust 2");
        assert!(registry.named("Rust").is_none());
        Ok(())
    }

    #[test]
    fn a_folder_has_one_profile() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let folder = |name: &str| Entry::Folder(temp.path().join(name));
        let mut registry = Registry::default();
        let profile = Profile::new("Rust", None, Shared::default());
        registry.add(profile.clone())?;
        registry.associate(folder("a"), &profile.id);
        registry.associate(folder("b"), DEFAULT);
        assert_eq!(registry.of(&folder("a")), Some(profile.clone()));
        assert_eq!(registry.of(&folder("b")), Some(Profile::default()));
        assert_eq!(registry.of(&folder("c")), None);
        registry.associate(folder("a"), DEFAULT);
        assert_eq!(registry.folders(&profile.id).count(), 0);
        registry.associate(folder("b"), &profile.id);
        registry.remove(&profile.id)?;
        assert_eq!(registry.of(&folder("b")), None);
        registry.reset();
        assert_eq!(registry.of(&folder("a")), None);

        registry.add(profile.clone())?;
        registry.associate(folder("own"), &profile.id);
        for ix in 0..MAX_FOLDERS {
            registry.associate(folder(&ix.to_string()), DEFAULT);
        }
        assert_eq!(registry.folders.len(), MAX_FOLDERS);
        assert_eq!(registry.of(&folder("own")), Some(profile));
        assert_eq!(registry.of(&folder("0")), None);
        Ok(())
    }

    #[test]
    fn older_profiles_keep_what_they_took_from_default() -> Result<()> {
        let parts = |shared: &str| -> Result<_> {
            let shared: Shared = serde_json::from_str(shared)?;
            Ok(Part::ALL.map(|part| shared.has(part)))
        };
        assert_eq!(parts("{}")?, [false, false, true, true, true]);
        assert_eq!(
            parts(r#"{"keybindings":true}"#)?,
            [false, true, true, true, true]
        );
        for own in [&[][..], &[Part::Snippets], &[Part::Settings, Part::Tasks]] {
            let text = serde_json::to_string(&shared(own))?;
            assert_eq!(serde_json::from_str::<Shared>(&text)?, shared(own));
        }
        Ok(())
    }

    #[test]
    fn the_list_survives_and_leaves_out_damaged_rows() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        assert_eq!(load(data)?, Registry::default());
        let icon = Some("rocket".to_owned());
        let profile = Profile::new("Rust", icon, shared(&[Part::Keys]));
        edit(data, |list| list.add(profile.clone()))?;
        let found = load(data)?;
        assert_eq!(found.all(), [Profile::default(), profile.clone()]);
        assert_eq!(
            profile.file(data, Part::Keys),
            data.join("keybindings.json")
        );
        let own = home(data).join(&profile.id);
        assert_eq!(
            profile.file(data, Part::Settings),
            own.join("settings.json")
        );

        // A failed change leaves the file alone.
        assert!(edit(data, |list| list.add(profile.clone())).is_err());
        assert_eq!(load(data)?, found);

        let file = list(data);
        let good = serde_json::to_value(&profile)?;
        let list = serde_json::json!({"profiles":[
            good, good, {"id":"../../x","name":"Up"}, {"id":"ab","name":" "}
        ], "folders":[{"folder":{"Folder":"relative"},"profile":profile.id}]});
        fs::write(&file, list.to_string())?;
        assert_eq!(load(data)?.all(), [Profile::default(), profile]);
        assert!(load(data)?.folders.is_empty());
        fs::write(&file, "{")?;
        assert!(load(data).is_err());
        assert!(edit(data, |_| Ok(())).is_err());
        assert_eq!(fs::read(&file)?, b"{");
        Ok(())
    }

    #[test]
    fn only_folders_without_a_profile_are_cleaned_up() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let profile = Profile::new("Rust", None, Shared::default());
        edit(data, |list| list.add(profile.clone()))?;
        for name in [&profile.id, "abc123", "my backup"] {
            fs::create_dir_all(home(data).join(name))?;
            fs::write(home(data).join(name).join("settings.json"), "{}")?;
        }
        let first = Temporary::new(data, &[])?;
        assert_eq!(first.profile.name, "Temp 1");
        let second = Temporary::new(data, std::slice::from_ref(&first))?;
        assert_eq!(second.profile.name, "Temp 2");
        assert_eq!(clean_up(data)?, 1);
        assert!(!home(data).join("abc123").exists());
        for name in [&profile.id, &first.profile.id, "my backup"] {
            assert!(home(data).join(name).is_dir(), "{name}");
        }
        let folder = first.profile.folder(data);
        first.discard(data)?;
        assert!(!folder.exists());
        assert!(discard(data, "my backup").is_err());
        assert!(discard(data, DEFAULT).is_err());
        drop(second);
        assert_eq!(clean_up(data)?, 1);
        Ok(())
    }
}
