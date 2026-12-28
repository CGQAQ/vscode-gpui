//! An extension keeps the folder that its package was unpacked into. It finds
//! there what it has loaded before, and Node.js the compiled code of its files.
//! Packages with the same content share a folder, whoever has installed them.
use super::{details, valid};
use crate::vsix;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::Once,
    thread,
    time::{Duration, SystemTime},
};
use tempfile::TempDir;

const FOLDER: &str = "unpacked";
/// For as long a folder stays that nobody uses.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// What a crash can leave behind goes sooner.
const LEFT: Duration = Duration::from_secs(24 * 60 * 60);
const NEW: &str = ".new-";
const OLD: &str = ".old-";

/// The folder of an extension that runs. Nobody removes it before that ends.
pub struct Unpacked {
    path: PathBuf,
    used: Option<File>,
    /// It goes at the end if the app can't keep it.
    _own: Option<TempDir>,
    /// Why the app can't keep it.
    pub problem: Option<String>,
}

impl Unpacked {
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn alone(dir: TempDir, problem: Option<String>) -> Self {
        Self {
            path: dir.path().to_owned(),
            used: None,
            _own: Some(dir),
            problem,
        }
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        // A program that starts at this moment can have a copy of the handle.
        if let Some(used) = &self.used {
            let _ = used.unlock();
        }
    }
}

/// The folder with the content of a package.
pub fn open(data: &Path, package: &Path) -> Result<Unpacked> {
    match keep(&data.join(FOLDER), package) {
        Ok(found) => Ok(found),
        Err(error) => {
            let problem = Some(format!("{error:#}"));
            Ok(Unpacked::alone(vsix::extract(package)?, problem))
        }
    }
}

fn keep(store: &Path, package: &Path) -> Result<Unpacked> {
    let store = std::path::absolute(store)?;
    fs::create_dir_all(&store)?;
    let mut file = File::open(package)?;
    let folder = store.join(name(package, &digest(&mut file)?));
    let used = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(mark(&folder))?;
    // Whoever installs an extension again gets it as it was made.
    if is_given_up(used.metadata()?.modified()?) && used.try_lock().is_ok() {
        let gone = take_away(&store, &folder);
        used.unlock()?;
        gone?;
    }
    patiently(|| used.try_lock_shared().is_ok())
        .context("Another window is removing the unpacked extension")?;
    used.set_modified(SystemTime::now())?;
    if !is_whole(&folder) {
        take_away(&store, &folder)?;
        file.rewind()?;
        let fresh = vsix::extract_in(file, NEW, &store)?;
        // Another window can be faster, and a program that looks at new files
        // can be in the way for a moment.
        let mut moved = false;
        let there = patiently(|| {
            moved = fs::rename(fresh.path(), &folder).is_ok();
            moved || is_whole(&folder)
        });
        if moved {
            let _ = fresh.keep();
        } else if there.is_none() {
            let problem = "Another program uses the unpacked files".to_owned();
            return Ok(Unpacked::alone(fresh, Some(problem)));
        }
    }
    Ok(Unpacked {
        path: folder,
        used: Some(used),
        _own: None,
        problem: None,
    })
}

/// The next one who wants this package unpacks it again.
pub fn give_up(data: &Path, package: &Path) {
    let give = || -> Result<()> {
        let hash = digest(&mut File::open(package)?)?;
        let mark = mark(&data.join(FOLDER).join(name(package, &hash)));
        // Without a mark there is nothing to give up.
        if let Ok(mark) = File::options().write(true).open(mark) {
            mark.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(900_000_000))?;
        }
        Ok(())
    };
    // The worst that can happen is that the folder stays for a month.
    let _ = give();
}

fn is_given_up(modified: SystemTime) -> bool {
    modified < SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

/// Remove what nobody has used for long. One look for each start is enough.
pub fn tidy(data: &Path) {
    static DONE: Once = Once::new();
    DONE.call_once(|| {
        let store = data.join(FOLDER);
        thread::spawn(move || clean(&store, SystemTime::now()));
    });
}

fn clean(store: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(store) else {
        return;
    };
    let older =
        |modified: SystemTime, than| now.duration_since(modified).is_ok_and(|age| age > than);
    for entry in entries.flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let (Some(name), Ok(meta)) = (name.to_str(), entry.metadata()) else {
            continue;
        };
        if name.starts_with(NEW) || name.starts_with(OLD) {
            if meta.is_dir() && meta.modified().is_ok_and(|at| older(at, LEFT)) {
                let _ = fs::remove_dir_all(path);
            }
        } else if let Some(folder) = name.strip_suffix(".lock").filter(|_| meta.is_file()) {
            let Ok(used) = File::options().read(true).write(true).open(&path) else {
                continue;
            };
            // What the folder says about a file can be late.
            let is_old = || Ok::<_, std::io::Error>(older(used.metadata()?.modified()?, KEPT));
            if used.try_lock().is_ok() && is_old().unwrap_or_default() {
                let gone = take_away(store, &store.join(folder));
                if gone.is_ok() {
                    let _ = fs::remove_file(&path);
                }
                let _ = used.unlock();
            }
        }
    }
}

/// Nobody else finds the folder any more. It goes with the result.
fn take_away(store: &Path, folder: &Path) -> Result<Option<TempDir>> {
    if !folder.exists() {
        return Ok(None);
    }
    let away = tempfile::Builder::new().prefix(OLD).tempdir_in(store)?;
    fs::rename(folder, away.path().join("extension"))
        .with_context(|| format!("Cannot remove {}", folder.display()))?;
    Ok(Some(away))
}

fn is_whole(folder: &Path) -> bool {
    folder.join("package.json").is_file()
}

fn mark(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_owned();
    name.push(".lock");
    folder.with_file_name(name)
}

/// The ID and the version are there for people who look into the folder.
fn name(package: &Path, hash: &str) -> String {
    let known = details::manifest(package).ok().filter(|manifest| {
        let version = &manifest.version;
        valid(&manifest.publisher)
            && valid(&manifest.name)
            && semver::Version::parse(version).is_ok()
            && manifest.publisher.len() + manifest.name.len() + version.len() < 100
    });
    let short = &hash[..16];
    match known {
        Some(manifest) => {
            let id = format!("{}.{}", manifest.publisher, manifest.name).to_ascii_lowercase();
            format!("{id}-{}-{short}", manifest.version)
        }
        None => short.to_owned(),
    }
}

fn digest(file: &mut File) -> Result<String> {
    let mut hash = Sha256::new();
    let mut input = file.take(vsix::MAX_ARCHIVE + 1);
    let mut chunk = [0u8; 65536];
    let mut len = 0;
    loop {
        let count = input.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        len += count as u64;
        hash.update(&chunk[..count]);
    }
    ensure!(len <= vsix::MAX_ARCHIVE, "VSIX exceeds 512 MiB");
    Ok(format!("{:x}", hash.finalize()))
}

/// Try something for a second.
fn patiently(mut done: impl FnMut() -> bool) -> Option<()> {
    for round in 0..25 {
        if round > 0 {
            thread::sleep(Duration::from_millis(40));
        }
        if done() {
            return Some(());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn package(path: &Path, version: &str, payload: &str) -> Result<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        zip.start_file("extension/package.json", SimpleFileOptions::default())?;
        let manifest = serde_json::json!({
            "publisher":"Local","name":"Demo","version":version,"engines":{"vscode":"*"}
        });
        write!(zip, "{manifest}")?;
        zip.start_file("extension/main.js", SimpleFileOptions::default())?;
        zip.write_all(payload.as_bytes())?;
        zip.finish()?;
        Ok(())
    }

    fn names(store: &Path) -> Vec<String> {
        let mut names: Vec<_> = (fs::read_dir(store).unwrap().flatten())
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn at(folder: &Path, time: SystemTime) {
        let file = File::options().write(true).open(mark(folder)).unwrap();
        file.set_modified(time).unwrap();
    }

    #[test]
    fn an_extension_finds_its_folder_again_with_what_it_has_put_there() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (data, source) = (temp.path().join("data"), temp.path().join("a.vsix"));
        package(&source, "1.0.0", "one")?;
        let first = open(&data, &source)?;
        assert_eq!(first.problem, None);
        assert_eq!(first.path().parent(), Some(&*data.join(FOLDER)));
        let shown = first.path().file_name().unwrap().to_str().unwrap();
        assert!(shown.starts_with("local.demo-1.0.0-"), "{shown}");
        fs::write(first.path().join("server.bin"), "loaded")?;
        // Another window, and the same package under another name.
        let other = temp.path().join("b.vsix");
        fs::copy(&source, &other)?;
        let second = open(&data, &other)?;
        assert_eq!(second.path(), first.path());
        let place = first.path().to_owned();
        drop((first, second));
        let third = open(&data, &source)?;
        assert_eq!(third.path(), place);
        assert_eq!(fs::read(place.join("server.bin"))?, b"loaded");
        // Other content is another extension, even with the same version.
        package(&source, "1.0.0", "two")?;
        let fourth = open(&data, &source)?;
        assert_ne!(fourth.path(), place);
        assert_eq!(fs::read(fourth.path().join("main.js"))?, b"two");
        assert_eq!(names(&data.join(FOLDER)).len(), 4);
        Ok(())
    }

    #[test]
    fn a_damaged_folder_is_made_again() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("a.vsix");
        package(&source, "1.0.0", "one")?;
        let place = open(temp.path(), &source)?.path().to_owned();
        fs::remove_file(place.join("package.json"))?;
        fs::write(place.join("rest"), "")?;
        let again = open(temp.path(), &source)?;
        assert_eq!(again.path(), place);
        assert!(place.join("package.json").is_file() && !place.join("rest").exists());
        assert_eq!(names(&temp.path().join(FOLDER)).len(), 2);
        Ok(())
    }

    #[test]
    fn who_installs_an_extension_again_gets_it_as_it_was_made() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("a.vsix");
        package(&source, "1.0.0", "one")?;
        // It was never unpacked.
        give_up(temp.path(), &source);
        let first = open(temp.path(), &source)?;
        let extra = first.path().join("extra");
        fs::write(&extra, "")?;
        give_up(temp.path(), &source);
        // Another window still uses it, so it stays.
        let second = open(temp.path(), &source)?;
        assert!(extra.exists());
        give_up(temp.path(), &source);
        drop((first, second));
        let third = open(temp.path(), &source)?;
        assert!(!extra.exists() && third.path().join("main.js").is_file());
        assert_eq!(names(&temp.path().join(FOLDER)).len(), 2);
        Ok(())
    }

    #[test]
    fn only_what_nobody_has_used_for_a_month_goes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let store = temp.path().join(FOLDER);
        let source = temp.path().join("a.vsix");
        let open_as = |version| {
            package(&source, version, version)?;
            open(temp.path(), &source)
        };
        let (old, running, recent) = (open_as("1.0.0")?, open_as("2.0.0")?, open_as("3.0.0")?);
        let now = SystemTime::now();
        at(old.path(), now - 2 * KEPT);
        at(running.path(), now - 2 * KEPT);
        let paths = [&old, &running, &recent].map(|one| one.path().to_owned());
        drop((old, recent));
        for name in [".new-1", ".old-1"] {
            fs::create_dir_all(store.join(name).join("a"))?;
        }
        fs::write(store.join("notes.txt"), "")?;
        clean(&store, now);
        assert_eq!(
            paths.each_ref().map(|path| path.exists()),
            [false, true, true]
        );
        assert!(!mark(&paths[0]).exists());
        assert_eq!(names(&store).len(), 7);
        drop(running);
        clean(&store, now + 2 * LEFT);
        assert_eq!(names(&store).len(), 3);
        assert!(store.join("notes.txt").exists() && paths[2].exists());
        Ok(())
    }

    #[test]
    fn without_a_place_to_keep_it_an_extension_still_runs() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("a.vsix");
        package(&source, "1.0.0", "one")?;
        // A file is where the folder should be.
        fs::write(temp.path().join(FOLDER), "")?;
        let alone = open(temp.path(), &source)?;
        assert!(alone.problem.is_some());
        let path = alone.path().to_owned();
        assert_eq!(fs::read(path.join("main.js"))?, b"one");
        drop(alone);
        assert!(!path.exists());
        // A broken package says what is wrong with it.
        fs::write(&source, "no archive")?;
        let error = open(temp.path(), &source).err().unwrap();
        assert!(
            format!("{error:#}").starts_with("Cannot open VSIX"),
            "{error:#}"
        );
        Ok(())
    }
}
