//! Extensions that all profiles have. Their packages are in a folder of their
//! own. The folders of profiles and workspaces take copies, so that each of
//! them stays complete and an extension host reads only one.
use super::*;
use crate::{document, profile_lock::ProfileLock};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::UNIX_EPOCH,
};

const FOLDER: &str = "everywhere";
/// What a folder took, beside its packages.
const TAKEN: &str = "everywhere.json";
const MAX_BYTES: u64 = 1024 * 1024;

/// Tells one version of a file from the next: its length and time.
type Mark = (u64, u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Taken {
    /// The package for all, and the copy, when it was taken.
    from: Mark,
    here: Mark,
    /// Whether the folder has the extension anyway.
    #[serde(default)]
    own: bool,
}

type Record = BTreeMap<String, Taken>;

fn mark(path: &Path) -> Option<Mark> {
    let meta = path.symlink_metadata().ok().filter(|meta| meta.is_file())?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), time.as_nanos().try_into().ok()?))
}

fn package(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.vsix"))
}

fn store(workspace: &Path) -> Result<PathBuf> {
    let root = workspace.parent();
    let dir = root
        .context("Missing private profile directory")?
        .join(FOLDER);
    profiles::folder(&dir)?;
    Ok(dir)
}

fn lock(store: &Path) -> Result<ProfileLock> {
    fs::create_dir_all(store)?;
    ProfileLock::acquire(
        store.join(".lock"),
        "Another window is changing the extensions of all profiles",
    )
}

fn read(dir: &Path) -> Result<Record> {
    let path = dir.join(TAKEN);
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Record::new()),
        other => other?,
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Invalid list of extensions for all profiles"
    );
    let record: Record = crate::small_file::read(File::open(path)?.take(MAX_BYTES + 1))
        .context("Cannot read which extensions all profiles have")?;
    for id in record.keys() {
        ensure!(plan::identity(id)? == *id, "Invalid extension ID");
    }
    Ok(record)
}

fn write(dir: &Path, record: &Record) -> Result<()> {
    let path = dir.join(TAKEN);
    if record.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let mut file = NamedTempFile::new_in(dir)?;
    crate::small_file::write(&mut file, record)?;
    Ok(document::replace(file, &path)?)
}

/// The packages in a folder by their IDs.
fn packages(dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let named = |path: PathBuf| {
        let id = path.file_stem().and_then(|name| name.to_str());
        Ok((plan::identity(id.context("Invalid extension name")?)?, path))
    };
    list(dir)?.into_iter().map(named).collect()
}

/// Put a package in the place of what is there. Nobody writes into packages,
/// so all folders can have the same file on the disk.
pub(super) fn copy(from: &Path, to: &Path) -> Result<()> {
    let before = mark(from);
    if before.is_some() && before == mark(to) {
        return Ok(());
    }
    let dir = to.parent().context("Missing extension folder")?;
    let link = tempfile::Builder::new().make_in(dir, |path| {
        fs::hard_link(from, path)?;
        File::open(path)
    });
    let file = match link {
        Ok(file) => file,
        // Some file systems have no such links.
        Err(_) => {
            let mut file = NamedTempFile::new_in(dir)?;
            profiles::digest(from, &mut file)?;
            file.as_file().sync_all()?;
            file
        }
    };
    ensure!(
        before.is_some() && before == mark(from),
        "The package changed. Try again."
    );
    Ok(document::replace(file, to)?)
}

/// The extensions that all profiles have.
pub fn ids(workspace: &Path) -> Result<BTreeSet<String>> {
    Ok(packages(&store(workspace)?)?.into_keys().collect())
}

/// The folder with their packages, for changes without a window.
pub fn folder(workspace: &Path) -> Result<PathBuf> {
    store(workspace)
}

/// Nobody else changes them as long as this lives.
pub fn hold(workspace: &Path) -> Result<ProfileLock> {
    lock(&store(workspace)?)
}

/// Those that a folder only has because all have them.
pub(super) fn lent(dir: &Path) -> Result<BTreeSet<String>> {
    let taken = read(dir)?.into_iter();
    Ok(taken.filter(|(_, t)| !t.own).map(|(id, _)| id).collect())
}

/// Give all profiles these extensions of a folder, in the versions that it has.
/// The caller holds the lock of the folder.
pub fn share(workspace: &Path, dir: &Path, ids: &[&str]) -> Result<()> {
    let store = store(workspace)?;
    let _lock = lock(&store)?;
    let mut record = read(dir)?;
    for id in ids {
        let id = plan::identity(id)?;
        let (here, there) = (package(dir, &id), package(&store, &id));
        copy(&here, &there)?;
        let own = record.get(&id).is_none_or(|taken| taken.own);
        let (Some(from), Some(here)) = (mark(&there), mark(&here)) else {
            anyhow::bail!("Cannot read the package of {id}");
        };
        record.insert(id, Taken { from, here, own });
    }
    channels::pass(dir, &store, ids)?;
    write(dir, &record)
}

/// Only this folder keeps these extensions, and others that had them before.
/// The caller holds the lock of the folder.
pub fn unshare(workspace: &Path, dir: &Path, ids: &[&str]) -> Result<()> {
    let store = store(workspace)?;
    let _lock = lock(&store)?;
    let mut record = read(dir)?;
    for id in ids {
        let id = plan::identity(id)?;
        match fs::remove_file(package(&store, &id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => record.remove(&id),
        };
    }
    channels::change_locked(&store, |all| ids.iter().for_each(|id| all.forget(id)))?;
    write(dir, &record)
}

/// Bring a folder up to date with the extensions for all. True if its
/// packages changed.
pub fn adopt(workspace: &Path, dir: &Path) -> Result<bool> {
    let store = store(workspace)?;
    let offered = |store: &Path| -> Result<BTreeMap<String, (PathBuf, Mark)>> {
        let all = packages(store)?.into_iter();
        let all = all.filter_map(|(id, path)| Some((id, (path.clone(), mark(&path)?))));
        Ok(all.collect())
    };
    // If only the copy is another one now, a window is just changing it for all.
    let fits =
        |record: &Record, id: &str, from: &Mark| record.get(id).is_some_and(|t| t.from == *from);
    let (all, record) = (offered(&store)?, read(dir)?);
    if all.len() == record.len() && all.iter().all(|(id, (_, from))| fits(&record, id, from)) {
        return Ok(false);
    }
    fs::create_dir_all(dir)?;
    let _own = plan::lock(dir)?;
    let _lock = lock(&store)?;
    let (all, mut record) = (offered(&store)?, read(dir)?);
    let mut news = vec![];
    for (id, (path, from)) in &all {
        if fits(&record, id, from) {
            continue;
        }
        let to = package(dir, id);
        let own = record.get(id).map_or(to.exists(), |taken| taken.own);
        copy(path, &to)?;
        let here = mark(&to).context("Cannot read a copied package")?;
        let from = *from;
        record.insert(id.clone(), Taken { from, here, own });
        // What this folder knew was about the package before.
        plan::offline::outdate(dir, id)?;
        news.push(id.as_str());
    }
    if !news.is_empty() {
        channels::pass(&store, dir, &news)?;
    }
    let mut changed = !news.is_empty();
    let gone: Vec<_> = (record.keys().filter(|id| !all.contains_key(*id)))
        .cloned()
        .collect();
    for id in gone {
        let path = package(dir, &id);
        let taken = record.remove(&id);
        // Somebody may have put another package there.
        if taken.is_some_and(|taken| !taken.own && Some(taken.here) == mark(&path)) {
            fs::remove_file(path)?;
            changed = true;
        }
    }
    write(dir, &record)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(tempfile::TempDir);

    impl Place {
        fn dir(&self, name: &str) -> PathBuf {
            let dir = self.0.path().join("installed").join(name);
            fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    /// As an installation does it, which leaves other links alone.
    fn put(dir: &Path, id: &str, text: &str) {
        let file = NamedTempFile::new_in(dir).unwrap();
        fs::write(file.path(), text).unwrap();
        document::replace(file, &package(dir, id)).unwrap();
    }

    fn has(dir: &Path, id: &str) -> Option<String> {
        fs::read_to_string(package(dir, id)).ok()
    }

    #[test]
    fn all_folders_take_a_shared_extension_and_give_it_back() -> Result<()> {
        let place = Place(tempfile::tempdir()?);
        let (one, two, three) = (place.dir("one"), place.dir("two"), place.dir("three"));
        put(&one, "a.b", "first");
        // Another length, because Linux can give both files the same time.
        put(&three, "a.b", "an older one");
        assert!(!adopt(&one, &two)? && ids(&one)?.is_empty());
        share(&one, &one, &["A.b"])?;
        assert!(!adopt(&one, &one)?);
        assert_eq!(ids(&two)?.into_iter().collect::<Vec<_>>(), ["a.b"]);
        for dir in [&two, &three] {
            assert!(adopt(dir, dir)? && !adopt(dir, dir)?);
            assert_eq!(has(dir, "a.b").as_deref(), Some("first"));
        }
        assert_eq!(lent(&two)?.len(), 1);
        assert!(lent(&one)?.is_empty() && lent(&three)?.is_empty());

        // An update in one of them reaches the others.
        put(&two, "a.b", "the second one");
        share(&two, &two, &["a.b"])?;
        assert!(!adopt(&two, &two)? && adopt(&one, &one)?);
        assert_eq!(has(&one, "a.b").as_deref(), Some("the second one"));

        // The folder that ends it keeps the extension, and so do those that
        // had it before.
        let four = place.dir("four");
        assert!(adopt(&four, &four)?);
        unshare(&two, &two, &["a.b"])?;
        assert!(!adopt(&two, &two)? && !adopt(&one, &one)? && adopt(&four, &four)?);
        assert!(has(&two, "a.b").is_some() && has(&one, "a.b").is_some());
        assert!(has(&four, "a.b").is_none() && !four.join(TAKEN).exists());
        Ok(())
    }

    #[test]
    fn a_package_of_somebody_else_stays() -> Result<()> {
        let place = Place(tempfile::tempdir()?);
        let (one, two) = (place.dir("one"), place.dir("two"));
        put(&one, "a.b", "first");
        share(&one, &one, &["a.b"])?;
        adopt(&two, &two)?;
        put(&two, "a.b", "something longer");
        unshare(&one, &one, &["a.b"])?;
        assert!(!adopt(&two, &two)?);
        assert_eq!(has(&two, "a.b").as_deref(), Some("something longer"));
        fs::write(two.join(TAKEN), r#"{"../x":{"from":[1,2],"here":[1,2]}}"#)?;
        assert!(adopt(&two, &two).is_err());
        Ok(())
    }
}
