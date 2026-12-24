//! Only VSIX copies and explicit disablement belong to an extension profile.
//! Workspace trust, storage, settings, session data and credentials never move.
//! Each workspace approves an exact snapshot, not future profile edits.
//! Profiles with their own settings can have a set too. The user chooses such
//! a profile for a folder, so its set needs no further approval, as in VS Code.
use super::*;
use crate::{profile_lock::ProfileLock, workspace::operations::open_config};
use anyhow::bail;
use enablement::Disabled;
use serde::Serialize;
use std::{collections::BTreeMap, io::Write};
use tempfile::TempDir;

const LIMIT: u64 = 1024 * 1024;
const CHANGED: &str = "The extension profile changed. Select it again to review its packages.";
pub const DEFAULT: &str = "Workspace Only";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub version: String,
    pub hash: String,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub(super) packages: BTreeMap<String, Package>,
    pub(super) disabled: Disabled,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    name: String,
    snapshot: Snapshot,
}

/// The extensions of a profile that has its own settings.
#[derive(Clone)]
struct Own {
    name: String,
    dir: PathBuf,
}

/// The profile can get another name.
impl PartialEq for Own {
    fn eq(&self, other: &Self) -> bool {
        self.dir == other.dir
    }
}

impl Eq for Own {}

/// Whose extensions a window has.
#[derive(Clone, Default, PartialEq, Eq)]
enum Set {
    #[default]
    Workspace,
    Named(Approval),
    Own(Own),
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Selection(Set);

fn parent(workspace: &Path) -> Result<&Path> {
    workspace
        .parent()
        .context("Missing private profile directory")
}

pub(super) fn folder(path: &Path) -> Result<bool> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_dir(),
        "Expected an unlinked extension profile directory"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected extension profile link"
        );
    }
    Ok(true)
}

fn key(name: &str) -> Result<String> {
    ensure!(
        !name.is_empty()
            && name.len() <= 96
            && name.trim() == name
            && name.chars().any(char::is_alphanumeric)
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " _-.".contains(c))
            && !name.eq_ignore_ascii_case(DEFAULT),
        "Use a unique profile name with letters, numbers, spaces, periods, underscores or hyphens."
    );
    Ok(format!(
        "{:x}",
        Sha256::digest(name.to_lowercase().as_bytes())
    ))
}

fn catalog(workspace: &Path) -> Result<PathBuf> {
    let root = parent(workspace)?;
    folder(root)?;
    let path = root.join("extension-profiles");
    folder(&path)?;
    Ok(path)
}

fn check_name(path: &Path, name: &str) -> Result<()> {
    ensure!(folder(path)?, "Missing extension profile {name}");
    let mut label = String::new();
    open_config(path, &path.join("name"))?
        .take(97)
        .read_to_string(&mut label)?;
    ensure!(label == name, "Extension profile name changed");
    Ok(())
}

fn named(workspace: &Path, name: &str) -> Result<PathBuf> {
    let path = catalog(workspace)?.join(key(name)?);
    check_name(&path, name)?;
    Ok(path)
}

pub fn names(workspace: &Path) -> Result<Vec<String>> {
    let dir = catalog(workspace)?;
    let mut names = Vec::new();
    if folder(&dir)? {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let filename = entry.file_name();
            if filename.len() != 64 || !entry.file_type()?.is_dir() {
                continue;
            }
            let path = entry.path();
            if !folder(&path)? {
                continue;
            }
            let mut name = String::new();
            open_config(&path, &path.join("name"))?
                .take(97)
                .read_to_string(&mut name)?;
            ensure!(
                filename == std::ffi::OsStr::new(&key(&name)?),
                "Invalid extension profile label"
            );
            names.push(name);
        }
    }
    names.sort_by_key(|name| name.to_lowercase());
    Ok(names)
}

// Hash the same stream we copy. The host extracts only these private copies,
// so replacing a shared archive after verification cannot affect startup.
pub(super) fn digest(path: &Path, mut out: impl Write) -> Result<String> {
    let mut input = open_config(parent(path)?, path)?.take(vsix::MAX_ARCHIVE + 1);
    let mut hash = Sha256::new();
    let mut len = 0;
    let mut chunk = [0u8; 65536];
    loop {
        let count = input.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        len += count as u64;
        ensure!(len <= vsix::MAX_ARCHIVE, "VSIX exceeds 512 MiB");
        hash.update(&chunk[..count]);
        out.write_all(&chunk[..count])?;
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn identity(path: &Path) -> Result<String> {
    plan::identity(
        path.file_stem()
            .and_then(|s| s.to_str())
            .context("Invalid VSIX file name")?,
    )
}

fn record(path: &Path) -> Result<(String, String)> {
    let m = details::manifest(path)?;
    let id = plan::identity(&format!("{}.{}", m.publisher, m.name))?;
    ensure!(
        m.version.len() <= 128 && semver::Version::parse(&m.version).is_ok(),
        "Invalid extension version"
    );
    Ok((id, m.version))
}

impl Snapshot {
    pub(super) fn capture(dir: &Path) -> Result<Self> {
        folder(dir)?;
        let mut packages = BTreeMap::new();
        for path in list(dir)? {
            let hash = digest(&path, io::sink())?;
            let (id, version) = record(&path)?;
            ensure!(
                identity(&path)? == id && !packages.contains_key(&id),
                "Unexpected installed extension ID"
            );
            packages.insert(id, Package { version, hash });
        }
        Ok(Self {
            packages,
            disabled: enablement::read(dir)?,
        })
    }

    pub fn summary(&self) -> String {
        if self.packages.is_empty() {
            return "No installed extensions".into();
        }
        self.packages
            .iter()
            .map(|(id, package)| {
                let state = if self.disabled.contains(id) {
                    "Disabled"
                } else {
                    "Enabled"
                };
                format!(
                    "{id} {} · {state} · SHA-256 {}…",
                    package.version,
                    package.hash.get(..12).unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn verified_copies(&self, paths: &[PathBuf]) -> Result<Vec<NamedTempFile>> {
        ensure!(self.packages.len() == paths.len(), "{CHANGED}");
        let mut expected = self.packages.clone();
        let mut files = Vec::new();
        for path in paths {
            let mut file = NamedTempFile::new()?;
            let hash = digest(path, &mut file)?;
            let (id, version) = record(file.path())?;
            ensure!(
                expected.remove(&id) == Some(Package { version, hash }),
                "{CHANGED}"
            );
            files.push(file);
        }
        ensure!(expected.is_empty(), "{CHANGED}");
        Ok(files)
    }
}

impl Selection {
    /// The set of a profile with its own settings, in a folder of that profile.
    pub fn of_profile(name: &str, dir: PathBuf) -> Self {
        Self(Set::Own(Own {
            name: name.to_owned(),
            dir,
        }))
    }

    pub fn scope(&self) -> String {
        match &self.0 {
            Set::Workspace => "this workspace".to_owned(),
            Set::Named(set) => format!("extension profile “{}”", set.name),
            Set::Own(set) => format!("profile “{}”", set.name),
        }
    }
    /// The name of a set that several workspaces share.
    pub fn name(&self) -> Option<&str> {
        match &self.0 {
            Set::Workspace => None,
            Set::Named(set) => Some(&set.name),
            Set::Own(set) => Some(&set.name),
        }
    }
    pub fn is_of_profile(&self) -> bool {
        matches!(self.0, Set::Own(_))
    }
    pub fn approved(&self) -> Option<&Snapshot> {
        match &self.0 {
            Set::Named(set) => Some(&set.snapshot),
            _ => None,
        }
    }
    pub(super) fn approved_mut(&mut self) -> Option<&mut Snapshot> {
        match &mut self.0 {
            Set::Named(set) => Some(&mut set.snapshot),
            _ => None,
        }
    }

    pub fn read(workspace: &Path) -> Result<Self> {
        let path = workspace.with_extension("extension-profile");
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            meta.is_file() && meta.len() <= LIMIT,
            "Invalid extension profile selection"
        );
        let approval: Approval =
            crate::small_file::read(open_config(parent(workspace)?, &path)?.take(LIMIT + 1))?;
        key(&approval.name)?;
        Ok(Self(Set::Named(approval)))
    }

    /// Whether the workspace still has this set.
    fn is_current(&self, workspace: &Path) -> Result<bool> {
        // Windows follow the profile of their folder by themselves.
        Ok(self.is_of_profile() || Self::read(workspace)? == *self)
    }

    pub fn lock(&self, workspace: &Path) -> Result<ProfileLock> {
        let place = match &self.0 {
            Set::Own(set) => &set.dir,
            _ => workspace,
        };
        let root = parent(place)?;
        fs::create_dir_all(root)?;
        folder(root)?;
        let guard = ProfileLock::acquire(
            place.with_extension("extensions-lock"),
            "Another window is changing these extensions",
        )?;
        ensure!(
            self.is_current(workspace)?,
            "Extension profile selection changed. Reopen this workspace."
        );
        Ok(guard)
    }

    // Callers hold the workspace selection lock. Never derive approval by
    // rescanning the shared profile after an unrelated operation.
    pub fn replace(&self, workspace: &Path, next: &Self) -> Result<()> {
        ensure!(
            self.is_current(workspace)?,
            "Extension profile selection changed"
        );
        if self == next {
            return Ok(());
        }
        ensure!(
            !self.is_of_profile() && !next.is_of_profile(),
            "This profile has its own extensions"
        );
        let path = workspace.with_extension("extension-profile");
        if let Set::Named(approval) = &next.0 {
            let mut tmp = NamedTempFile::new_in(parent(workspace)?)?;
            crate::small_file::write(&mut tmp, approval)?;
            ensure!(
                tmp.as_file().metadata()?.len() <= LIMIT,
                "Extension profile exceeds 1 MiB of metadata"
            );
            tmp.as_file().sync_all()?;
            crate::document::replace(tmp, &path)?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn directory(&self, workspace: &Path) -> Result<PathBuf> {
        ensure!(
            self.is_current(workspace)?,
            "Extension profile selection changed. Reopen this workspace."
        );
        match &self.0 {
            Set::Workspace => Ok(workspace.to_owned()),
            Set::Named(set) => named(workspace, &set.name),
            Set::Own(set) => {
                folder(&set.dir)?;
                Ok(set.dir.clone())
            }
        }
    }

    /// Its folder, also if nothing was ever installed there.
    pub fn create_dir(&self, workspace: &Path) -> Result<()> {
        if !matches!(self.0, Set::Named(_)) {
            fs::create_dir_all(self.directory(workspace)?)?;
        }
        Ok(())
    }

    /// Whether it takes the extensions that all profiles have. A set with an
    /// approval only changes when the user reviews it.
    pub fn takes_all(&self) -> bool {
        !matches!(self.0, Set::Named(_))
    }

    /// Take the extensions that all profiles have now, and give up those that
    /// they don't have any more. True if that changed something.
    pub fn adopt(&self, workspace: &Path) -> Result<bool> {
        if !self.takes_all() {
            return Ok(false);
        }
        everywhere::adopt(workspace, &self.directory(workspace)?)
    }

    /// Start the set of another profile with these packages, and with those
    /// that are off. Extensions of all profiles get there by themselves.
    pub fn copy_to(&self, workspace: &Path, to: &Path) -> Result<()> {
        let from = self.checked_dir(workspace)?;
        fs::create_dir_all(to)?;
        let lent = everywhere::lent(&from)?;
        for path in list(&from)? {
            if lent.contains(&identity(&path)?) {
                continue;
            }
            let before = crate::document::Stamp::read(&path);
            let copy = to.join(path.file_name().context("Missing package name")?);
            digest(&path, File::create_new(copy)?)?;
            ensure!(
                before.is_some() && before == crate::document::Stamp::read(&path),
                "Source extensions changed. Try again."
            );
        }
        let disabled = enablement::read(&from)?;
        if !disabled.is_empty() {
            fs::write(to.join(enablement::FILE), serde_json::to_vec(&disabled)?)?;
        }
        channels::copy(&from, to)
    }

    // Routing reuses an already loaded host. Compare its recorded approval,
    // inventory and disabled set without extracting or launching any packages.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub(crate) fn check_window(
        &self,
        workspace: &Path,
        installed: &[PathBuf],
        disabled: &Disabled,
    ) -> Result<()> {
        let dir = self.directory(workspace)?;
        let mut expected = installed.to_vec();
        expected.sort();
        ensure!(
            list(&dir)? == expected && &enablement::read(&dir)? == disabled,
            "{CHANGED}"
        );
        Ok(())
    }

    pub fn checked_dir(&self, workspace: &Path) -> Result<PathBuf> {
        let dir = self.directory(workspace)?;
        if let Some(snapshot) = self.approved() {
            ensure!(Snapshot::capture(&dir)? == *snapshot, "{CHANGED}");
        }
        Ok(dir)
    }

    pub fn lock_dir(&self, workspace: &Path) -> Result<(PathBuf, ProfileLock)> {
        let dir = self.directory(workspace)?;
        let guard = plan::lock(&dir)?;
        ensure!(self.checked_dir(workspace)? == dir, "{CHANGED}");
        Ok((dir, guard))
    }

    pub fn inventory(&self, workspace: &Path) -> Result<(Vec<PathBuf>, Disabled)> {
        let dir = self.checked_dir(workspace)?;
        Ok((list(&dir)?, enablement::read(&dir)?))
    }

    pub fn launch(
        &self,
        workspace: &Path,
        paths: &[PathBuf],
        trial: Option<&Snapshot>,
    ) -> Result<(Disabled, Option<Vec<NamedTempFile>>)> {
        let dir = self.directory(workspace)?;
        let disabled = enablement::read(&dir)?;
        let Some(snapshot) = trial.or_else(|| self.approved()) else {
            return Ok((disabled, None));
        };
        ensure!(snapshot.disabled == disabled, "{CHANGED}");
        let copies = snapshot.verified_copies(paths)?;
        // A staged install can have temporary file names. The files already
        // published must still match the active profile, including additions.
        if let Some(prior) = self.approved() {
            let mut ids = list(&dir)?
                .iter()
                .map(|p| identity(p))
                .collect::<Result<Vec<_>>>()?;
            // Sort after stripping ".vsix". For example, a-b.vsix sorts before a.vsix.
            ids.sort_unstable();
            ensure!(prior.packages.keys().eq(ids.iter()), "{CHANGED}");
        }
        self.directory(workspace)?;
        ensure!(enablement::read(&dir)? == disabled, "{CHANGED}");
        Ok((disabled, Some(copies)))
    }

    pub fn with_disabled(&self, disabled: &Disabled) -> Self {
        let mut next = self.clone();
        if let Some(snapshot) = next.approved_mut() {
            snapshot.disabled = disabled.clone();
        }
        next
    }

    pub fn without(&self, id: &str, disabled: &Disabled) -> Self {
        let mut next = self.with_disabled(disabled);
        if let Some(snapshot) = next.approved_mut() {
            snapshot.packages.remove(id);
        }
        next
    }
}

pub enum Source {
    Workspace,
    Named(String),
    Create { name: String, copy: bool },
}

pub struct Review {
    pub next: Selection,
    pub snapshot: Snapshot,
    create: Option<TempDir>,
}

impl Review {
    pub fn prepare(workspace: &Path, current: &Selection, source: Source) -> Result<Self> {
        let mut create = None;
        let (name, snapshot) = match source {
            Source::Workspace => (None, Snapshot::capture(workspace)?),
            Source::Named(name) => {
                let snapshot = Snapshot::capture(&named(workspace, &name)?)?;
                (Some(name), snapshot)
            }
            Source::Create { name, copy } => {
                let dest = catalog(workspace)?.join(key(&name)?);
                ensure!(
                    !dest.try_exists()?,
                    "An extension profile with this name already exists"
                );
                fs::create_dir_all(parent(&dest)?)?;
                let stage = tempfile::Builder::new()
                    .prefix(".create-")
                    .tempdir_in(parent(&dest)?)?;
                fs::write(stage.path().join("name"), &name)?;
                if copy {
                    let dir = current.checked_dir(workspace)?;
                    let expected = Snapshot::capture(&dir)?;
                    for path in list(&dir)? {
                        let copy = stage
                            .path()
                            .join(path.file_name().context("Missing package name")?);
                        digest(&path, File::create_new(copy)?)?;
                    }
                    if !expected.disabled.is_empty() {
                        fs::write(
                            stage.path().join(enablement::FILE),
                            serde_json::to_vec(&expected.disabled)?,
                        )?;
                    }
                    channels::copy(&dir, stage.path())?;
                    ensure!(
                        Snapshot::capture(stage.path())? == expected,
                        "Source extensions changed. Try again."
                    );
                }
                let snapshot = Snapshot::capture(stage.path())?;
                create = Some(stage);
                (Some(name), snapshot)
            }
        };
        let next = Selection(match name {
            Some(name) => Set::Named(Approval {
                name,
                snapshot: snapshot.clone(),
            }),
            None => Set::Workspace,
        });
        Ok(Self {
            next,
            snapshot,
            create,
        })
    }

    pub fn publish(&mut self, workspace: &Path) -> Result<(Vec<PathBuf>, Disabled)> {
        if let Some(stage) = self.create.take() {
            let dir = catalog(workspace)?;
            let _lock = ProfileLock::acquire(
                dir.join(".create-lock"),
                "Another window is creating an extension profile",
            )?;
            let name = self.next.name().context("Missing profile name")?;
            let dest = dir.join(key(name)?);
            if dest.symlink_metadata().is_ok() {
                bail!("Extension profile already exists");
            }
            ensure!(
                Snapshot::capture(stage.path())? == self.snapshot,
                "{CHANGED}"
            );
            fs::rename(stage.path(), dest)?;
        }
        let dir = match self.next.name() {
            Some(name) => named(workspace, name)?,
            None => workspace.to_owned(),
        };
        ensure!(Snapshot::capture(&dir)? == self.snapshot, "{CHANGED}");
        Ok((list(&dir)?, self.snapshot.disabled.clone()))
    }
}

#[cfg(test)]
mod tests;
