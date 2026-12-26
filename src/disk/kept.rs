//! Small files of other computers that the app needs again and again, such as
//! the settings of a folder. The newest answer stays here for all windows, so
//! nobody waits for it.
use super::{File, Loaded, Meta, there};
use anyhow::{Context as _, Result};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

struct Kept {
    there: Loaded,
    /// What this app wants to write. It counts already.
    next: Option<Vec<u8>>,
    /// Counts how often somebody would read something else.
    version: u64,
}

static KEPT: Mutex<BTreeMap<PathBuf, Kept>> = Mutex::new(BTreeMap::new());

fn all() -> MutexGuard<'static, BTreeMap<PathBuf, Kept>> {
    KEPT.lock().unwrap_or_else(|lock| lock.into_inner())
}

impl Loaded {
    fn bytes(&self) -> Option<&[u8]> {
        self.found.as_ref().ok()?.bytes.as_deref()
    }

    /// Whether this says something about the file, and not about the way to
    /// it.
    fn is_answer(&self) -> bool {
        use io::ErrorKind::{NotFound, PermissionDenied};
        (self.found.as_ref()).map_or_else(
            |(kind, _)| [NotFound, PermissionDenied].contains(kind),
            |_| true,
        )
    }

    fn reads_like(&self, other: &Self) -> bool {
        let kind = |file: &Self| file.found.as_ref().map(|_| ()).map_err(|(kind, _)| *kind);
        kind(self) == kind(other) && self.bytes() == other.bytes()
    }
}

/// An answer has come. Older ones about the same file are gone.
pub fn keep(file: Loaded) {
    if !file.is_answer() {
        return;
    }
    let mut all = all();
    match all.get_mut(&file.path) {
        // This can be from before the file is written.
        Some(kept) if kept.next.is_some() => {}
        Some(kept) => {
            kept.version += u64::from(!kept.there.reads_like(&file));
            kept.there = file;
        }
        None => {
            let kept = Kept {
                there: file,
                next: None,
                version: 1,
            };
            all.insert(kept.there.path.clone(), kept);
        }
    }
}

/// Another computer has a file with this text.
#[cfg(test)]
pub fn has(path: &Path, text: &str) {
    let meta = Meta {
        folder: false,
        file: true,
        len: text.len() as u64,
        modified: None,
    };
    let bytes = Some(text.as_bytes().to_vec());
    keep(Loaded {
        path: path.into(),
        found: Ok(File { meta, bytes }),
    });
}

/// It changes together with what the file says. It is 0 as long as nothing has
/// come.
pub fn version(path: &Path) -> u64 {
    all().get(path).map_or(0, |kept| kept.version)
}

/// The file with what is on its way to the other computer.
pub fn loaded(path: &Path) -> Option<Loaded> {
    let all = all();
    let kept = all.get(path)?;
    let Some(next) = &kept.next else {
        return Some(kept.there.clone());
    };
    let before = kept.there.found.as_ref().ok();
    let meta = Meta {
        folder: false,
        file: true,
        len: next.len() as u64,
        modified: before.and_then(|file| file.meta.modified),
    };
    Some(Loaded {
        path: path.to_owned(),
        found: Ok(File {
            meta,
            bytes: Some(next.clone()),
        }),
    })
}

/// The text of the file, if there is one and it has come.
pub fn text(path: &Path) -> Option<Result<String>> {
    let file = match loaded(path)?.found {
        Err((io::ErrorKind::NotFound, _)) => return None,
        Err((kind, text)) => return Some(Err(io::Error::new(kind, text).into())),
        Ok(file) => file,
    };
    let bytes = file.bytes.context("Expected a file under 2 MiB");
    Some(bytes.and_then(|bytes| Ok(String::from_utf8(bytes)?)))
}

/// Everybody reads this from now on. `write` brings it to the other computer.
pub fn change(path: &Path, bytes: Vec<u8>) -> Result<()> {
    let mut all = all();
    let kept = all.get_mut(path).context("This file has not come yet")?;
    kept.version += 1;
    kept.next = Some(bytes);
    Ok(())
}

pub fn is_changed(path: &Path) -> bool {
    all().get(path).is_some_and(|kept| kept.next.is_some())
}

/// Write what was changed, also what somebody changes meanwhile. After an
/// error the file is again as it was.
pub async fn write(path: &Path) -> Result<()> {
    loop {
        let (next, before) = {
            let all = all();
            let Some(kept) = all.get(path) else {
                return Ok(());
            };
            let Some(next) = kept.next.clone() else {
                return Ok(());
            };
            (next, kept.there.clone())
        };
        let seen = before.found.as_ref().ok();
        let seen = seen.and_then(|file| crate::document::Stamp::there(&file.meta));
        let was = before.bytes().unwrap_or_default();
        let written = there::save(path, &next, seen, was, Default::default()).await;
        let mut all = all();
        let Some(kept) = all.get_mut(path) else {
            return written.map(drop);
        };
        match written {
            Ok(meta) => {
                if kept.next.as_ref() == Some(&next) {
                    kept.next = None;
                }
                let bytes = Some(next);
                kept.there.found = Ok(File { meta, bytes });
            }
            Err(error) => {
                kept.next = None;
                kept.version += 1;
                return Err(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &Path, text: &str) -> Loaded {
        let meta = Meta {
            folder: false,
            file: true,
            len: text.len() as u64,
            modified: None,
        };
        Loaded {
            path: path.to_owned(),
            found: Ok(File {
                meta,
                bytes: Some(text.into()),
            }),
        }
    }

    fn failed(path: &Path, kind: io::ErrorKind) -> Loaded {
        Loaded {
            path: path.to_owned(),
            found: Err((kind, "No".into())),
        }
    }

    #[test]
    fn the_newest_answer_stays() {
        let path = crate::remote::path("test+kept", "/work/a.json").unwrap();
        let read = || text(&path).map(|text| text.unwrap());
        assert_eq!((version(&path), read()), (0, None));
        assert!(change(&path, vec![]).is_err());
        keep(failed(&path, io::ErrorKind::NotConnected));
        assert_eq!(version(&path), 0);
        keep(failed(&path, io::ErrorKind::NotFound));
        assert_eq!((version(&path), read()), (1, None));
        keep(file(&path, "a"));
        keep(file(&path, "a"));
        keep(failed(&path, io::ErrorKind::NotConnected));
        assert_eq!((version(&path), read()), (2, Some("a".into())));

        // An answer from before can't bring back the old text.
        change(&path, "new".into()).unwrap();
        keep(file(&path, "a"));
        assert!(is_changed(&path));
        assert_eq!((version(&path), read()), (3, Some("new".into())));
        assert_eq!(loaded(&path).unwrap().found.unwrap().meta.len, 3);
        // Nobody can write without a connection.
        assert!(super::super::wait(write(&path)).is_err());
        assert!(!is_changed(&path));
        assert_eq!((version(&path), read()), (4, Some("a".into())));

        keep(failed(&path, io::ErrorKind::PermissionDenied));
        assert!(text(&path).unwrap().is_err());
    }
}
