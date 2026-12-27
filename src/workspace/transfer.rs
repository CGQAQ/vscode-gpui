//! Workspace-local Explorer transfers. Capture the selected objects at Cut/Copy,
//! reserve names without writing anything, then publish with exclusive renames.
mod apart;
mod naming;
mod staging;
pub use naming::{Naming, increment};
pub use staging::Staged;
#[cfg(test)]
mod tests;

use super::{Project, canonicalize, operations};
use crate::document::Stamp;
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Move,
}

#[derive(Clone)]
struct Source {
    path: PathBuf,
    root: PathBuf,
    stamp: Stamp,
    folder: bool,
    /// Copied from another program. The root is only its parent folder.
    outside: bool,
}

#[derive(Clone)]
pub struct Selection {
    action: Action,
    sources: Vec<Source>,
    /// What isn't on a disk here, and whether it is a folder.
    elsewhere: Vec<(PathBuf, bool)>,
}

// Validate before inspecting a source or descending into a directory. Writes,
// copy reads and renames also re-open the ancestors without following links.
pub(super) fn inspect(root: &Path, path: &Path) -> Result<fs::Metadata> {
    for part in path.strip_prefix(root)?.iter() {
        operations::validate_name(part.to_str().context("Invalid file name")?)?;
    }
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Cannot transfer reparse points"
        );
    }
    ensure!(
        (meta.is_dir() || meta.is_file()) && canonicalize(path)? == path,
        "Only unlinked workspace files and folders can be transferred: {}",
        path.display()
    );
    Ok(meta)
}

fn root_for<'a>(project: &'a Project, path: &Path) -> Result<&'a Path> {
    Ok(&project.folder(path).context("Outside the workspace")?.path)
}

impl Source {
    fn read(root: &Path, path: &Path, outside: bool) -> Result<Self> {
        let meta = inspect(root, path)?;
        Ok(Self {
            path: path.to_owned(),
            root: root.to_owned(),
            stamp: Stamp::new(&meta).context("Missing source timestamp")?,
            folder: meta.is_dir(),
            outside,
        })
    }

    fn check(&self, project: &Project) -> Result<()> {
        if self.outside {
            return self.verify();
        }
        ensure!(
            root_for(project, &self.path)? == self.root
                && !project
                    .folders
                    .iter()
                    .any(|folder| folder.path.starts_with(&self.path))
                && !project
                    .file
                    .as_ref()
                    .is_some_and(|file| file.starts_with(&self.path)),
            "Cannot transfer a workspace root or its configuration file"
        );
        self.verify()
    }

    fn verify(&self) -> Result<()> {
        let meta = inspect(&self.root, &self.path)?;
        ensure!(
            meta.is_dir() == self.folder && Stamp::new(&meta) == Some(self.stamp),
            "Source changed. Select it again: {}",
            self.path.display()
        );
        Ok(())
    }
}

/// How many files or folders can be selected for one copy or move.
const MOST: usize = 10_000;

fn ensure_few(count: usize) -> Result<()> {
    ensure!(
        count <= MOST,
        "Choose up to 10,000 files or folders at a time"
    );
    Ok(())
}

impl Selection {
    /// The files and folders alone, for a folder that isn't on a disk here.
    pub fn loose(&self) -> (Action, Vec<(PathBuf, bool)>) {
        let items = self.sources.iter();
        let items = items.map(|source| (source.path.clone(), source.folder));
        (self.action, items.collect())
    }

    pub fn capture(project: &Project, action: Action, paths: &[PathBuf]) -> Result<Self> {
        let selected: HashSet<_> = paths.iter().map(PathBuf::as_path).collect();
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path) || path.ancestors().skip(1).any(|p| selected.contains(p)) {
                continue;
            }
            ensure_few(sources.len() + 1)?;
            let source = Source::read(root_for(project, path)?, path, false)?;
            source.check(project)?;
            sources.push(source);
        }
        ensure!(
            !sources.is_empty(),
            "Select a file or folder in Explorer first."
        );
        Ok(Self {
            action,
            sources,
            elsewhere: vec![],
        })
    }

    /// Files that aren't on a disk here. What becomes of them is only known
    /// at the end.
    pub fn elsewhere(action: Action, elsewhere: Vec<(PathBuf, bool)>) -> Self {
        Self {
            action,
            sources: vec![],
            elsewhere,
        }
    }

    pub fn carried(&self) -> Option<(Action, &[(PathBuf, bool)])> {
        (!self.elsewhere.is_empty()).then_some((self.action, &self.elsewhere))
    }

    /// Files that another program put on the clipboard or dropped here.
    pub fn outside(project: &Project, paths: &[PathBuf]) -> Result<Self> {
        ensure!(!paths.is_empty(), "Select a file or folder first.");
        ensure_few(paths.len())?;
        let sources = paths
            .iter()
            .map(|path| {
                let path = canonicalize(path)?;
                if project.folder(&path).is_some() && !project.is_root(&path) {
                    return Source::read(root_for(project, &path)?, &path, false);
                }
                let parent = path.parent().context("Cannot copy a whole drive")?;
                Source::read(parent, &path, true)
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            action: Action::Copy,
            sources,
            elsewhere: vec![],
        })
    }

    pub fn holds(&self, path: &Path) -> bool {
        self.sources.iter().any(|source| source.path == path)
            || self.elsewhere.iter().any(|(own, _)| own == path)
    }

    pub fn cut(&self, path: &Path) -> bool {
        self.action == Action::Move && self.holds(path)
    }

    pub fn plan(&self, project: &Project, folder: &Path, naming: Naming) -> Result<Plan> {
        let target = Target::read(project, folder)?;
        let mut reserved = HashSet::new();
        let mut entries = Vec::new();
        let mut disks = apart::Disks::default();
        for source in &self.sources {
            source.check(project)?;
            ensure!(
                !folder.starts_with(&source.path),
                "Cannot transfer a folder into itself or a descendant"
            );
            if self.action == Action::Move && source.path.parent() == Some(folder) {
                continue; // Already in this folder. Never rename it implicitly.
            }
            let name = source
                .path
                .file_name()
                .context("Missing file name")?
                .to_str()
                .context("Invalid file name")?;
            // A copy of a file cannot take the place of that file.
            let naming = match naming {
                Naming::Replace if folder.join(name) == source.path => Naming::Simple,
                naming => naming,
            };
            let place = reserve(folder, name, source.folder, naming, &mut reserved)?;
            entries.push(Item {
                apart: self.action == Action::Move && disks.are_apart(&source.path, folder),
                source: source.clone(),
                conflict: place.replaces.is_some() || place.renamed,
                replaces: place.replaces,
                to: place.to,
                target: 0,
                skip: false,
            });
        }
        ensure!(
            !entries.is_empty(),
            "The selection is already in this folder"
        );
        Ok(Plan {
            action: self.action,
            targets: vec![target],
            entries,
        })
    }
}

// The directory itself must not be replaced during review. Staging can change
// its modification time, so compare identity rather than its mtime.
#[derive(Clone, PartialEq, Eq)]
struct Identity {
    #[cfg(unix)]
    key: (u64, u64),
    #[cfg(windows)]
    key: std::time::SystemTime,
}

impl Identity {
    fn read(meta: &fs::Metadata) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            #[cfg(unix)]
            key: (meta.dev(), meta.ino()),
            #[cfg(windows)]
            key: meta.created()?,
        })
    }
}

fn available(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false), // A dangling link is a collision too.
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

struct Place {
    to: PathBuf,
    renamed: bool,
    replaces: Option<Stamp>,
}

fn reserve(
    folder: &Path,
    name: &str,
    directory: bool,
    naming: Naming,
    reserved: &mut HashSet<String>,
) -> Result<Place> {
    let mut candidate = name.to_owned();
    for n in 0..=999 {
        let key = candidate.to_lowercase();
        let to = folder.join(&candidate);
        let free = !reserved.contains(&key);
        let stamp = if free && !available(&to)? && naming == Naming::Replace {
            Some(Stamp::read(&to).context("Missing timestamp")?)
        } else {
            None
        };
        if free && (stamp.is_some() || available(&to)?) {
            operations::validate_name(&candidate)?;
            reserved.insert(key);
            return Ok(Place {
                to,
                renamed: n > 0,
                replaces: stamp,
            });
        }
        candidate = naming::increment(&candidate, directory, naming);
    }
    bail!("No free name for {name}. Rename it first.")
}

#[derive(Clone)]
pub struct Item {
    source: Source,
    pub to: PathBuf,
    /// The folder of `to` in the list of the plan.
    target: usize,
    pub conflict: bool,
    /// The file or folder that has this name now, if it has to go.
    replaces: Option<Stamp>,
    /// It moves to another disk.
    pub apart: bool,
    pub skip: bool,
}

impl Item {
    pub fn from(&self) -> &Path {
        &self.source.path
    }

    pub fn folder(&self) -> bool {
        self.source.folder
    }

    pub fn replaces(&self) -> bool {
        self.replaces.is_some()
    }
}

/// A file under a temporary name until it is gone: one that was replaced, or
/// the original of a copy on another disk.
pub struct Replaced {
    root: PathBuf,
    path: PathBuf,
    to: PathBuf,
    stamp: Stamp,
}

impl Replaced {
    fn aside(root: &Path, from: &Path, stamp: Stamp) -> Result<Self> {
        let path = super::resource::sibling(from)?;
        check_stamp(root, from, stamp)?;
        operations::move_file(root, from, &path)?;
        Ok(Self {
            root: root.to_owned(),
            path,
            to: from.to_owned(),
            stamp,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn trash(&self) -> Result<()> {
        check_stamp(&self.root, &self.path, self.stamp)?;
        operations::trash(&self.root, &self.path)
    }

    fn restore(&self) -> Result<()> {
        check_stamp(&self.root, &self.path, self.stamp)?;
        operations::move_file(&self.root, &self.path, &self.to)
    }
}

/// A folder that receives files.
#[derive(Clone)]
struct Target {
    folder: PathBuf,
    root: PathBuf,
    identity: Identity,
}

impl Target {
    fn read(project: &Project, folder: &Path) -> Result<Self> {
        let root = root_for(project, folder)?.to_owned();
        let meta = inspect(&root, folder)?;
        ensure!(meta.is_dir(), "Choose a destination folder");
        Ok(Self {
            folder: folder.to_owned(),
            root,
            identity: Identity::read(&meta)?,
        })
    }

    fn check(&self, project: &Project) -> Result<()> {
        ensure!(
            root_for(project, &self.folder)? == self.root
                && Identity::read(&inspect(&self.root, &self.folder)?)? == self.identity,
            "Destination folder changed during review"
        );
        Ok(())
    }
}

/// What is left to do after a transfer.
#[derive(Default)]
pub struct Leftovers {
    /// These go to the trash.
    pub replaced: Vec<Replaced>,
    /// These were copied to another disk.
    pub originals: Vec<Replaced>,
}

#[derive(Clone)]
pub struct Plan {
    pub action: Action,
    /// Copies have one.
    targets: Vec<Target>,
    pub entries: Vec<Item>,
}

impl Plan {
    /// Move each item to a place of its own, such as where it was before.
    pub fn moves(project: &Project, pairs: &[(PathBuf, PathBuf)]) -> Result<Self> {
        let mut targets: Vec<Target> = Vec::new();
        let mut entries = Vec::new();
        let mut disks = apart::Disks::default();
        for (from, to) in pairs {
            let source = Source::read(root_for(project, from)?, from, false)
                .with_context(|| format!("Cannot move {}", from.display()))?;
            source.check(project)?;
            let folder = to.parent().context("Missing parent folder")?;
            let known = targets.iter().position(|target| target.folder == folder);
            let target = match known {
                Some(known) => known,
                None => {
                    let target = Target::read(project, folder)
                        .with_context(|| format!("Cannot use the folder {}", folder.display()))?;
                    targets.push(target);
                    targets.len() - 1
                }
            };
            ensure!(available(to)?, "{} already exists.", to.display());
            entries.push(Item {
                apart: disks.are_apart(from, folder),
                source,
                to: to.clone(),
                target,
                conflict: false,
                replaces: None,
                skip: false,
            });
        }
        Ok(Self {
            action: Action::Move,
            targets,
            entries,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.targets[0].folder
    }

    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        self.targets.iter().map(|target| target.folder.as_path())
    }

    fn root(&self, item: &Item) -> &Path {
        &self.targets[item.target].root
    }

    pub fn validate(&self, project: &Project) -> Result<()> {
        ensure!(!self.entries.is_empty(), "Select at least one item");
        for target in &self.targets {
            target.check(project)?;
        }
        for item in &self.entries {
            item.source.check(project)?;
            ensure!(
                item.to.parent() == Some(&self.targets[item.target].folder)
                    && root_for(project, &item.to)? == self.root(item)
                    && !project
                        .file
                        .as_ref()
                        .is_some_and(|file| file.starts_with(&item.to))
                    && !project.folders.iter().any(|f| f.path.starts_with(&item.to))
                    && !item.source.path.starts_with(&item.to)
                    && match item.replaces {
                        Some(stamp) => Stamp::read(&item.to) == Some(stamp),
                        None => available(&item.to)?,
                    },
                "Destination changed during review: {}",
                item.to.display()
            );
        }
        Ok(())
    }

    fn is_copied(&self, item: &Item) -> bool {
        self.action == Action::Copy || item.apart
    }

    /// Whether files have to be copied before `commit`.
    pub fn needs_copies(&self) -> bool {
        self.entries.iter().any(|item| self.is_copied(item))
    }

    pub fn stage(&self, cancel: &AtomicBool) -> Result<Staged> {
        Staged::copy(self, cancel)
    }

    // No background work or user callbacks between the final preflight and
    // publishing. A race at the nth move rolls back earlier ones exclusively.
    // Replaced files, and originals that were copied to another disk, keep a
    // temporary name until the caller discards them.
    pub fn commit(&self, project: &Project, copies: Option<Staged>) -> Result<Leftovers> {
        self.validate(project)?;
        let copy_of = |index: usize| copies.as_ref()?.top.get(index)?.as_ref();
        let has_copies = (self.entries.iter().enumerate())
            .all(|(index, item)| self.is_copied(item) == copy_of(index).is_some());
        ensure!(has_copies, "Invalid staging state");
        let mut completed: Vec<(&Path, &Path, &Item, Stamp)> = Vec::new();
        let mut left = Leftovers::default();
        for (index, item) in self.entries.iter().enumerate() {
            let target = self.root(item);
            let source = &item.source;
            let (root, from, stamp): (&Path, &Path, _) = match copy_of(index) {
                Some((path, stamp)) => (target, path, *stamp),
                None => (&source.root, &source.path, source.stamp),
            };
            let result = (|| -> Result<()> {
                check_stamp(root, from, stamp)?;
                if let Some(stamp) = item.replaces {
                    left.replaced
                        .push(Replaced::aside(target, &item.to, stamp)?);
                }
                let failure = || {
                    format!(
                        "Cannot transfer {} to {}.",
                        item.from().display(),
                        item.to.display()
                    )
                };
                if item.apart {
                    let original = Replaced::aside(&source.root, &source.path, source.stamp);
                    left.originals.push(original.with_context(failure)?);
                }
                operations::move_between(root, from, target, &item.to).with_context(failure)?;
                completed.push((root, from, item, stamp));
                check_stamp(target, &item.to, stamp)
            })();
            if let Err(error) = result {
                let mut failures = Vec::new();
                for (root, from, item, stamp) in completed.into_iter().rev() {
                    let (target, to) = (self.root(item), &item.to);
                    if check_stamp(target, to, stamp)
                        .and_then(|()| operations::move_between(target, to, root, from))
                        .is_err()
                    {
                        failures.push(to.display().to_string());
                    }
                }
                for old in left.originals.iter().chain(&left.replaced).rev() {
                    if old.restore().is_err() {
                        failures.push(old.path.display().to_string());
                    }
                }
                if !failures.is_empty() {
                    bail!(
                        "{error:#}. Rollback could not restore these items. Check {}",
                        failures.join(", ")
                    );
                }
                return Err(error);
            }
        }
        if let Some(mut copies) = copies {
            copies.published();
        }
        Ok(left)
    }
}

fn check_stamp(root: &Path, path: &Path, stamp: Stamp) -> Result<()> {
    ensure!(
        Stamp::new(&inspect(root, path)?) == Some(stamp),
        "File changed during transfer: {}",
        path.display()
    );
    Ok(())
}
