//! The download of a package. It is compared with its checksum before anybody
//! gets it, and again before it starts. The checksum comes from the same place
//! as the package. It finds a damaged file, and one that somebody changed on
//! this computer, but not one from somebody who can change the release.
use super::{MAX_SUMS, Package, Problem, Source};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek as _, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, SystemTime},
};

const START: &str = "CodeGPUI-";
const PART: &str = ".part-";
/// A download that nobody has gone on with for so long is a leftover.
const LEFTOVER: Duration = Duration::from_secs(24 * 60 * 60);

/// What a download tells while it runs, and what it is told.
#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    stop: AtomicBool,
}

impl Progress {
    pub fn done(&self) -> u64 {
        self.done.load(Relaxed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    fn goes_on(&self) -> Result<(), Problem> {
        if self.stop.load(Relaxed) {
            return Err(Problem::Stopped);
        }
        Ok(())
    }
}

/// A package on the disk that matched its checksum. Windows keeps other
/// programs from changing it for as long as this exists.
#[derive(Debug)]
pub struct Kept {
    path: PathBuf,
    sum: [u8; 32],
    file: Mutex<File>,
}

impl Kept {
    fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::options();
        file.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            // Others may read and run it, and that is all.
            file.share_mode(::windows::Win32::Storage::FileSystem::FILE_SHARE_READ.0);
        }
        let mut file = file.open(path)?;
        Ok(Self {
            path: path.into(),
            sum: hash(&mut file)?,
            file: Mutex::new(file),
        })
    }

    // Linux has no package yet that a window could start.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Call this right before the file is used. The releases have no signature
    /// yet. Once they do, this is the place to look at it: with WinVerifyTrust
    /// on Windows, and with the Security framework on macOS.
    pub fn check(&self) -> Result<(), Problem> {
        let mut file = self.file.lock().map_err(|_| Problem::Changed)?;
        // On other systems the name can belong to another file by now.
        #[cfg(not(windows))]
        {
            *file = File::open(&self.path).map_err(|_| Problem::Changed)?;
        }
        let sum = file.rewind().and_then(|()| hash(&mut file));
        match sum {
            Ok(sum) if sum == self.sum => Ok(()),
            _ => Err(Problem::Changed),
        }
    }
}

fn hash(file: &mut File) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(hash.finalize().into())
}

/// The checksum of a file in the list of a release.
fn sum(list: &str, name: &str) -> Option<[u8; 32]> {
    let line = list.lines().find_map(|line| {
        let (sum, file) = line.trim_end().split_once(' ')?;
        // A star says that the file was read as it is.
        let file = file.strip_prefix(['*', ' ']).unwrap_or(file);
        (file == name).then_some(sum)
    })?;
    let digits = line.as_bytes();
    if digits.len() != 64 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut sum = [0; 32];
    for (byte, pair) in sum.iter_mut().zip(line.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(sum)
}

/// Copies the body, and tells whether it is what the release promised.
fn receive(
    mut body: impl Read,
    file: &mut impl Write,
    size: u64,
    expected: &[u8; 32],
    progress: &Progress,
) -> Result<(), Problem> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut done = 0;
    loop {
        progress.goes_on()?;
        let count = match body.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Problem::Broken),
        };
        done += count as u64;
        if done > size {
            return Err(Problem::WrongSum);
        }
        hash.update(&buffer[..count]);
        (file.write_all(&buffer[..count])).map_err(|error| Problem::write(&error))?;
        progress.done.store(done, Relaxed);
    }
    file.flush().map_err(|error| Problem::write(&error))?;
    if done < size {
        return Err(Problem::Broken);
    }
    if <[u8; 32]>::from(hash.finalize()) != *expected {
        return Err(Problem::WrongSum);
    }
    Ok(())
}

/// Packages of other versions, and what a broken download has left.
fn tidy(dir: &Path, keep: &str) {
    let now = SystemTime::now();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let old = || {
            let changed = entry.metadata().and_then(|meta| meta.modified());
            changed.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > LEFTOVER))
        };
        if name != keep && name.starts_with(START) || name.starts_with(PART) && old() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The package in `dir`, from there if a download has brought it before.
pub fn fetch(
    source: &Source,
    package: &Package,
    dir: &Path,
    progress: &Progress,
) -> Result<Kept, Problem> {
    let list = source.text(&package.sums, MAX_SUMS)?;
    let expected = sum(&list, &package.name).ok_or(Problem::NoSum)?;
    progress.goes_on()?;
    fs::create_dir_all(dir).map_err(|error| Problem::write(&error))?;
    tidy(dir, &package.name);
    let path = dir.join(&package.name);
    if let Ok(kept) = Kept::open(&path)
        && kept.sum == expected
    {
        progress.done.store(package.size, Relaxed);
        return Ok(kept);
    }
    let body = source.get(&package.url)?.into_body().into_reader();
    let mut file = tempfile::Builder::new()
        .prefix(PART)
        .tempfile_in(dir)
        .map_err(|error| Problem::write(&error))?;
    receive(body, file.as_file_mut(), package.size, &expected, progress)?;
    (file.as_file().sync_all()).map_err(|error| Problem::write(&error))?;
    crate::long_path::persist(file, &path).map_err(|error| Problem::write(&error.error))?;
    // The name was free for a moment, so look at what it stands for now.
    let kept = Kept::open(&path).map_err(|error| Problem::write(&error))?;
    if kept.sum != expected {
        return Err(Problem::Changed);
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use io::ErrorKind;

    const SUM: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn expected() -> [u8; 32] {
        Sha256::digest(b"abc").into()
    }

    #[test]
    fn a_list_of_checksums_has_a_line_for_each_file() {
        let list = format!(
            "{}  CodeGPUI-1.0.0-macos-arm64.dmg\n{SUM} *setup.exe\r\nshort  other\n",
            "0".repeat(64)
        );
        assert_eq!(sum(&list, "setup.exe"), Some(expected()));
        assert_eq!(sum(&list, "CodeGPUI-1.0.0-macos-arm64.dmg"), Some([0; 32]));
        assert_eq!(sum(&list, "other"), None);
        assert_eq!(sum(&list, "up.exe"), None);
        assert_eq!(sum("<html>", "setup.exe"), None);
        assert_eq!(sum(&format!("{}  a", "é".repeat(32)), "a"), None);
    }

    struct Disk(ErrorKind);
    impl Write for Disk {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Dropped;
    impl Read for Dropped {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::ConnectionReset.into())
        }
    }

    #[test]
    fn each_failure_has_its_own_name() {
        let progress = Progress::default();
        let sum = expected();
        let mut file = vec![];
        let good = receive(&b"abc"[..], &mut file, 3, &sum, &progress);
        assert_eq!((good, &file[..], progress.done()), (Ok(()), &b"abc"[..], 3));
        let try_with = |body: &[u8]| receive(body, &mut vec![], 3, &sum, &progress);
        assert_eq!(try_with(b"abd"), Err(Problem::WrongSum));
        assert_eq!(try_with(b"abcd"), Err(Problem::WrongSum));
        assert_eq!(try_with(b"ab"), Err(Problem::Broken));
        let dropped = (&b"a"[..]).chain(Dropped);
        assert_eq!(
            receive(dropped, &mut vec![], 3, &sum, &progress),
            Err(Problem::Broken)
        );
        for (kind, wanted) in [
            (ErrorKind::StorageFull, Problem::Full),
            (ErrorKind::QuotaExceeded, Problem::Full),
        ] {
            let full = receive(&b"abc"[..], &mut Disk(kind), 3, &sum, &progress);
            assert_eq!(full, Err(wanted));
        }
        let denied = &mut Disk(ErrorKind::PermissionDenied);
        assert!(matches!(
            receive(&b"abc"[..], denied, 3, &sum, &progress),
            Err(Problem::Disk(_))
        ));
        progress.stop();
        let stopped = receive(&b"abc"[..], &mut vec![], 3, &sum, &progress);
        assert_eq!(stopped, Err(Problem::Stopped));
    }

    #[test]
    fn nobody_changes_a_file_unnoticed() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("package");
        fs::write(&path, "abc")?;
        let kept = Kept::open(&path)?;
        assert_eq!(kept.sum, expected());
        assert_eq!(kept.check(), Ok(()));
        assert_eq!(fs::read(&path)?, b"abc");
        let other = dir.path().join("other");
        fs::write(&other, "abd")?;
        if cfg!(windows) {
            assert!(fs::write(&path, "abd").is_err());
            assert!(fs::remove_file(&path).is_err());
            assert!(fs::rename(&other, &path).is_err());
            assert_eq!(kept.check(), Ok(()));
        } else {
            fs::rename(&other, &path)?;
            assert_eq!(kept.check(), Err(Problem::Changed));
        }
        Ok(())
    }

    /// The file stays open while its program starts.
    #[cfg(windows)]
    #[test]
    fn windows_runs_a_program_that_is_kept() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("setup.exe");
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        fs::copy(system.join("System32").join("where.exe"), &path)?;
        let kept = Kept::open(&path)?;
        kept.check()?;
        let done = std::process::Command::new(kept.path()).arg("/?").output()?;
        assert!(done.status.success());
        assert_eq!(kept.check(), Ok(()));
        Ok(())
    }
}
