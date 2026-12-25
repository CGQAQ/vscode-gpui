//! The index is committed last, under the install lock. Only installed
//! archives and small integrity receipts are eligible, never extension roots,
//! settings, storage, development paths or free-form download descriptions.
use super::*;
use crate::installed::behind_links::open_in;

const CACHE: &str = ".offline-versions";
const METADATA: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 24;
const PER_EXTENSION: usize = 3;
const TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const RECEIPTS: usize = 512;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub(super) id: String,
    pub(super) version: String,
    pub(super) hash: String,
    pub(super) origin: Origin,
    size: u64,
}

impl Record {
    pub(super) fn path(&self, dir: &Path) -> PathBuf {
        dir.join(CACHE).join(format!("{}.vsix", self.hash))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            identity(&self.id)? == self.id
                && self.version.len() <= 128
                && Version::parse(&self.version).is_ok()
                && self.hash.len() == 64
                && self
                    .hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && self.size > 0
                && self.size <= vsix::MAX_ARCHIVE,
            "Invalid extension receipt"
        );
        Ok(())
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Index {
    pub(super) active: Vec<Record>,
    pub(super) previous: Vec<Record>,
}

impl Index {
    pub(super) fn read(dir: &Path) -> Result<Self> {
        let cache = dir.join(CACHE);
        if !profiles::folder(&cache)? {
            return Ok(Self::default());
        }
        let path = cache.join("index.json");
        match path.symlink_metadata() {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            other => ensure!(other?.len() <= METADATA, "Extension cache index too large"),
        }
        let file = open_in(&cache, "index.json")?;
        let index: Self = crate::small_file::read(file.take(METADATA + 1))
            .context("Cannot read the offline extension index")?;
        for entry in index.active.iter().chain(&index.previous) {
            entry.validate()?;
        }
        let mut limited = index.clone();
        limited.limit();
        ensure!(index == limited, "Invalid offline extension cache index");
        Ok(index)
    }

    fn limit(&mut self) {
        let mut current = BTreeSet::new();
        self.active.retain(|r| current.insert(r.id.clone()));
        self.active.truncate(RECEIPTS);
        let mut counts = BTreeMap::<String, usize>::new();
        let mut hashes = BTreeSet::new();
        let mut bytes = 0;
        self.previous.retain(|record| {
            let count = counts.entry(record.id.clone()).or_default();
            if *count >= PER_EXTENSION
                || bytes + record.size > TOTAL_BYTES
                || !hashes.insert(record.hash.clone())
            {
                return false;
            }
            *count += 1;
            bytes += record.size;
            true
        });
        self.previous.truncate(MAX_ENTRIES);
    }
}

pub(in crate::installed::plan) struct History {
    dir: PathBuf,
    before: Index,
    after: Index,
    changed: Vec<Record>,
}

impl History {
    pub(in crate::installed::plan) fn prepare(plan: &Plan) -> Result<Self> {
        let before = Index::read(&plan.dir)?;
        let mut after = before.clone();
        let mut changed = Vec::new();
        for p in &plan.packages {
            let id = &p.staged.id;
            if let Some(version) = plan.previous.get(id) {
                let path = plan.path(id);
                let hash = &plan.previous_hashes[id];
                ensure!(
                    profiles::digest(&path, io::sink())? == *hash,
                    "Live package {id} changed before publication"
                );
                let origin = if let Some(active) = before.active.iter().find(|r| r.id == *id) {
                    ensure!(
                        active.hash == *hash && active.version == *version,
                        "{id} does not match its installation receipt. Reinstall it before updating."
                    );
                    active.origin.clone()
                } else {
                    Origin::Unrecorded
                };
                let record = Record {
                    id: id.clone(),
                    version: version.clone(),
                    hash: hash.clone(),
                    origin,
                    size: path.symlink_metadata()?.len(),
                };
                record.validate()?;
                after.previous.insert(0, record.clone());
                changed.push(record);
            } else {
                // Reinstallation cannot resurrect a previous uninstall's history.
                after.previous.retain(|r| r.id != *id);
            }
            after.previous.retain(|r| r.hash != p.hash);
            after.active.insert(
                0,
                Record {
                    id: id.clone(),
                    version: p.staged.version.clone(),
                    hash: p.hash.clone(),
                    origin: p.staged.origin.clone(),
                    size: p.staged.file.as_file().metadata()?.len(),
                },
            );
        }
        after.limit();
        Ok(Self {
            dir: plan.dir.clone(),
            before,
            after,
            changed,
        })
    }

    pub(in crate::installed::plan) fn publish(self, recovery: Option<&Path>) -> Result<()> {
        let cache = self.dir.join(CACHE);
        if !profiles::folder(&cache)? {
            fs::create_dir(&cache)?;
        }
        ensure!(
            self.before == Index::read(&self.dir)?,
            "Extension history changed"
        );
        let mut staged = Vec::new();
        for record in &self.changed {
            let original = recovery
                .context("Missing extension backup")?
                .join(format!("{}.vsix", record.id));
            if !self.after.previous.contains(record) {
                ensure!(
                    profiles::digest(&original, io::sink())? == record.hash,
                    "Live package changed during publication"
                );
                continue;
            }
            let mut file = NamedTempFile::new_in(&cache)?;
            ensure!(
                profiles::digest(&original, &mut file)? == record.hash,
                "Live package changed during publication"
            );
            file.as_file().sync_all()?;
            staged.push((record.path(&self.dir), file));
        }
        let mut index = NamedTempFile::new_in(&cache)?;
        crate::small_file::write(&mut index, &self.after)?;
        ensure!(
            index.as_file().metadata()?.len() <= METADATA,
            "Extension receipts too large"
        );
        index.as_file().sync_all()?;
        let mut written = Vec::new();
        let save = (|| -> Result<()> {
            for (path, file) in staged {
                crate::long_path::persist_new(file, &path).context("Cannot save prior VSIX")?;
                written.push(path);
            }
            crate::document::replace(index, &cache.join("index.json"))?;
            Ok(())
        })();
        if save.is_err() {
            for path in written {
                let _ = fs::remove_file(path);
            }
        }
        save?;
        // Never traverse arbitrary entries, nor delete anything outside our
        // digest-addressed archive set.
        for expired in self.before.previous {
            if !self.after.previous.iter().any(|r| r.hash == expired.hash) {
                let _ = fs::remove_file(expired.path(&self.dir));
            }
        }
        Ok(())
    }
}

/// The extensions that took the place of another version.
pub(crate) fn replaced(dir: &Path) -> Result<BTreeSet<String>> {
    let previous = Index::read(dir)?.previous;
    Ok(previous.into_iter().map(|record| record.id).collect())
}

// Called after explicit uninstall, while the installation lock is held.
pub(crate) fn forget(dir: &Path, id: &str) -> Result<()> {
    change(dir, id, |after, id| {
        after.active.retain(|r| r.id != id);
        after.previous.retain(|r| r.id != id);
    })
}

/// Another package is in the place of this extension, and no installation in
/// this folder put it there. The older versions stay.
pub(crate) fn outdate(dir: &Path, id: &str) -> Result<()> {
    change(dir, id, |after, id| after.active.retain(|r| r.id != id))
}

fn change(dir: &Path, id: &str, change: impl FnOnce(&mut Index, &str)) -> Result<()> {
    let id = identity(id)?;
    let before = Index::read(dir)?;
    let mut after = before.clone();
    change(&mut after, &id);
    if before != after {
        History {
            dir: dir.to_owned(),
            before,
            after,
            changed: vec![],
        }
        .publish(None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_prioritizes_recent_entries_without_exceeding_total_bytes_or_count() {
        let entry = |i, size| Record {
            id: format!("fixture.p{i}"),
            version: "1.0.0".into(),
            hash: format!("{i:064x}"),
            size,
            origin: Origin::Local,
        };
        let mut index = Index::default();
        index.previous.extend((0..40).map(|i| entry(i, 512)));
        index.limit();
        assert_eq!(index.previous.len(), MAX_ENTRIES);
        assert_eq!(index.previous.last().unwrap().id, "fixture.p23");
        index.previous.insert(0, entry(55, TOTAL_BYTES - 512));
        index.limit();
        assert_eq!(index.previous.len(), 2);
        assert_eq!(index.previous[0].id, "fixture.p55");
        assert_eq!(index.previous[1].id, "fixture.p0");
    }
}
