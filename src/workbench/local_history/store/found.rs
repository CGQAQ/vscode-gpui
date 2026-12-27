//! Another program, or Git, can give a file a new name. Its entries go along,
//! but only if it is certain which file it is now.
use super::*;

/// How many files are looked at.
const MOST: usize = 200_000;

/// What the system knows a file by, also under another name. A number can be
/// used again after a deletion, so the time of its creation counts too.
pub(super) fn identity(path: &Path) -> Option<String> {
    let meta = regular(path).ok()??;
    let born = millis(meta.created().ok()?)?;
    #[cfg(unix)]
    let number = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(windows)]
    let number = {
        let info = information(path).ok()?;
        u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow)
    };
    Some(format!("{born:x}-{number:x}"))
}

fn millis(time: std::time::SystemTime) -> Option<i64> {
    let time = time.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(time.as_millis()).ok()
}

/// A file with entries that is gone.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Lost {
    pub path: PathBuf,
    /// Its last entry.
    time: i64,
    digest: String,
    len: u64,
    file: Option<String>,
    /// Many files are empty.
    blank: bool,
}

impl Lost {
    fn born(&self) -> Option<&str> {
        self.file.as_ref()?.split('-').next()
    }

    fn is(&self, path: &Path, born: i64) -> bool {
        self.born() == Some(&*format!("{born:x}")) && self.file == identity(path)
    }

    fn had(&self, path: &Path, len: u64) -> bool {
        !self.blank
            && self.len == len
            && matches!(read(path, MAX_BYTES), Ok(Some(now)) if digest(&self.path, &now.text) == self.digest)
    }
}

/// Where a file is now.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Found {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The system says so. Its text can be another one by now.
    pub same: bool,
}

impl Store {
    /// The files that are gone without a deletion in this app.
    pub(in crate::workbench) fn lost(&self) -> Result<Vec<Lost>> {
        let mut seen = HashSet::new();
        let mut lost = vec![];
        for entry in self.list()? {
            if !seen.insert(entry.path.clone())
                || entry.deleted
                || entry.event == Event::Deleted
                // A drive can be away for a while.
                || !(self.project.folder(&entry.path)).is_some_and(|root| root.path.is_dir())
                || !is_gone(&entry.path)
            {
                continue;
            }
            let Ok(text) = self.snapshot(&entry) else {
                continue;
            };
            lost.push(Lost {
                time: entry.time,
                len: text.len() as u64,
                blank: text.trim().is_empty(),
                digest: entry.digest,
                file: entry.file,
                path: entry.path,
            });
        }
        Ok(lost)
    }

    /// Whether one of these can be what a lost file is now. The other files
    /// have to be looked at as well if only the text says so.
    pub(in crate::workbench) fn suspects(&self, lost: &[Lost], paths: &[PathBuf]) -> bool {
        paths.iter().any(|path| {
            let Ok(meta) = path.symlink_metadata() else {
                return false;
            };
            let born = meta.created().ok().and_then(millis).unwrap_or_default();
            lost.iter()
                .any(|old| old.had(path, meta.len()) || old.is(path, born))
        })
    }

    /// Look for lost files in the workspace. One that could be two files, or
    /// two that could be one, stay as they are.
    pub(in crate::workbench) fn find(&self, lost: &[Lost]) -> Result<Vec<Found>> {
        let known: HashSet<_> = self.list()?.into_iter().map(|entry| entry.path).collect();
        let mut same = vec![];
        let mut alike: Vec<Vec<(PathBuf, i64)>> = vec![vec![]; lost.len()];
        let mut count = 0;
        let mut folders: Vec<_> = (self.project.folders.iter())
            .map(|folder| folder.path.clone())
            .collect();
        let mut seen = HashSet::new();
        while let Some(folder) = folders.pop() {
            // One folder of the workspace can be in another one.
            if !seen.insert(folder.clone()) {
                continue;
            }
            // A folder that can't be read could have another one.
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                let name = entry.file_name();
                if meta.is_symlink() || !allowed(name.as_ref()) || is_made(name.as_ref()) {
                    continue;
                }
                count += 1;
                if meta.is_dir() {
                    folders.push(path);
                    continue;
                }
                let born = meta.created().ok().and_then(millis).unwrap_or_default();
                let changed = meta.modified().ok().and_then(millis).unwrap_or_default();
                for (old, alike) in lost.iter().zip(&mut alike) {
                    if old.is(&path, born) {
                        same.push(Found {
                            from: old.path.clone(),
                            to: path.clone(),
                            same: true,
                        });
                    } else if old.had(&path, meta.len()) {
                        alike.push((path.clone(), born.max(changed)));
                    }
                }
            }
            if count > MOST {
                // Another copy may be in the rest.
                return Ok(same);
            }
        }
        let texts = lost.iter().zip(&alike).filter_map(|(old, alike)| {
            let [(to, since)] = alike.as_slice() else {
                return None;
            };
            let certain = *since >= old.time
                && !known.contains(to)
                && !same
                    .iter()
                    .any(|found| found.from == old.path || found.to == *to);
            certain.then(|| Found {
                from: old.path.clone(),
                to: to.clone(),
                same: false,
            })
        });
        let texts: Vec<_> = texts.collect();
        let is_only =
            |found: &&Found| texts.iter().filter(|other| other.to == found.to).count() == 1;
        same.extend(texts.iter().filter(is_only).cloned());
        Ok(same)
    }
}

impl Store {
    /// Entries of these files go along. The files are where they should be
    /// already.
    pub(in crate::workbench) fn plan_found(
        &self,
        found: &[Found],
        enabled: impl Fn(&Path) -> bool,
    ) -> Result<Option<Moves>> {
        let known = self.of_files(found.iter().map(|found| &*found.from))?;
        let can_go = |found: &&Found| {
            enabled(&found.from)
                && enabled(&found.to)
                && is_gone(&found.from)
                && known.iter().any(|entry| entry.path == found.from)
        };
        let mut files = HashMap::new();
        for found in found.iter().filter(can_go) {
            if let Ok(Some(meta)) = regular(&found.to)
                && let Some(stamp) = Stamp::new(&meta)
            {
                files.insert(found.from.clone(), (found.to.clone(), Some(stamp)));
            }
        }
        let same = found.iter().filter(|found| found.same);
        if files.is_empty() {
            return Ok(None);
        }
        Ok(Some(Moves {
            previous: self.touched(&files)?,
            files,
            reused: HashSet::new(),
            same: same.map(|found| found.from.clone()).collect(),
        }))
    }
}

pub(super) fn is_gone(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}
