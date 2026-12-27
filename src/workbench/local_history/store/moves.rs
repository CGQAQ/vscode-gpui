//! Only follow completed, exclusive filesystem moves. Moving the private
//! index never moves, copies or rewrites a snapshot or the working file.
use super::*;

/// How many earlier places of a file are known.
const MAX_ORIGINS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Origin {
    // The immutable blob is keyed by the first path and the original bytes.
    #[serde(with = "remote::written::list")]
    paths: Vec<PathBuf>,
    blob: String,
}

impl Entry {
    /// Where the file is, and where it was.
    pub(super) fn places(&mut self) -> impl Iterator<Item = &mut PathBuf> {
        let former = self.moved.iter_mut().flat_map(|origin| &mut origin.paths);
        former.chain([&mut self.path])
    }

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
            .map(|path| project.label(path))
            .collect::<Vec<_>>();
        if names.is_empty() {
            String::new()
        } else {
            format!(" · Previously {}", names.join(" → "))
        }
    }

    pub(super) fn has_valid_origin(&self) -> bool {
        let origin = self.moved.as_ref();
        origin.is_none_or(|o| (1..=MAX_ORIGINS).contains(&o.paths.len()))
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
            if origin.paths.len() >= MAX_ORIGINS {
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
    pub(super) previous: Vec<Entry>,
    /// The new places. There is no stamp if one of the two is on another
    /// computer. That one has moved the file already.
    pub(super) files: HashMap<PathBuf, (PathBuf, Option<Stamp>)>,
    pub(super) reused: HashSet<PathBuf>,
    /// Files that the system knows. They can have another text by now.
    pub(super) same: HashSet<PathBuf>,
}

impl Moves {
    pub(in crate::workbench) fn pairs(&self) -> Vec<(PathBuf, PathBuf)> {
        let pairs = self.files.iter();
        pairs
            .map(|(from, (to, _))| (from.clone(), to.clone()))
            .collect()
    }
}

impl Store {
    /// Add an entry to each file that took its history along. It tells where
    /// the file was before.
    pub(in crate::workbench) fn mark_moves(
        &self,
        pairs: &[(PathBuf, PathBuf)],
        limit: impl Fn(&Path) -> usize,
    ) -> Result<()> {
        let time = jiff::Timestamp::now().as_millisecond();
        for (from, to) in pairs {
            let Ok(Some(current)) = read(to, MAX_BYTES) else {
                continue;
            };
            let digest = digest(to, &current.text);
            let turn = self.turn()?;
            let mut shelf = self.shelf(to, &turn)?;
            // The text is there already, so this needs no new one.
            let Some(row) = (shelf.rows.iter())
                .find(|row| &row.path == to && row.digest == digest && row.former().contains(from))
                .cloned()
            else {
                continue;
            };
            let event = if from.parent() == to.parent() {
                Event::Renamed
            } else {
                Event::Moved
            };
            shelf.rows.insert(
                0,
                Entry {
                    time,
                    event,
                    name: None,
                    note: Some(crate::workspace::full_label(from)),
                    ..row
                },
            );
            let (mut count, most) = (0, limit(to));
            shelf.rows.retain(|row| {
                count += usize::from(&row.path == to);
                &row.path != to || count <= most
            });
            shelf.save()?;
        }
        Ok(())
    }

    /// The entries of some files, one file after the other.
    pub(super) fn of_files<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a Path>,
    ) -> Result<Vec<Entry>> {
        let paths: std::collections::BTreeSet<_> = paths.into_iter().collect();
        let mut shelves = HashMap::new();
        let mut rows = vec![];
        for path in paths {
            let known = match shelves.entry(self.file_folder(path)) {
                std::collections::hash_map::Entry::Occupied(known) => known.into_mut(),
                std::collections::hash_map::Entry::Vacant(new) => new.insert(self.beside(path)?),
            };
            let own = known.iter().filter(|row| row.path == path);
            rows.extend(own.filter(|row| self.knows(row)).cloned());
        }
        Ok(rows)
    }

    /// The entries of files that move, and of the places where they go.
    pub(super) fn touched(
        &self,
        files: &HashMap<PathBuf, (PathBuf, Option<Stamp>)>,
    ) -> Result<Vec<Entry>> {
        self.of_files(files.iter().flat_map(|(from, (to, _))| [&**from, &**to]))
    }

    // Inspect only the index of the history, never enumerate a moved tree.
    // Capture after any extension participant has returned and before the
    // exclusive filesystem rename. A canceled operation drops this plan.
    pub(in crate::workbench) fn plan_moves(
        &self,
        pairs: &[(&Path, &Path)],
        enabled: impl Fn(&Path) -> bool,
    ) -> Result<Option<Moves>> {
        self.plan_renames(pairs, None, enabled)
    }

    pub(in crate::workbench) fn plan_resource_moves(
        &self,
        plan: &workspace::resource::Plan,
        enabled: impl Fn(&Path) -> bool,
    ) -> Result<Option<Moves>> {
        self.plan_renames(&plan.renames(), Some(plan), enabled)
    }

    fn plan_renames(
        &self,
        pairs: &[(&Path, &Path)],
        batch: Option<&workspace::resource::Plan>,
        enabled: impl Fn(&Path) -> bool,
    ) -> Result<Option<Moves>> {
        if pairs.is_empty() {
            return Ok(None);
        }
        let is_far = |from: &Path, to: &Path| remote::is(from) || remote::is(to);
        let can_be_folder = |(from, to): &(&Path, &Path)| is_far(from, to) || from.is_dir();
        let known = match pairs.iter().any(can_be_folder) {
            true => self.list()?,
            false => self.of_files(pairs.iter().map(|(from, _)| *from))?,
        };
        let mut files = HashMap::new();
        let mut reused = HashSet::new();
        let mut seen = HashSet::new();
        for entry in &known {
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
            if is_far(from, to) {
                let has_moved = remote::is(path) || found::is_gone(path);
                if has_moved
                    && enabled(path)
                    && enabled(&destination)
                    && self.validate_name(&destination).is_ok()
                {
                    files.insert(path.clone(), (destination, None));
                }
                continue;
            }
            if !enabled(path)
                || !enabled(&destination)
                || self.validate(path).is_err()
                || self.validate_name(&destination).is_err()
                // A validated batch can move a checked occupant away before
                // publishing the new one. Explorer still requires vacancy.
                || !(matches!(fs::symlink_metadata(to), Err(e) if e.kind() == ErrorKind::NotFound)
                    || batch.is_some_and(|plan| plan.original_stamp(to).is_some()))
            {
                continue;
            }
            if let Ok(Some(meta)) = regular(path)
                && meta.len() <= MAX_BYTES as u64
                && let Some(stamp) = Stamp::new(&meta)
            {
                if batch.is_some_and(|plan| plan.files.contains_key(path)) {
                    reused.insert(path.clone());
                }
                files.insert(path.clone(), (destination, Some(stamp)));
            }
        }
        if files.is_empty() {
            return Ok(None);
        }
        Ok(Some(Moves {
            previous: self.touched(&files)?,
            files,
            reused,
            same: HashSet::new(),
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
            previous,
            files,
            reused,
            same,
        } = plan;
        // Swaps and rename-then-create batches can intentionally reuse a
        // source name. Never accept copies, links, or the old identity there.
        let departed = |path: &Path, stamp: Stamp| {
            matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
                || (reused.contains(path)
                    && matches!(regular(path), Ok(Some(meta))
                    if Stamp::new(&meta).is_some_and(|current| current != stamp)))
        };
        ensure!(
            self.touched(&files)? == previous,
            "Local history changed during move"
        );
        let mut approved = HashMap::new();
        for (path, (to, stamp)) in &files {
            let Some(stamp) = stamp else {
                if permitted(path, 0) && permitted(to, 0) {
                    approved.insert(path, to);
                }
                continue;
            };
            // Do not attach a path's history to an unrelated replacement
            // file. A restored version need not be the most recent one.
            if permitted(path, 0)
                && permitted(to, 0)
                && departed(path, *stamp)
                && self.validate(to).is_ok()
                && let Ok(Some(current)) = read(to, MAX_BYTES)
                && current.stamp == *stamp
                && eligible(&current.text)
                && permitted(path, current.text.len())
                && permitted(to, current.text.len())
            {
                let expected = digest(path, &current.text);
                if same.contains(path)
                    || previous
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
            if let Some(&to) = approved.get(&row.path)
                && row.locations().all(|p| permitted(p, 0))
                && let Ok(saved) = self.snapshot(row)
                && row.locations().all(|p| permitted(p, saved.len()))
                && permitted(to, saved.len())
                && row.retarget(to, &saved)
            {
                continue;
            }
            skipped += 1;
        }
        // Account for all departures before checking capacity. Two full
        // histories can swap names. If an incoming version would evict an
        // existing one, put it back and recheck its source for overflow.
        let mut counts = HashMap::new();
        for row in &rows {
            *counts.entry(row.path.clone()).or_insert(0usize) += 1;
        }
        while let Some((old, row)) = previous
            .iter()
            .zip(&mut rows)
            .rev()
            .find(|(old, row)| old.path != row.path && counts[&row.path] > self.limits.file)
        {
            *counts.entry(row.path.clone()).or_default() -= 1;
            *counts.entry(old.path.clone()).or_default() += 1;
            row.clone_from(old);
            skipped += 1;
        }
        if rows != previous {
            // Reading many snapshots can take time. Recheck the moved files
            // and the private index immediately before publishing.
            for (from, to) in approved {
                let Some(stamp) = files[from].1 else {
                    continue;
                };
                self.validate(to)?;
                ensure!(
                    departed(from, stamp)
                        && regular(to)?.as_ref().and_then(Stamp::new) == Some(stamp),
                    "File changed during history update"
                );
            }
            ensure!(
                self.touched(&files)? == previous,
                "Local history changed during move"
            );
            let moved = || previous.iter().zip(&rows).filter(|(old, row)| old != row);
            let gone: Vec<_> = moved().map(|(old, _)| old.clone()).collect();
            let come = moved().map(|(old, row)| (row.clone(), self.file(old)));
            self.change(&gone, come.collect())?;
        }
        Ok(skipped)
    }
}
