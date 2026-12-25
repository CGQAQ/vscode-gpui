//! Copy files off the UI thread. A cancelled copy never publishes a partial
//! destination. Remove only entries we created, never an arbitrary subtree.
use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io::{Read, Write},
    sync::atomic::Ordering,
};

const MAX_ENTRIES: usize = 1_000_000;

pub struct Staged {
    /// The workspace folders of the targets.
    roots: Vec<PathBuf>,
    created: Vec<Created>,
    /// The temporary folders. They were created first.
    folders: usize,
    /// The copies of the entries. A move on one disk has none.
    pub(super) top: Vec<Option<(PathBuf, Stamp)>>,
}

struct Created {
    /// The place in `roots`.
    root: usize,
    path: PathBuf,
    identity: Identity,
    // Directories are only removed when empty. Files must be unchanged.
    stamp: Option<Stamp>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        for item in self.created.iter().rev() {
            let root = &self.roots[item.root];
            let Ok(meta) = inspect(root, &item.path) else {
                continue;
            };
            if Identity::read(&meta).ok().as_ref() != Some(&item.identity)
                || (meta.is_file() && Stamp::new(&meta) != item.stamp)
            {
                continue;
            }
            if let Err(error) = operations::remove_staged(root, &item.path, meta.is_dir()) {
                eprintln!(
                    "Cannot clear Explorer staging entry {}: {error}",
                    item.path.display()
                );
            }
        }
    }
}

struct CopyJob<'a> {
    cancel: &'a AtomicBool,
    /// What moves stays as old as it was.
    keeps_time: bool,
    sources: Vec<Source>,
    buffer: Vec<u8>,
}

impl Staged {
    pub(super) fn copy(plan: &Plan, cancel: &AtomicBool) -> Result<Self> {
        let mut job = CopyJob {
            cancel,
            keeps_time: plan.action == Action::Move,
            sources: Vec::new(),
            buffer: vec![0; 128 * 1024],
        };
        job.check()?;
        let mut id = [0; 16];
        SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| anyhow::anyhow!("Cannot create a temporary name"))?;
        let name = format!(".gpui-copy-{:032x}", u128::from_ne_bytes(id));
        let mut staged = Self {
            roots: plan.targets.iter().map(|to| to.root.clone()).collect(),
            created: vec![],
            folders: 0,
            top: Vec::new(),
        };
        let mut folders = vec![None; plan.targets.len()];
        for item in plan.entries.iter().filter(|item| plan.is_copied(item)) {
            let folder = &mut folders[item.target];
            if folder.is_none() {
                let to = &plan.targets[item.target];
                let path = operations::private_folder(&to.root, &to.folder, &name)?;
                staged.track(item.target, path.clone(), &inspect(&to.root, &path)?)?;
                staged.folders += 1;
                *folder = Some(path);
            }
        }
        for (index, item) in plan.entries.iter().enumerate() {
            let folder = folders[item.target].as_ref();
            let Some(folder) = folder.filter(|_| plan.is_copied(item)) else {
                staged.top.push(None);
                continue;
            };
            let to = (item.target, &*folder.join(index.to_string()));
            job.copy(&item.source.root, item.from(), &mut staged, to, 0)?;
            let stamp = Stamp::read(to.1).context("Missing staged copy")?;
            staged.top.push(Some((to.1.to_owned(), stamp)));
        }
        for source in &job.sources {
            job.check()?;
            source.verify()?;
        }
        for item in &staged.created {
            job.check()?;
            let meta = inspect(&staged.roots[item.root], &item.path)?;
            ensure!(
                Identity::read(&meta)? == item.identity
                    && (!meta.is_file() || Stamp::new(&meta) == item.stamp),
                "A staged copy changed before publication"
            );
        }
        Ok(staged)
    }

    fn track(&mut self, root: usize, path: PathBuf, meta: &fs::Metadata) -> Result<()> {
        self.created.push(Created {
            root,
            path,
            identity: Identity::read(meta)?,
            stamp: Stamp::new(meta),
        });
        Ok(())
    }

    pub(super) fn published(&mut self) {
        self.created.truncate(self.folders); // Only the empty folders remain.
    }
}

impl CopyJob<'_> {
    fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Copy canceled");
        Ok(())
    }

    fn copy(
        &mut self,
        root: &Path,
        path: &Path,
        staged: &mut Staged,
        (target, to): (usize, &Path),
        depth: usize,
    ) -> Result<()> {
        self.check()?;
        ensure!(
            depth <= 128 && self.sources.len() < MAX_ENTRIES,
            "Copy up to 1,000,000 files and folders at a time, 128 levels deep"
        );
        let staged_root = &staged.roots[target].clone();
        let meta = inspect(root, path)?;
        let stamp = Stamp::new(&meta).context("Missing timestamp")?;
        self.sources.push(Source {
            root: root.to_owned(),
            path: path.to_owned(),
            stamp,
            folder: meta.is_dir(),
            outside: false,
        });
        if meta.is_dir() {
            operations::private_folder(
                staged_root,
                to.parent().unwrap(),
                to.file_name()
                    .unwrap()
                    .to_str()
                    .context("Invalid folder name")?,
            )?;
            staged.track(target, to.to_owned(), &inspect(staged_root, to)?)?;
            for child in path.read_dir()? {
                let child = child?;
                self.copy(
                    root,
                    &child.path(),
                    staged,
                    (target, &to.join(child.file_name())),
                    depth + 1,
                )?;
            }
        } else {
            let mut input = operations::open_config(root, path)?;
            ensure!(
                Stamp::new(&input.metadata()?) == Some(stamp),
                "File changed before copying"
            );
            let mut output = operations::create_file(staged_root, to)?;
            let result = (|| -> Result<()> {
                let mut copied = 0;
                loop {
                    self.check()?;
                    let read = input.read(&mut self.buffer)?;
                    if read == 0 {
                        break;
                    }
                    copied += read as u64;
                    ensure!(copied <= meta.len(), "File changed during copy");
                    output.write_all(&self.buffer[..read])?;
                }
                ensure!(
                    copied == meta.len() && Stamp::new(&input.metadata()?) == Some(stamp),
                    "File changed during copy"
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    // Preserve ordinary file permissions, never setuid/setgid.
                    output.set_permissions(fs::Permissions::from_mode(
                        meta.permissions().mode() & 0o777,
                    ))?;
                }
                if self.keeps_time {
                    let times = fs::FileTimes::new().set_modified(meta.modified()?);
                    output.set_times(times)?;
                }
                output.sync_all()?;
                Ok(())
            })();
            // Bind cleanup to the handle we created. A raced-in file at the same
            // path must never be mistaken for our own partial write.
            let written = Identity::read(&output.metadata()?)?;
            drop(output);
            let file = inspect(staged_root, to)?;
            ensure!(
                Identity::read(&file)? == written,
                "Staged file was replaced"
            );
            staged.track(target, to.to_owned(), &file)?;
            result?;
        }
        Ok(())
    }
}
