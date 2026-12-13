//! Only follow completed, exclusive Explorer moves. Moving the private
//! index never moves, copies or rewrites a snapshot or the working file.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Origin {
    // The immutable blob is keyed by the first path and the original bytes.
    paths: Vec<PathBuf>,
    blob: String,
}

impl Entry {
    pub(super) fn blob(&self) -> &str {
        self.moved
            .as_ref()
            .map_or(&self.digest, |origin| &origin.blob)
    }

    fn former(&self) -> &[PathBuf] {
        self.moved.as_ref().map_or(&[], |origin| &origin.paths)
    }

    pub(in crate::workbench) fn locations(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.path.as_path()).chain(self.former().iter().map(PathBuf::as_path))
    }

    pub(in crate::workbench) fn former_label(&self, project: &Project) -> String {
        let names = self
            .former()
            .iter()
            .filter(|path| *path != &self.path)
            .map(|path| project.relative(path).display().to_string())
            .collect::<Vec<_>>();
        if names.is_empty() {
            String::new()
        } else {
            format!(" · Previously {}", names.join(" → "))
        }
    }

    pub(super) fn valid_in(&self, store: &Store) -> bool {
        let hash = |s: &str| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit());
        hash(&self.digest)
            && hash(self.blob())
            && self
                .moved
                .as_ref()
                .is_none_or(|o| (1..=PER_FILE).contains(&o.paths.len()))
            && self.locations().all(|path| {
                store
                    .project
                    .folder(path)
                    .is_some_and(|f| path.strip_prefix(&f.path).is_ok_and(allowed))
            })
    }

    // Recheck the original blob and its current restore destination independently.
    pub(super) fn matches(&self, saved: &str) -> bool {
        digest(&self.path, saved) == self.digest
            && self.moved.as_ref().is_none_or(|o| {
                o.paths
                    .first()
                    .is_some_and(|path| digest(path, saved) == o.blob)
            })
    }

    fn retarget(&mut self, destination: &Path, saved: &str) -> bool {
        let origin = self.moved.get_or_insert_with(|| Origin {
            blob: self.digest.clone(),
            paths: Vec::new(),
        });
        if !origin.paths.contains(&self.path) {
            if origin.paths.len() >= PER_FILE {
                return false;
            }
            origin.paths.push(self.path.clone());
        }
        self.path = destination.to_owned();
        self.digest = digest(destination, saved);
        true
    }
}

pub(in crate::workbench) struct Moves {
    dir: PathBuf,
    previous: Vec<Entry>,
    files: HashMap<PathBuf, (PathBuf, Stamp)>,
}

impl Store {
    // Inspect only the bounded history index, never enumerate a moved tree.
    // Capture after any extension participant has returned and before the
    // exclusive filesystem rename. A canceled operation drops this plan.
    pub(in crate::workbench) fn plan_moves(
        &self,
        pairs: &[(&Path, &Path)],
        enabled: impl Fn(&Path) -> bool,
    ) -> Result<Option<Moves>> {
        let previous = self.list()?;
        let mut files = HashMap::new();
        let mut seen = HashSet::new();
        for entry in &previous {
            let path = &entry.path;
            if !seen.insert(path) {
                continue;
            }
            let Some(&(from, to)) = pairs.iter().find(|(from, _)| path.starts_with(from)) else {
                continue;
            };
            let destination = if path == from {
                to.to_owned()
            } else {
                to.join(path.strip_prefix(from)?)
            };
            if !enabled(path)
                || !enabled(&destination)
                || self.validate(path).is_err()
                || self.validate_name(&destination).is_err()
                || !matches!(fs::symlink_metadata(to), Err(e) if e.kind() == ErrorKind::NotFound)
            {
                continue;
            }
            if let Ok(Some(meta)) = regular(path)
                && meta.len() <= MAX_BYTES as u64
                && let Some(stamp) = Stamp::new(&meta)
            {
                files.insert(path.clone(), (destination, stamp));
            }
        }
        Ok((!files.is_empty()).then(|| Moves {
            dir: self.dir.clone(),
            previous,
            files,
        }))
    }

    // A successful disk move must never be converted to a file-operation
    // failure by a missing snapshot, a stale plan, or a full history index.
    pub(in crate::workbench) fn finish_moves(
        &self,
        plan: Moves,
        mut permitted: impl FnMut(&Path, usize) -> bool,
    ) -> Result<usize> {
        let Moves {
            dir,
            previous,
            files,
        } = plan;
        ensure!(
            self.dir == dir && self.list()? == previous,
            "Local history changed during move"
        );
        let mut approved = HashMap::new();
        let mut counts = HashMap::new();
        for row in &previous {
            *counts.entry(&row.path).or_insert(0usize) += 1;
        }
        for (path, (to, stamp)) in &files {
            // Do not attach a path's history to an unrelated replacement
            // file. A restored version need not be the most recent one.
            if permitted(path, 0)
                && permitted(to, 0)
                && matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
                && self.validate(to).is_ok()
                && let Ok(Some(current)) = read(to, MAX_BYTES)
                && current.stamp == *stamp
                && eligible(&current.text)
                && permitted(path, current.text.len())
                && permitted(to, current.text.len())
            {
                let expected = digest(path, &current.text);
                if previous
                    .iter()
                    .any(|r| &r.path == path && r.digest == expected)
                {
                    approved.insert(path, to);
                }
            }
        }
        let mut skipped = 0;
        let mut rows = previous.clone();
        for row in &mut rows {
            if !files.contains_key(&row.path) {
                continue;
            }
            // Keep existing destination history intact, even when retention
            // would otherwise evict it. Unmoved versions stay at their old name.
            if let Some(&to) = approved.get(&row.path)
                && counts.get(to).copied().unwrap_or(0) < PER_FILE
                && row.locations().all(|p| permitted(p, 0))
                && let Ok(saved) = self.snapshot(row)
                && row.locations().all(|p| permitted(p, saved.len()))
                && permitted(to, saved.len())
                && row.retarget(to, &saved)
            {
                *counts.entry(to).or_default() += 1;
            } else {
                skipped += 1;
            }
        }
        if rows != previous {
            // Reading many snapshots can take time. Recheck the moved files
            // and the private index immediately before publishing.
            for (from, to) in approved {
                self.validate(to)?;
                ensure!(
                    matches!(fs::symlink_metadata(from), Err(e) if e.kind() == ErrorKind::NotFound)
                        && regular(to)?.as_ref().and_then(Stamp::new) == Some(files[from].1),
                    "File changed during history update"
                );
            }
            ensure!(
                self.list()? == previous,
                "Local history changed during move"
            );
            self.write_index(&rows)?;
        }
        Ok(skipped)
    }
}
