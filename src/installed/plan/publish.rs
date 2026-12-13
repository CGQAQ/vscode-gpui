//! The host has validated the staged archives. Publish dependencies
//! without overwriting, then replace existing packages under one lock.
use super::*;

enum Undo {
    Remove,
    Restore(PathBuf),
}

struct Published {
    path: PathBuf,
    stamp: Stamp,
    undo: Undo,
}

impl Published {
    fn revert(self) -> Result<()> {
        ensure!(
            stamp(&self.path)? == self.stamp,
            "Installed package changed during rollback"
        );
        match self.undo {
            Undo::Remove => fs::remove_file(self.path)?,
            Undo::Restore(backup) => fs::rename(backup, self.path)?,
        }
        Ok(())
    }
}

impl Plan {
    pub(super) fn commit_with(
        mut self,
        loaded: impl Fn(&str, &str) -> bool,
        mut replace: impl FnMut(NamedTempFile, &Path) -> Result<()>,
    ) -> Result<Vec<PathBuf>> {
        let _lock = lock(&self.dir)?;
        self.check()?;
        for package in &self.packages {
            ensure!(
                profiles::digest(package.staged.file.path(), io::sink())? == package.hash,
                "The staged VSIX changed after review"
            );
        }
        ensure!(self.missing()?.is_empty(), "Unresolved dependencies");
        for (id, version) in &self.required {
            ensure!(
                loaded(id, version),
                "{id} {version} was rejected by the extension host. Check Output."
            );
        }
        // Cache publication is the last operation. Keep every replaced file
        // recoverable on the same filesystem until the cache index commits.
        let history = offline::History::prepare(&self)?;
        let mut backups = BTreeMap::new();
        let recovery = if !self.previous.is_empty() {
            let recovery = tempfile::Builder::new()
                .prefix(".rollback-")
                .tempdir_in(&self.dir)?;
            for id in self.previous.keys() {
                let path = self.path(id);
                let backup = recovery.path().join(format!("{id}.vsix"));
                if fs::hard_link(&path, &backup).is_ok() {
                    ensure!(
                        stamp(&backup)? == self.originals[&path],
                        "Changed extension {id}"
                    );
                } else {
                    // Some filesystems do not support hard links.
                    let mut copy = File::create_new(&backup)?;
                    ensure!(
                        profiles::digest(&path, &mut copy)? == self.previous_hashes[id],
                        "Changed extension {id}"
                    );
                    copy.sync_all()?;
                }
                backups.insert(id.clone(), backup);
            }
            Some(recovery)
        } else {
            None
        };
        let mut paths = self.originals.keys().cloned().collect::<Vec<_>>();
        let mut published = Vec::new();
        if self.previous.is_empty() {
            // For a new install the requested root follows its dependencies.
            self.packages.rotate_left(1);
        } else {
            self.packages
                .sort_by_key(|p| self.previous.contains_key(&p.staged.id));
        }
        let result = (|| -> Result<()> {
            for package in self.packages {
                let staged = package.staged;
                ensure!(
                    stamp(staged.file.path())? == package.stamp,
                    "Pending package changed"
                );
                if self.previous.contains_key(&staged.id) {
                    let path = self.dir.join(format!("{}.vsix", staged.id));
                    ensure!(
                        stamp(&path)? == self.originals[&path],
                        "Installed package changed"
                    );
                    replace(staged.file, &path)?;
                    if let Some(backup) = backups.remove(&staged.id) {
                        published.push(Published {
                            path,
                            stamp: package.stamp,
                            undo: Undo::Restore(backup),
                        });
                    }
                } else {
                    let path = staged.install()?;
                    paths.push(path.clone());
                    published.push(Published {
                        path,
                        stamp: package.stamp,
                        undo: Undo::Remove,
                    });
                }
            }
            if let Some(guard) = &self.offline {
                guard.check_published(&self.dir)?;
            }
            history.publish(recovery.as_ref().map(|dir| dir.path()))
        })();
        if let Err(error) = result {
            let mut failed = Vec::new();
            for package in published.into_iter().rev() {
                let path = package.path.clone();
                if package.revert().is_err() {
                    failed.push(path);
                }
            }
            if !failed.is_empty() {
                let retained = recovery
                    .map(|dir| format!(" Backups retained at {}.", dir.keep().display()))
                    .unwrap_or_default();
                anyhow::bail!("{error:#}. Could not restore {failed:?}.{retained}");
            }
            return Err(error);
        }
        paths.sort();
        Ok(paths)
    }
}
