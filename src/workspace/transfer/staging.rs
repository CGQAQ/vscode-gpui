//! Copy files off the UI thread. A cancelled copy never publishes a partial
//! destination. Remove only entries we created, never an arbitrary subtree.
use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io::{Read, Write},
    sync::atomic::Ordering,
};

const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;

pub struct Staged {
    root: PathBuf,
    created: Vec<Created>,
    pub(super) top: Vec<(PathBuf, Stamp)>,
}

struct Created {
    path: PathBuf,
    identity: Identity,
    // Directories are only removed when empty. Files must be unchanged.
    stamp: Option<Stamp>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        for item in self.created.iter().rev() {
            let Ok(meta) = inspect(&self.root, &item.path) else {
                continue;
            };
            if Identity::read(&meta).ok().as_ref() != Some(&item.identity)
                || (meta.is_file() && Stamp::new(&meta) != item.stamp)
            {
                continue;
            }
            if let Err(error) = operations::remove_staged(&self.root, &item.path, meta.is_dir()) {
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
    remaining: u64,
    sources: Vec<Source>,
    buffer: Vec<u8>,
}

impl Staged {
    pub(super) fn copy(plan: &Plan, cancel: &AtomicBool) -> Result<Self> {
        let mut job = CopyJob {
            cancel,
            remaining: MAX_BYTES,
            sources: Vec::new(),
            buffer: vec![0; 128 * 1024],
        };
        job.check()?;
        let mut id = [0; 16];
        SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| anyhow::anyhow!("Cannot create a temporary name"))?;
        let name = format!(".gpui-copy-{:032x}", u128::from_ne_bytes(id));
        let root = &plan.targets[0].root;
        let folder = operations::private_folder(root, plan.folder(), &name)?;
        let mut staged = Self {
            root: root.clone(),
            created: vec![],
            top: Vec::new(),
        };
        staged.track(folder.clone(), &inspect(root, &folder)?)?;
        for (index, item) in plan.entries.iter().enumerate() {
            let target = folder.join(index.to_string());
            job.copy(&item.source.root, item.from(), &mut staged, &target, 0)?;
            let stamp = Stamp::read(&target).context("Missing staged copy")?;
            staged.top.push((target, stamp));
        }
        for source in &job.sources {
            job.check()?;
            source.verify()?;
        }
        for item in &staged.created {
            job.check()?;
            let meta = inspect(&staged.root, &item.path)?;
            ensure!(
                Identity::read(&meta)? == item.identity
                    && (!meta.is_file() || Stamp::new(&meta) == item.stamp),
                "A staged copy changed before publication"
            );
        }
        Ok(staged)
    }

    fn track(&mut self, path: PathBuf, meta: &fs::Metadata) -> Result<()> {
        self.created.push(Created {
            path,
            identity: Identity::read(meta)?,
            stamp: Stamp::new(meta),
        });
        Ok(())
    }

    pub(super) fn published(&mut self) {
        self.created.truncate(1); // Only the empty staging folder remains.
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
        to: &Path,
        depth: usize,
    ) -> Result<()> {
        self.check()?;
        ensure!(
            depth <= 128 && self.sources.len() < MAX_ENTRIES,
            "Copy at most 10,000 entries, 128 levels deep"
        );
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
                &staged.root,
                to.parent().unwrap(),
                to.file_name()
                    .unwrap()
                    .to_str()
                    .context("Invalid folder name")?,
            )?;
            staged.track(to.to_owned(), &inspect(&staged.root, to)?)?;
            for child in path.read_dir()? {
                let child = child?;
                self.copy(
                    root,
                    &child.path(),
                    staged,
                    &to.join(child.file_name()),
                    depth + 1,
                )?;
            }
        } else {
            ensure!(meta.len() <= self.remaining, "Copy up to 1 GiB at a time");
            let mut input = operations::open_config(root, path)?;
            ensure!(
                Stamp::new(&input.metadata()?) == Some(stamp),
                "File changed before copying"
            );
            let mut output = operations::create_file(&staged.root, to)?;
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
                self.remaining -= copied;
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
                output.sync_all()?;
                Ok(())
            })();
            // Bind cleanup to the handle we created. A raced-in file at the same
            // path must never be mistaken for our own partial write.
            let written = Identity::read(&output.metadata()?)?;
            drop(output);
            let target = inspect(&staged.root, to)?;
            ensure!(
                Identity::read(&target)? == written,
                "Staged file was replaced"
            );
            staged.track(to.to_owned(), &target)?;
            result?;
        }
        Ok(())
    }
}
