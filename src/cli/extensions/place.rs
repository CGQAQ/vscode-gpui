//! Whose extensions a command reads and changes: those that all profiles
//! have, those of one profile, or those of a folder.
use crate::{
    installed::{
        self, Staged, built_in, channels, details, enablement, everywhere, features,
        plan::{self, Plan, offline},
        profiles::Selection,
    },
    profile_lock::ProfileLock,
    workbench::profiles::named_set,
    workspace::Project,
};
use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use std::{
    ffi::OsStr,
    fs::{self, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// How long a window may take to change its extensions.
const WINDOW: Duration = Duration::from_secs(20);
/// Another command may have to download something first.
const COMMAND: Duration = Duration::from_secs(600);

/// Try again while somebody else has the lock.
fn patient<T>(limit: Duration, mut lock: impl FnMut() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        match lock() {
            Err(error)
                if matches!(error.downcast_ref(), Some(TryLockError::WouldBlock))
                    && start.elapsed() < limit =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

/// What a command has to know about an installed package.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Package {
    /// As its publisher writes it.
    pub id: String,
    pub version: String,
    pub categories: Vec<String>,
    pub needs: Vec<String>,
    pub pack: Vec<String>,
    pub path: PathBuf,
}

impl Package {
    pub fn read(path: &Path) -> Result<Self> {
        let text = details::text(path, "package.json", details::MANIFEST_LIMIT)?;
        let manifest = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        Self::of(&manifest, path)
    }

    pub fn of(manifest: &Value, path: &Path) -> Result<Self> {
        let field = |name: &str| {
            let text = manifest[name].as_str();
            text.with_context(|| format!("The package has no {name}"))
        };
        let list = |name: &str| {
            let all = manifest[name].as_array().into_iter().flatten();
            let all = all.filter_map(Value::as_str).map(str::to_owned);
            all.collect::<Vec<_>>()
        };
        Ok(Self {
            id: format!("{}.{}", field("publisher")?, field("name")?),
            version: field("version")?.to_owned(),
            categories: list("categories"),
            needs: list("extensionDependencies"),
            pack: list("extensionPack"),
            path: path.to_owned(),
        })
    }

    pub fn is(&self, id: &str) -> bool {
        self.id.eq_ignore_ascii_case(id)
    }

    /// The name for people.
    pub fn name(&self) -> String {
        features::title(&self.path).map_or_else(|_| self.id.clone(), |title| title.0)
    }
}

/// A package that somebody has in a file.
pub(super) struct Source {
    /// Where it is on this computer now.
    pub file: PathBuf,
    /// Its path for people.
    pub shown: String,
}

/// Where the packages of a command are, and will be.
pub(super) trait Store {
    /// The other computer, if it is about that one.
    fn computer(&self) -> Option<&str> {
        None
    }

    /// Nobody else changes the packages as long as this is there.
    fn hold(&self) -> Result<Option<ProfileLock>>;

    /// A folder for new packages.
    fn create(&self) -> Result<PathBuf>;

    /// The packages, and why some of them can't be read.
    fn packages(&self) -> Result<(Vec<Package>, Vec<String>)>;

    /// The version of an extension that nobody can remove.
    fn built_in(&self, id: &str) -> Option<String>;

    fn open(&self, name: &OsStr) -> Result<Source>;

    /// Why a package can't run there.
    fn refuses(&self, _: &Staged) -> Result<Option<String>> {
        Ok(None)
    }

    /// Tell a plan what is there already. It still needs the other packages.
    fn prepare(&self, _: &mut Plan) -> Result<()> {
        Ok(())
    }

    /// Put the new packages where they belong. No extension host has seen
    /// them, so the caller has checked that they are for this editor.
    fn commit(&mut self, plan: Plan) -> Result<()>;

    /// Remove these packages, those that need another one first.
    fn remove(&mut self, packages: &[&Package]) -> Result<()>;
}

/// Some of these packages, and all that they need or bring along.
fn with_needs<'a>(ids: &[String], all: &'a [Package]) -> Vec<&'a str> {
    let mut found: Vec<&Package> = vec![];
    let mut next: Vec<_> = ids.iter().collect();
    while let Some(id) = next.pop() {
        if let Some(package) = all.iter().find(|package| package.is(id))
            && !found.contains(&package)
        {
            found.push(package);
            next.extend(package.needs.iter().chain(&package.pack));
        }
    }
    found.iter().map(|package| &*package.id).collect()
}

pub(super) struct Place {
    /// Its folder is beside the one for all profiles.
    workspace: PathBuf,
    /// Nothing means all profiles.
    set: Option<Selection>,
}

impl Place {
    pub fn find(profile: Option<&str>, project: Option<&Project>) -> Result<Self> {
        Ok(match named_set(profile, project)? {
            Some((set, workspace)) => Self {
                workspace,
                set: Some(set),
            },
            None => Self {
                workspace: installed::without_folder()?,
                set: None,
            },
        })
    }

    #[cfg(test)]
    pub fn at(workspace: PathBuf, set: Option<Selection>) -> Self {
        Self { workspace, set }
    }

    /// Where the packages are, or will be.
    pub fn folder(&self) -> Result<PathBuf> {
        match &self.set {
            Some(set) => set.checked_dir(&self.workspace),
            None => everywhere::folder(&self.workspace),
        }
    }
}

impl Store for Place {
    /// Commands that change something wait for each other.
    fn hold(&self) -> Result<Option<ProfileLock>> {
        let approved = self.set.as_ref().filter(|set| set.approved().is_some());
        if let Some(set) = approved {
            bail!(
                "This folder uses the extension profile '{}'. You approve each of its packages, so only a window can change it.",
                set.name().unwrap_or_default()
            );
        }
        let root = self.workspace.parent().context("Missing data folder")?;
        fs::create_dir_all(root)?;
        patient(COMMAND, || {
            let busy = "Another command is changing extensions";
            ProfileLock::acquire(root.join(".command-lock"), busy)
        })
        .map(Some)
    }

    fn create(&self) -> Result<PathBuf> {
        match &self.set {
            Some(set) => set.create_dir(&self.workspace)?,
            None => fs::create_dir_all(self.folder()?)?,
        }
        self.folder()
    }

    fn packages(&self) -> Result<(Vec<Package>, Vec<String>)> {
        if let Some(set) = &self.set {
            patient(WINDOW, || set.adopt(&self.workspace))?;
        }
        let (mut good, mut bad) = (vec![], vec![]);
        for path in installed::list(&self.folder()?)? {
            match Package::read(&path) {
                Ok(package) => good.push(package),
                Err(error) => bad.push(format!("Cannot read {}. {error:#}", path.display())),
            }
        }
        good.sort_by_cached_key(|package| package.id.to_lowercase());
        Ok((good, bad))
    }

    fn built_in(&self, id: &str) -> Option<String> {
        built_in::version(id).map(str::to_owned)
    }

    fn open(&self, name: &OsStr) -> Result<Source> {
        let file = PathBuf::from(name);
        let shown = file.display().to_string();
        Ok(Source { file, shown })
    }

    fn commit(&mut self, plan: Plan) -> Result<()> {
        let dir = self.create()?;
        let ids: Vec<_> = plan.packages().map(|new| new.id.clone()).collect();
        let roots: Vec<_> = plan.root_ids().map(str::to_owned).collect();
        let wish = plan.wish;
        let wishes = |all: &mut channels::Channels| {
            roots.iter().for_each(|id| all.wish(id, wish));
        };
        let Some(set) = &self.set else {
            let _lock = patient(WINDOW, || everywhere::hold(&self.workspace))?;
            // Windows put packages here too, and keep no receipts of them.
            let outdate = || ids.iter().try_for_each(|id| offline::forget(&dir, id));
            outdate()?;
            plan.commit(|_, _| true)?;
            outdate()?;
            channels::change_locked(&dir, wishes)?;
            return Ok(());
        };
        let _binding = patient(WINDOW, || set.lock(&self.workspace))?;
        drop(patient(WINDOW, || plan::lock(&dir))?);
        let next = plan.candidate(&self.workspace, set)?;
        set.replace(&self.workspace, &next)?;
        if let Err(error) = plan.commit(|_, _| true) {
            next.replace(&self.workspace, set)?;
            return Err(error);
        }
        let _lock = patient(WINDOW, || plan::lock(&dir))?;
        channels::change_locked(&dir, wishes)?;
        if next.takes_all() {
            // An update of an extension that all have is for all.
            let everywhere = everywhere::ids(&self.workspace)?;
            let updated: Vec<_> = (ids.into_iter())
                .filter(|id| everywhere.contains(id))
                .collect();
            if !updated.is_empty() {
                let paths = installed::list(&dir)?;
                let all: Vec<_> = (paths.iter())
                    .filter_map(|path| Package::read(path).ok())
                    .collect();
                patient(WINDOW, || {
                    everywhere::share(&self.workspace, &dir, &with_needs(&updated, &all))
                })?;
            }
        }
        self.set = Some(next);
        Ok(())
    }

    fn remove(&mut self, packages: &[&Package]) -> Result<()> {
        let dir = self.folder()?;
        let ids: Vec<_> = packages.iter().map(|package| &*package.id).collect();
        let data = installed::data()?;
        let delete = || {
            packages.iter().try_for_each(|package| {
                installed::unpacked::give_up(&data, &package.path);
                match fs::remove_file(&package.path) {
                    Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
                    _ => Ok(()),
                }
            })
        };
        let forget = || -> Result<()> {
            channels::change_locked(&dir, |all| ids.iter().for_each(|id| all.forget(id)))?;
            ids.iter().try_for_each(|id| offline::forget(&dir, id))
        };
        let Some(set) = &self.set else {
            let _lock = patient(WINDOW, || everywhere::hold(&self.workspace))?;
            delete()?;
            return forget();
        };
        let _binding = patient(WINDOW, || set.lock(&self.workspace))?;
        let (_, _lock) = patient(WINDOW, || set.lock_dir(&self.workspace))?;
        let mut disabled = enablement::read(&dir)?;
        delete()?;
        let off: Vec<_> = (ids.iter().copied())
            .filter(|id| disabled.contains(&id.to_ascii_lowercase()))
            .collect();
        if !off.is_empty() {
            disabled = enablement::change_all(&dir, &disabled, &off, true)?;
        }
        forget()?;
        if set.takes_all() {
            let everywhere = everywhere::ids(&self.workspace)?;
            let shared: Vec<_> = (ids.iter().copied())
                .filter(|id| everywhere.contains(&id.to_ascii_lowercase()))
                .collect();
            if !shared.is_empty() {
                patient(WINDOW, || {
                    everywhere::unshare(&self.workspace, &dir, &shared)
                })?;
            }
        }
        let mut next = set.with_disabled(&disabled);
        for id in &ids {
            next = next.without(&id.to_ascii_lowercase(), &disabled);
        }
        set.replace(&self.workspace, &next)?;
        self.set = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_worth_some_patience() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("lock");
        let take = || ProfileLock::acquire(&path, "busy");
        let held = take()?;
        let short = Duration::from_millis(60);
        assert_eq!(patient(short, take).err().unwrap().to_string(), "busy");
        thread::scope(|scope| {
            let waiting = scope.spawn(|| patient(WINDOW, take).is_ok());
            thread::sleep(Duration::from_millis(80));
            drop(held);
            assert!(waiting.join().unwrap());
        });
        // Other problems don't go away.
        let start = Instant::now();
        assert!(patient(WINDOW, || ProfileLock::acquire(temp.path(), "busy")).is_err());
        assert!(start.elapsed() < WINDOW);
        Ok(())
    }

    #[test]
    fn packages_bring_what_they_need() {
        let package = |id: &str, needs: &[&str], pack: &[&str]| Package {
            id: id.to_owned(),
            version: "1.0.0".to_owned(),
            categories: vec![],
            needs: needs.iter().map(|id| (*id).to_owned()).collect(),
            pack: pack.iter().map(|id| (*id).to_owned()).collect(),
            path: PathBuf::new(),
        };
        let all = [
            package("A.one", &["b.two", "vscode.git"], &[]),
            package("b.two", &["a.one"], &["c.three"]),
            package("c.three", &[], &[]),
            package("d.four", &["a.one"], &[]),
        ];
        let found = with_needs(&["a.one".to_owned()], &all);
        assert_eq!(found, ["A.one", "b.two", "c.three"]);
    }
}
