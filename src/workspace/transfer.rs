//! Workspace-local Explorer transfers. Capture the selected objects at Cut/Copy,
//! reserve names without writing anything, then publish with exclusive renames.
mod staging;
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
}

#[derive(Clone)]
pub struct Selection {
    action: Action,
    sources: Vec<Source>,
}

// Validate before inspecting a source or descending into a directory. Writes,
// copy reads and renames also re-open the ancestors without following links.
fn inspect(root: &Path, path: &Path) -> Result<fs::Metadata> {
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
    fn check(&self, project: &Project) -> Result<()> {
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

impl Selection {
    pub fn capture(project: &Project, action: Action, paths: &[PathBuf]) -> Result<Self> {
        let selected: HashSet<_> = paths.iter().map(PathBuf::as_path).collect();
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path) || path.ancestors().skip(1).any(|p| selected.contains(p)) {
                continue;
            }
            ensure!(
                sources.len() < 128,
                "Choose up to 128 files or folders at a time"
            );
            let root = root_for(project, path)?;
            let meta = inspect(root, path)?;
            let source = Source {
                path: path.clone(),
                root: root.to_owned(),
                stamp: Stamp::new(&meta).context("Missing source timestamp")?,
                folder: meta.is_dir(),
            };
            source.check(project)?;
            sources.push(source);
        }
        ensure!(
            !sources.is_empty(),
            "Select a file or folder in Explorer first."
        );
        Ok(Self { action, sources })
    }

    pub fn cut(&self, path: &Path) -> bool {
        self.action == Action::Move && self.sources.iter().any(|source| source.path == path)
    }

    pub fn plan(&self, project: &Project, folder: &Path) -> Result<Plan> {
        let target_root = root_for(project, folder)?.to_owned();
        let parent = inspect(&target_root, folder)?;
        ensure!(parent.is_dir(), "Choose a destination folder");
        let mut reserved = HashSet::new();
        let mut entries = Vec::new();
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
            let (to, conflict) = reserve(folder, name, source.folder, &mut reserved)?;
            entries.push(Item {
                source: source.clone(),
                to,
                conflict,
                skip: false,
            });
        }
        ensure!(
            !entries.is_empty(),
            "The selection is already in this folder"
        );
        Ok(Plan {
            action: self.action,
            folder: folder.to_owned(),
            target_root,
            identity: Identity::read(&parent)?,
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

fn reserve(
    folder: &Path,
    name: &str,
    directory: bool,
    reserved: &mut HashSet<String>,
) -> Result<(PathBuf, bool)> {
    let (stem, suffix) = if !directory
        && let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
    {
        (stem, format!(".{ext}"))
    } else {
        (name, String::new())
    };
    for n in 0..=999 {
        let candidate = match n {
            0 => name.to_owned(),
            1 => format!("{stem} copy{suffix}"),
            _ => format!("{stem} copy {n}{suffix}"),
        };
        let key = candidate.to_lowercase();
        if !reserved.contains(&key) && available(&folder.join(&candidate))? {
            operations::validate_name(&candidate)?;
            reserved.insert(key);
            return Ok((folder.join(candidate), n > 0));
        }
    }
    bail!("No free name for {name}. Rename it first.")
}

#[derive(Clone)]
pub struct Item {
    source: Source,
    pub to: PathBuf,
    pub conflict: bool,
    pub skip: bool,
}

impl Item {
    pub fn from(&self) -> &Path {
        &self.source.path
    }

    pub fn folder(&self) -> bool {
        self.source.folder
    }
}

#[derive(Clone)]
pub struct Plan {
    pub action: Action,
    pub folder: PathBuf,
    target_root: PathBuf,
    identity: Identity,
    pub entries: Vec<Item>,
}

impl Plan {
    pub fn validate(&self, project: &Project) -> Result<()> {
        ensure!(
            root_for(project, &self.folder)? == self.target_root
                && Identity::read(&inspect(&self.target_root, &self.folder)?)? == self.identity,
            "Destination folder changed during review"
        );
        ensure!(!self.entries.is_empty(), "Select at least one item");
        for item in &self.entries {
            item.source.check(project)?;
            ensure!(
                item.to.parent() == Some(&self.folder)
                    && root_for(project, &item.to)? == self.target_root
                    && !project
                        .file
                        .as_ref()
                        .is_some_and(|file| file.starts_with(&item.to))
                    && available(&item.to)?,
                "Destination changed during review: {}",
                item.to.display()
            );
        }
        Ok(())
    }

    pub fn stage(&self, cancel: &AtomicBool) -> Result<Staged> {
        ensure!(self.action == Action::Copy, "Only copies need staging");
        Staged::copy(self, cancel)
    }

    // No background work or user callbacks between the final preflight and
    // publishing. A race at the nth move rolls back earlier ones exclusively.
    pub fn commit(&self, project: &Project, copies: Option<Staged>) -> Result<()> {
        self.validate(project)?;
        ensure!(
            copies.as_ref().map(|c| c.top.len())
                == (self.action == Action::Copy).then_some(self.entries.len()),
            "Invalid staging state"
        );
        let mut completed: Vec<(&Path, &Path, &Path, Stamp)> = Vec::new();
        for (index, item) in self.entries.iter().enumerate() {
            let (root, from, stamp) = match &copies {
                Some(staged) => {
                    let (path, stamp) = &staged.top[index];
                    (&self.target_root, path, *stamp)
                }
                None => (&item.source.root, &item.source.path, item.source.stamp),
            };
            let result = (|| -> Result<()> {
                check_stamp(root, from, stamp)?;
                operations::move_between(root, from, &self.target_root, &item.to).with_context(
                    || {
                        let hint = if self.action == Action::Move {
                            " For a different drive, use Copy."
                        } else {
                            ""
                        };
                        format!(
                            "Cannot transfer {} to {}.{hint}",
                            item.from().display(),
                            item.to.display()
                        )
                    },
                )?;
                completed.push((root, from, &item.to, stamp));
                check_stamp(&self.target_root, &item.to, stamp)
            })();
            if let Err(error) = result {
                let mut failures = Vec::new();
                for (root, from, to, stamp) in completed.into_iter().rev() {
                    if check_stamp(&self.target_root, to, stamp)
                        .and_then(|()| operations::move_between(&self.target_root, to, root, from))
                        .is_err()
                    {
                        failures.push(to.display().to_string());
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
        Ok(())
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
