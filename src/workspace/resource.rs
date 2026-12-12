//! Local WorkspaceEdit file operations. Validate the complete sequence, then
//! use exclusive moves. Keep replaced files recoverable until the last move.
use super::{Project, canonicalize, operations};
use crate::document::Stamp;
use anyhow::{Context, Result, bail, ensure};
use base64::prelude::*;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    pub path: PathBuf,
    pub version: Option<u64>,
    pub digest: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Operation {
    Rename {
        path: PathBuf,
        new_path: PathBuf,
    },
    Delete {
        path: PathBuf,
        #[serde(default)]
        replaced: bool,
    },
    Create {
        path: PathBuf,
        contents: String,
    },
}

pub enum Origin {
    Existing(PathBuf),
    Created(Vec<u8>),
}

pub struct Plan {
    pub files: HashMap<PathBuf, Origin>,
    pub deleted: Vec<PathBuf>,
    moves: Vec<Move>,
    stamps: HashMap<PathBuf, Stamp>,
}

struct Move {
    root: PathBuf,
    from: PathBuf,
    to: PathBuf,
    bytes: Option<Vec<u8>>,
    discard: bool,
    permissions: Option<fs::Permissions>,
}

fn sibling(path: &Path) -> Result<PathBuf> {
    let mut id = [0u8; 16];
    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| anyhow::anyhow!("No temporary file name"))?;
    Ok(path.with_file_name(format!(".gpui-{:032x}", u128::from_ne_bytes(id))))
}

fn verify(root: &Path, snapshot: &Snapshot) -> Result<usize> {
    let path = &snapshot.path;
    ensure!(path != root, "Cannot change a workspace folder");
    for part in path.strip_prefix(root)?.iter() {
        operations::validate_name(part.to_str().context("Invalid workspace file name")?)?;
    }
    let parent = path.parent().context("Missing parent")?;
    ensure!(
        canonicalize(parent)? == parent,
        "Expected an existing, unlinked parent folder"
    );
    let Some(expected) = &snapshot.digest else {
        ensure!(
            matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                && snapshot.version.is_none(),
            "File already exists"
        );
        return Ok(0);
    };
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && canonicalize(path)? == *path && meta.len() <= LIMIT as u64,
        "Expected a regular workspace file"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= LIMIT && &format!("{:x}", Sha256::digest(&bytes)) == expected,
        "A file changed before applying the edit"
    );
    Ok(bytes.len())
}

impl Plan {
    pub fn prepare(
        project: &Project,
        snapshots: &[Snapshot],
        operations: &[Operation],
    ) -> Result<Self> {
        let mut roots = HashMap::new();
        let mut plan = Plan {
            files: HashMap::new(),
            deleted: Vec::new(),
            moves: Vec::new(),
            stamps: HashMap::new(),
        };
        let mut total = 0;
        for snapshot in snapshots {
            let path = &snapshot.path;
            let root = &project.folder(path).context("Outside workspace")?.path;
            ensure!(roots.insert(path, root).is_none(), "Duplicate snapshot");
            let before = Stamp::read(path);
            total += verify(root, snapshot)?;
            ensure!(total <= 4 * LIMIT, "Workspace edit is too large");
            if snapshot.digest.is_some() {
                let stamp = before.context("File unavailable")?;
                check(path, stamp)?;
                plan.stamps.insert(path.clone(), stamp);
                plan.files
                    .insert(path.clone(), Origin::Existing(path.clone()));
            }
        }
        let mut replaced = HashMap::new();
        for op in operations {
            let path = match op {
                Operation::Rename { path, .. }
                | Operation::Delete { path, .. }
                | Operation::Create { path, .. } => path,
            };
            let root = (*roots.get(path).context("Missing file snapshot")?).clone();
            let (from, to, bytes, discard) = match op {
                Operation::Create { contents, .. } => {
                    ensure!(!plan.files.contains_key(path), "File already exists");
                    let bytes = BASE64_STANDARD.decode(contents)?;
                    total += bytes.len();
                    ensure!(
                        bytes.len() <= LIMIT && total <= 4 * LIMIT,
                        "Workspace edit is too large"
                    );
                    plan.files
                        .insert(path.clone(), Origin::Created(bytes.clone()));
                    (sibling(path)?, path.clone(), Some(bytes), false)
                }
                Operation::Rename { new_path, .. } => {
                    ensure!(
                        roots.get(new_path) == Some(&&root) && !plan.files.contains_key(new_path),
                        "Invalid move destination"
                    );
                    let origin = plan.files.remove(path).context("Missing source")?;
                    plan.files.insert(new_path.clone(), origin);
                    (path.clone(), new_path.clone(), None, false)
                }
                Operation::Delete {
                    replaced: overwrite,
                    ..
                } => {
                    if let Origin::Existing(source) =
                        plan.files.remove(path).context("Missing source")?
                    {
                        if *overwrite {
                            let permissions = source.metadata()?.permissions();
                            ensure!(!permissions.readonly(), "Cannot replace a read-only file");
                            replaced.insert(path, permissions);
                        }
                        plan.deleted.push(source);
                    }
                    (path.clone(), sibling(path)?, None, true)
                }
            };
            let permissions = replaced.remove(&to);
            plan.moves.push(Move {
                permissions,
                root,
                from,
                to,
                bytes,
                discard,
            });
        }
        Ok(plan)
    }

    pub fn commit(mut self) -> Result<Vec<Backup>> {
        let mut completed = Vec::new();
        for step in &self.moves {
            let result = step.apply(&mut self.stamps).and_then(|stamp| {
                completed.push(stamp);
                check(&step.to, stamp)
            });
            if let Err(error) = result {
                self.rollback(&completed)
                    .with_context(|| format!("{error}. Rollback interrupted"))?;
                return Err(error);
            }
        }
        Ok(self
            .moves
            .into_iter()
            .zip(completed)
            .filter(|(step, _)| step.discard)
            .map(|(step, stamp)| Backup {
                root: step.root,
                path: step.to,
                stamp,
            })
            .collect())
    }

    fn rollback(&self, completed: &[Stamp]) -> Result<()> {
        for (index, stamp) in completed.iter().enumerate().rev() {
            let done = &self.moves[index];
            // If a path has been reclaimed, further inverses could target
            // an unrelated file. Leave everything still pending recoverable.
            let result = check(&done.to, *stamp)
                .and_then(|()| operations::move_file(&done.root, &done.to, &done.from));
            if let Err(error) = result {
                let paths = self.moves[..=index]
                    .iter()
                    .map(|step| step.to.display().to_string())
                    .collect::<Vec<_>>();
                bail!("{error}. Check these paths: {}", paths.join(", "));
            }
            if done.bytes.is_some() {
                check(&done.from, *stamp)?;
                operations::trash(&done.root, &done.from)
                    .with_context(|| format!("Check temporary file {}", done.from.display()))?;
            }
        }
        Ok(())
    }
}

fn check(path: &Path, expected: Stamp) -> Result<()> {
    ensure!(
        path.symlink_metadata()?.is_file() && Stamp::read(path) == Some(expected),
        "File changed during edit: {}",
        path.display()
    );
    Ok(())
}

pub struct Backup {
    root: PathBuf,
    pub path: PathBuf,
    stamp: Stamp,
}

impl Backup {
    pub fn trash(self) -> Result<()> {
        check(&self.path, self.stamp)?;
        operations::trash(&self.root, &self.path)
    }
}

impl Move {
    fn apply(&self, stamps: &mut HashMap<PathBuf, Stamp>) -> Result<Stamp> {
        let stamp = if let Some(bytes) = &self.bytes {
            let mut file = operations::create_file(&self.root, &self.from)?;
            let write = (|| {
                if let Some(permissions) = &self.permissions {
                    file.set_permissions(permissions.clone())?;
                }
                file.write_all(bytes)?;
                file.sync_all()
            })();
            let stamp = Stamp::new(&file.metadata()?).context("No timestamp")?;
            drop(file);
            if let Err(error) = write {
                check(&self.from, stamp)?;
                operations::trash(&self.root, &self.from)
                    .with_context(|| format!("Check temporary file {}", self.from.display()))?;
                return Err(error.into());
            }
            stamp
        } else {
            stamps
                .remove(&self.from)
                .context("Missing source identity")?
        };
        check(&self.from, stamp)?;
        if let Err(error) = operations::move_file(&self.root, &self.from, &self.to) {
            if self.bytes.is_some() {
                check(&self.from, stamp)?;
                operations::trash(&self.root, &self.from)
                    .with_context(|| format!("Check temporary file {}", self.from.display()))?;
            }
            return Err(error);
        }
        stamps.insert(self.to.clone(), stamp);
        Ok(stamp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(path: &Path) -> Snapshot {
        Snapshot {
            path: path.to_owned(),
            version: None,
            digest: fs::read(path)
                .ok()
                .map(|b| format!("{:x}", Sha256::digest(b))),
        }
    }

    fn rename(from: &Path, to: &Path) -> Operation {
        Operation::Rename {
            path: from.to_owned(),
            new_path: to.to_owned(),
        }
    }

    #[test]
    fn late_collision_rolls_back_moves_and_preserves_both_writers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = canonicalize(dir.path())?;
        let [a, b, c] = ["a", "b", "c"].map(|s| root.join(s));
        fs::write(&a, "source")?;
        fs::write(&b, "second")?;
        let plan = Plan::prepare(
            &Project::single(root),
            &[snapshot(&a), snapshot(&b), snapshot(&c)],
            &[
                Operation::Delete {
                    path: b.clone(),
                    replaced: true,
                },
                rename(&a, &b),
                rename(&b, &c),
            ],
        )?;
        fs::write(&c, "racing writer")?;
        assert!(plan.commit().is_err());
        assert_eq!(fs::read(&a)?, b"source");
        assert_eq!(fs::read(&b)?, b"second");
        assert_eq!(fs::read(&c)?, b"racing writer");
        Ok(())
    }

    #[test]
    fn rollback_stops_when_another_writer_reclaims_a_name() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = canonicalize(dir.path())?;
        let [a, b, c] = ["a", "b", "c"].map(|s| root.join(s));
        fs::write(&a, "source")?;
        let mut plan = Plan::prepare(
            &Project::single(root),
            &[snapshot(&a), snapshot(&b), snapshot(&c)],
            &[rename(&a, &b), rename(&b, &c)],
        )?;
        let stamps = [
            plan.moves[0].apply(&mut plan.stamps)?,
            plan.moves[1].apply(&mut plan.stamps)?,
        ];
        fs::write(&b, "another writer")?;
        assert!(plan.rollback(&stamps).is_err());
        assert!(!a.exists());
        assert_eq!(fs::read(&b)?, b"another writer");
        assert_eq!(fs::read(&c)?, b"source");
        Ok(())
    }

    #[test]
    fn replacement_preserves_original_backup_and_permissions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = canonicalize(dir.path())?;
        let a = root.join("test");
        fs::write(&a, "old")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&a, fs::Permissions::from_mode(0o700))?;
        }
        let permissions = a.metadata()?.permissions();
        let plan = Plan::prepare(
            &Project::single(root),
            &[snapshot(&a)],
            &[
                Operation::Delete {
                    path: a.clone(),
                    replaced: true,
                },
                Operation::Create {
                    path: a.clone(),
                    contents: BASE64_STANDARD.encode([0, 1, 255]),
                },
            ],
        )?;
        let backups = plan.commit()?;
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0].path)?, b"old");
        assert_eq!(fs::read(&a)?, [0, 1, 255]);
        assert_eq!(a.metadata()?.permissions(), permissions);
        Ok(())
    }

    #[test]
    fn stale_files_and_protected_paths_reject_the_batch_before_any_move() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = canonicalize(dir.path())?;
        let [a, b] = ["a", "b"].map(|s| root.join(s));
        let project = Project::single(root.clone());
        fs::write(&a, "source")?;
        let initial = snapshot(&a);
        let plan = Plan::prepare(&project, &[snapshot(&a), snapshot(&b)], &[rename(&a, &b)])?;
        fs::write(&a, "changed")?;
        assert!(plan.commit().is_err());
        assert!(Plan::prepare(&project, &[initial, snapshot(&b)], &[rename(&a, &b)]).is_err());
        assert!(Plan::prepare(&project, &[snapshot(&root.join(".git"))], &[]).is_err());
        assert!(Plan::prepare(&project, &[snapshot(&root.join("../other"))], &[]).is_err());
        assert_eq!(fs::read(&a)?, b"changed");
        assert!(!b.exists());
        Ok(())
    }
}
