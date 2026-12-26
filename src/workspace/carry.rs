//! Copy and move files where at least one side isn't on a disk here. Every
//! step can take its time, so this only runs beside the window.
use super::{canonicalize, operations, resource};
use crate::{
    disk::{
        self,
        there::{self, How},
    },
    document::name,
    remote,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{ErrorKind, Read as _, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// Up to this size the contents of a file cross the connection in one piece.
/// Larger ones can only come from there.
const FILE: u64 = 100 << 20;
const PART: usize = 4 << 20;
const ENTRIES: usize = 10_000;

/// Give a file or folder another place. After an error, nothing that is only
/// half there stays.
pub fn carry(from: &Path, to: &Path, how: How, stop: &AtomicBool) -> Result<()> {
    if remote::is(from) && remote::together(from, to) {
        return disk::now(there::carry(from, to, how));
    }
    ensure!(
        remote::is(from) || remote::is(to),
        "Both places are on this computer"
    );
    let mut trip = Trip {
        stop,
        left: ENTRIES,
    };
    let folder = trip.is_folder(from)?;
    let old = match disk::metadata(to) {
        Ok(old) => Some(old.folder),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    ensure!(
        how.replace || old.is_none(),
        "“{}” already exists",
        name(to)
    );
    match remote::is(to) {
        true => trip.send(from, to, folder, old)?,
        false => trip.bring(from, to, folder, old)?,
    }
    match (how.copy, remote::is(from), from.parent()) {
        (true, ..) => Ok(()),
        (_, true, _) => disk::now(there::delete(from)),
        (.., parent) => operations::delete(parent.context("Missing parent folder")?, from),
    }
}

struct Trip<'a> {
    stop: &'a AtomicBool,
    left: usize,
}

impl Trip<'_> {
    fn go_on(&self) -> Result<()> {
        ensure!(!self.stop.load(Ordering::Relaxed), "Canceled");
        Ok(())
    }

    fn is_folder(&self, path: &Path) -> Result<bool> {
        if remote::is(path) {
            return Ok(disk::metadata(path)?.folder);
        }
        let kind = path.symlink_metadata()?.file_type();
        ensure!(
            kind.is_dir() || kind.is_file(),
            "“{}” is neither a file nor a folder",
            name(path)
        );
        Ok(kind.is_dir())
    }

    /// The names in a folder, and which of them are folders.
    fn list(&mut self, folder: &Path) -> Result<Vec<(String, bool)>> {
        self.go_on()?;
        if remote::is(folder)
            && let [hidden, ..] = &disk::hidden_now(folder)?[..]
        {
            bail!("“{hidden}” has a name that isn't possible on this computer");
        }
        let mut names = vec![];
        for item in disk::items(folder)? {
            let own = name(&item.path);
            if own == ".DS_Store" {
                continue;
            }
            // It can lead to a folder around it.
            ensure!(
                !(item.link && (item.folder || !remote::is(folder))),
                "“{own}” is a link. Copy what it leads to instead."
            );
            names.push((own, item.folder));
        }
        self.left = (self.left.checked_sub(names.len()))
            .context("These are more than 10,000 files and folders")?;
        Ok(names)
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        self.go_on()?;
        let too_large = || format!("“{}” is larger than 100 MB", name(path));
        if remote::is(path) {
            return disk::fetch(path, FILE)?.bytes.with_context(too_large);
        }
        ensure!(fs::metadata(path)?.len() <= FILE, too_large());
        Ok(fs::read(path)?)
    }

    fn send(&mut self, from: &Path, to: &Path, folder: bool, old: Option<bool>) -> Result<()> {
        let bytes = match folder {
            true => None,
            false => Some(self.read(from)?),
        };
        if let (Some(false), Some(bytes)) = (old, &bytes) {
            return disk::now(there::fill(to, bytes));
        }
        if old.is_some() {
            disk::now(there::delete(to))?;
        }
        disk::now(there::create(to, bytes.as_deref()))?;
        let filled = match folder {
            true => self.send_all(from, to),
            false => Ok(()),
        };
        if filled.is_err() {
            let _ = disk::now(there::delete(to));
        }
        filled
    }

    fn send_all(&mut self, from: &Path, to: &Path) -> Result<()> {
        for (own, folder) in self.list(from)? {
            let (from, to) = (from.join(&own), to.join(&own));
            let bytes = match folder {
                true => None,
                false => Some(self.read(&from)?),
            };
            disk::now(there::create(&to, bytes.as_deref()))?;
            if folder {
                self.send_all(&from, &to)?;
            }
        }
        Ok(())
    }

    fn bring(&mut self, from: &Path, to: &Path, folder: bool, old: Option<bool>) -> Result<()> {
        ensure!(
            old != Some(true),
            "“{}” is a folder already. Choose another name.",
            name(to)
        );
        let parent = canonicalize(to.parent().context("Missing parent folder")?)?;
        let to = parent.join(to.file_name().context("Missing file name")?);
        let aside = resource::sibling(&to)?;
        let brought = self.bring_as(from, &aside, folder).and_then(|()| {
            self.go_on()?;
            match old {
                // Only a file takes the place of another one in one step.
                Some(_) if !folder => Ok(fs::rename(&aside, &to)?),
                Some(_) => {
                    fs::remove_file(&to)?;
                    operations::move_file(&parent, &aside, &to)
                }
                None => operations::move_file(&parent, &aside, &to),
            }
        });
        if brought.is_err() {
            let _ = match folder {
                true => fs::remove_dir_all(&aside),
                false => fs::remove_file(&aside),
            };
        }
        brought
    }

    fn bring_parts(&self, from: &Path, to: &mut fs::File) -> Result<()> {
        let (meta, mut file) = disk::open(from)?;
        let (mut part, mut count) = (vec![0; PART], 0);
        loop {
            self.go_on()?;
            let found = file.read(&mut part)?;
            if found == 0 {
                break;
            }
            to.write_all(&part[..found])
                .with_context(|| format!("“{}” can't be written to this computer", name(from)))?;
            count += found as u64;
        }
        ensure!(count == meta.len, "“{}” changed meanwhile", name(from));
        Ok(())
    }

    fn bring_as(&mut self, from: &Path, to: &Path, folder: bool) -> Result<()> {
        let failed = || format!("“{}” can't be written to this computer", name(from));
        if !folder {
            self.go_on()?;
            let bytes = disk::fetch(from, FILE)?.bytes;
            // Two names can be one here.
            let mut file = fs::File::create_new(to).with_context(failed)?;
            return match bytes {
                Some(bytes) => file.write_all(&bytes).with_context(failed),
                None => self.bring_parts(from, &mut file),
            };
        }
        fs::create_dir(to).with_context(failed)?;
        for (own, folder) in self.list(from)? {
            let from = from.join(&own);
            #[cfg(windows)]
            operations::validate_open_name(&own)
                .with_context(|| format!("“{own}” can't be written to this computer"))?;
            self.bring_as(&from, &to.join(&own), folder)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{fake::Fake, provided};

    const COPY: How = How {
        copy: true,
        replace: false,
    };
    const OVER: How = How {
        copy: true,
        replace: true,
    };

    fn go(from: &Path, to: &Path, how: How) -> Result<()> {
        carry(from, to, how, &AtomicBool::new(false))
    }

    fn texts(list: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        let owned = |(path, text): &(&str, Option<&str>)| {
            ((*path).to_owned(), text.as_deref().map(str::to_owned))
        };
        list.iter().map(owned).collect()
    }

    #[test]
    fn an_extension_carries_its_own_files() {
        let fake = Fake::new("carry-own", &[("/", ""), ("/a.txt", "a"), ("/b.txt", "b")]);
        let at = |path: &str| provided::folder(&format!("carry-own:{path}")).unwrap();
        go(&at("/a.txt"), &at("/c.txt"), COPY).unwrap();
        go(&at("/c.txt"), &at("/d.txt"), How::default()).unwrap();
        let taken = go(&at("/a.txt"), &at("/b.txt"), COPY).unwrap_err();
        assert_eq!(taken.to_string(), "“b.txt” already exists");
        go(&at("/a.txt"), &at("/b.txt"), OVER).unwrap();
        let asked = fake.asked.lock().unwrap().clone();
        assert!(asked.iter().all(|ask| !ask.starts_with("read")));
        let left = [
            ("", None),
            ("/a.txt", Some("a")),
            ("/b.txt", Some("a")),
            ("/d.txt", Some("a")),
        ];
        assert_eq!(fake.all(), texts(&left));
    }

    #[test]
    fn files_of_this_computer_go_to_an_extension() {
        let fake = Fake::new("carry-in", &[("/", ""), ("/old/", ""), ("/old/x", "x")]);
        let at = |path: &str| provided::folder(&format!("carry-in:{path}")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("new");
        fs::create_dir_all(from.join("deep/empty")).unwrap();
        fs::write(from.join("deep/one.txt"), "one").unwrap();
        fs::write(from.join(".DS_Store"), "").unwrap();
        assert!(go(&from, &at("/old"), COPY).is_err());
        go(&from, &at("/old"), OVER).unwrap();
        let there = [
            ("", None),
            ("/old", None),
            ("/old/deep", None),
            ("/old/deep/empty", None),
            ("/old/deep/one.txt", Some("one")),
        ];
        assert_eq!(fake.all(), texts(&there));
        assert!(from.exists());

        // Nothing halfway stays.
        fs::File::create(from.join("deep/zero"))
            .and_then(|file| file.set_len(FILE + 1))
            .unwrap();
        let error = go(&from, &at("/more"), COPY).unwrap_err();
        assert_eq!(error.to_string(), "“zero” is larger than 100 MB");
        let stopped = carry(&from, &at("/more"), COPY, &AtomicBool::new(true));
        assert!(stopped.is_err());
        assert_eq!(fake.all(), texts(&there));
        assert!(go(&from, &dir.path().join("other"), COPY).is_err());
    }

    #[test]
    fn a_large_file_comes_in_parts() {
        let large = "large ".repeat(FILE as usize / 6 + 1);
        let fake = Fake::new("carry-large", &[("/", ""), ("/a.bin", &large)]);
        let from = provided::folder("carry-large:/a.bin").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("a.bin");
        go(&from, &to, COPY).unwrap();
        assert!(fs::read(&to).unwrap() == large.as_bytes());
        let asked = fake.asked.lock().unwrap().clone();
        let parts = asked.iter().filter(|ask| ask.starts_with("part")).count();
        assert_eq!(parts, (large.len() - 256 * 1024).div_ceil(PART) + 1);
        // It can't go the other way.
        let back = provided::folder("carry-large:/b.bin").unwrap();
        assert!(go(&to, &back, COPY).is_err());
        assert_eq!(fake.all().len(), 2);
    }

    #[test]
    fn files_of_an_extension_come_to_this_computer() {
        let files = [("/", ""), ("/a/", ""), ("/a/b/", ""), ("/a/b/c.txt", "c")];
        let fake = Fake::new("carry-out", &files);
        let at = |path: &str| provided::folder(&format!("carry-out:{path}")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let names = || {
            let rows = dir.path().read_dir().unwrap().flatten();
            let mut names: Vec<_> = rows.map(|row| row.file_name()).collect();
            names.sort();
            names
        };
        let to = dir.path().join("a");
        go(&at("/a"), &to, COPY).unwrap();
        assert_eq!(fs::read(to.join("b/c.txt")).unwrap(), b"c");
        // What is in a folder here never goes.
        assert!(go(&at("/a"), &to, OVER).is_err() && go(&at("/a/b/c.txt"), &to, OVER).is_err());
        let file = dir.path().join("c.txt");
        fs::write(&file, "before").unwrap();
        assert!(go(&at("/a/b/c.txt"), &file, COPY).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"before");
        go(&at("/a/b/c.txt"), &file, OVER).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"c");
        let stopped = carry(
            &at("/a"),
            &dir.path().join("z"),
            COPY,
            &AtomicBool::new(true),
        );
        assert!(stopped.is_err());
        assert_eq!(names(), ["a", "c.txt"]);
        let moved = dir.path().join("moved");
        go(&at("/a"), &moved, How::default()).unwrap();
        assert!(moved.join("b/c.txt").is_file());
        assert_eq!(fake.all(), texts(&[("", None)]));
    }
}
