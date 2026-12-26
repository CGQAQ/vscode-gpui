//! Files as the editor needs them, on this computer or another one. A path
//! with the mark of `remote` goes over the connection, which takes time. The
//! thread that draws never waits for it. There, only what was loaded before
//! can be read, and anything else fails.
use crate::remote::{self, known, link};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
    pin::pin,
    sync::{Arc, OnceLock},
    task::{Context, Poll, Wake},
    thread::{self, ThreadId},
    time::{Duration, SystemTime},
};

pub mod kept;
mod parts;
pub use parts::{Bytes, open, part};

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub folder: bool,
    pub file: bool,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl Loaded {
    pub fn is_gone(&self) -> bool {
        matches!(self.found, Err((io::ErrorKind::NotFound, _)))
    }

    /// The connection has ended before the file was here.
    pub fn is_cut_off(&self) -> bool {
        matches!(self.found, Err((io::ErrorKind::NotConnected, _)))
    }
}

impl Meta {
    fn new(meta: &fs::Metadata) -> Self {
        Self {
            folder: meta.is_dir(),
            file: meta.is_file(),
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }

    /// The answer of a server. Its times are milliseconds.
    fn there(value: &Value) -> Option<Self> {
        let kind = value["type"].as_u64()?;
        let time = Duration::from_millis(value["mtime"].as_u64()?);
        Some(Self {
            folder: kind & 2 != 0,
            file: kind & 1 != 0,
            len: value["size"].as_u64()?,
            modified: Some(SystemTime::UNIX_EPOCH + time),
        })
    }
}

/// What came with one answer. Folders and files that are too large have no
/// bytes.
#[derive(Clone, Debug)]
pub struct File {
    pub meta: Meta,
    pub bytes: Option<Vec<u8>>,
}

/// A file of another computer, or why there is none.
#[derive(Clone, Debug)]
pub struct Loaded {
    path: PathBuf,
    found: Result<File, (io::ErrorKind, String)>,
}

thread_local! {
    static LOADED: RefCell<Vec<Loaded>> = const { RefCell::new(vec![]) };
}

static DRAWS: OnceLock<ThreadId> = OnceLock::new();

/// This thread draws, so it must never wait for another computer.
pub fn never_wait_here() {
    let _ = DRAWS.set(thread::current().id());
}

pub fn may_wait() -> io::Result<()> {
    match DRAWS.get() == Some(&thread::current().id()) {
        true => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "This file isn't on this computer and hasn't been loaded yet.",
        )),
        false => Ok(()),
    }
}

/// Everything in `use_it` can read this file.
pub fn with<T>(loaded: Loaded, use_it: impl FnOnce() -> T) -> T {
    with_all(vec![loaded], use_it)
}

pub fn with_all<T>(mut loaded: Vec<Loaded>, use_it: impl FnOnce() -> T) -> T {
    let before = LOADED.with_borrow_mut(|all| {
        let before = all.len();
        all.append(&mut loaded);
        before
    });
    let result = use_it();
    LOADED.with_borrow_mut(|all| all.truncate(before));
    result
}

impl Loaded {
    pub fn is_of(&self, path: &Path) -> bool {
        self.path == path
    }
}

/// Whether the file can be read right now.
pub fn is_loaded(path: &Path) -> bool {
    LOADED.with_borrow(|all| all.iter().any(|it| it.path == path))
}

fn loaded(path: &Path) -> Option<io::Result<File>> {
    LOADED.with_borrow(|all| {
        let loaded = all.iter().rfind(|it| it.path == path)?;
        let error = |(kind, text)| io::Error::new(kind, text);
        Some(loaded.found.clone().map_err(error))
    })
}

/// Run something to its end on a thread that has nothing else to do.
fn wait<T>(work: impl Future<Output = T>) -> T {
    struct Unpark(thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut work = pin!(work);
    loop {
        match work.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(result) => return result,
            Poll::Pending => thread::park(),
        }
    }
}

async fn ask(
    path: &Path,
    what: &str,
    more: Value,
    bytes: Option<&[u8]>,
) -> io::Result<link::Answer> {
    let answer = link::to(path)?.ask(what, path, more, bytes);
    match answer.recv().await {
        Ok(answer) => answer,
        Err(_) => Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "The connection ended before the answer came.",
        )),
    }
}

/// What another thread than the one that draws can wait for.
pub fn now<T>(work: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    may_wait()?;
    wait(work)
}

fn unreadable() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Unreadable answer")
}

/// The same as `metadata` for a file of another computer.
pub async fn look(path: &Path) -> io::Result<Meta> {
    let answer = ask(path, "stat", Value::Null, None).await?;
    known::permits(path, answer.value["permissions"].as_u64().unwrap_or(0));
    Meta::there(&answer.value).ok_or_else(unreadable)
}

/// Bring a file of another computer here, unless it has more bytes than this.
pub async fn load(path: PathBuf, limit: u64) -> Loaded {
    let found = match load_there(&path, limit).await {
        Ok(file) => Ok(file),
        Err(error) => Err((error.kind(), error.to_string())),
    };
    Loaded { path, found }
}

/// The file, if it isn't the one that somebody has seen. Nobody knows that
/// while there is no connection.
pub async fn newer(path: PathBuf, seen: Option<crate::document::Stamp>) -> Option<Loaded> {
    match look(&path).await {
        Ok(meta) if seen.is_some() && crate::document::Stamp::there(&meta) == seen => None,
        Ok(_) => {
            let file = load(path, crate::document::MOST as u64).await;
            let gone = |(kind, _): &(io::ErrorKind, String)| *kind == io::ErrorKind::NotFound;
            file.found.as_ref().err().is_none_or(gone).then_some(file)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(Loaded {
            path,
            found: Err((error.kind(), error.to_string())),
        }),
        Err(_) => None,
    }
}

async fn load_there(path: &Path, limit: u64) -> io::Result<File> {
    let answer = ask(path, "read", json!({"limit": limit}), None).await?;
    known::permits(path, answer.value["permissions"].as_u64().unwrap_or(0));
    let meta = Meta::there(&answer.value).ok_or_else(unreadable)?;
    let bytes = (meta.file && meta.len <= limit).then_some(answer.bytes);
    Ok(File { meta, bytes })
}

pub fn metadata(path: &Path) -> io::Result<Meta> {
    if !remote::is(path) {
        return Ok(Meta::new(&fs::metadata(path)?));
    }
    if let Some(found) = loaded(path) {
        return Ok(found?.meta);
    }
    may_wait()?;
    wait(look(path))
}

/// A file of another computer that was loaded, or comes now.
pub fn fetch(path: &Path, limit: u64) -> io::Result<File> {
    if let Some(found) = loaded(path) {
        return found;
    }
    may_wait()?;
    wait(load_there(path, limit))
}

/// The first bytes of a file.
pub fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    use io::Read;
    let mut bytes = vec![];
    if remote::is(path) {
        bytes = (fetch(path, most)?.bytes).ok_or(io::ErrorKind::FileTooLarge)?;
        bytes.truncate(most as usize);
    } else {
        (fs::File::open(path)?.take(most)).read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

/// What a folder contains, in any order. Links count as what they lead to, if
/// that is known.
pub struct Item {
    pub path: PathBuf,
    pub folder: bool,
    pub link: bool,
}

/// The rows of a folder. Those of another computer can be missing at first.
/// They are on their way then.
pub fn items(folder: &Path) -> io::Result<Vec<Item>> {
    if remote::is(folder) {
        let rows = known::list(folder).ok_or(io::ErrorKind::WouldBlock)?;
        let item = |row: &known::Row| Item {
            path: folder.join(&row.name),
            folder: row.folder,
            link: row.link,
        };
        return Ok(rows.iter().map(item).collect());
    }
    let item = |entry: fs::DirEntry| {
        let kind = entry.file_type().ok();
        Item {
            path: entry.path(),
            folder: kind.is_some_and(|kind| kind.is_dir()),
            link: kind.is_some_and(|kind| kind.is_symlink()),
        }
    };
    Ok(fs::read_dir(folder)?.flatten().map(item).collect())
}

/// The rows of a folder as they are now. This waits for another computer.
pub fn items_now(folder: &Path) -> io::Result<Vec<Item>> {
    if remote::is(folder) {
        hidden_now(folder)?;
    }
    items(folder)
}

/// Bring the rows of a folder that isn't here. The names are those that no
/// path here can have.
pub fn hidden_now(folder: &Path) -> io::Result<Vec<String>> {
    may_wait()?;
    wait(async {
        let answer = ask(folder, "list", Value::Null, None).await?;
        let (rows, others) = link::rows(&answer.value);
        known::arrived(folder, Some(rows));
        Ok(others.into_iter().map(str::to_owned).collect())
    })
}

/// Make a folder with those around it.
pub fn make_folders(folder: &Path) -> io::Result<()> {
    if !remote::is(folder) {
        return fs::create_dir_all(folder);
    }
    may_wait()?;
    wait(ask(folder, "mkdir", Value::Null, None))?;
    folder.ancestors().skip(1).for_each(known::outdated);
    Ok(())
}

/// When a folder or file changed. For another computer this is a time that
/// only says whether something is new.
pub fn modified(path: &Path) -> Option<SystemTime> {
    if remote::is(path) {
        return known::version(path);
    }
    fs::metadata(path).ok()?.modified().ok()
}

/// Whether this is a folder, as far as it is known without asking.
pub fn is_dir(path: &Path) -> bool {
    if remote::is(path) {
        return known::row(path).flatten().is_some_and(|row| row.folder);
    }
    path.is_dir()
}

/// Changes to files of another computer. Nothing here touches this one.
pub mod there {
    use super::*;
    use anyhow::{Context as _, Result, ensure};

    /// How a save treats what it finds.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Replace {
        /// Somebody else may have changed the file.
        pub newer: bool,
        /// The permissions of the file may be against it.
        pub locked: bool,
    }

    /// Write a file whose contents were `before` when they came here. As in
    /// VS Code, the times decide first whether that still holds.
    pub async fn save(
        path: &Path,
        bytes: &[u8],
        seen: Option<crate::document::Stamp>,
        before: &[u8],
        replace: Replace,
    ) -> Result<Meta> {
        match look(path).await {
            Ok(meta) => {
                ensure!(meta.file, "Expected a regular file");
                let same = seen.is_some() && crate::document::Stamp::there(&meta) == seen;
                if !same && !replace.newer {
                    let limit = crate::document::MOST as u64;
                    let now = load_there(path, limit).await?;
                    if now.bytes.as_deref() != Some(before) {
                        return Err(crate::document::Conflict.into());
                    }
                }
            }
            // Saving restores a file that somebody deleted.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let more = json!({"unlock": replace.locked});
        let answer = match ask(path, "write", more, Some(bytes)).await {
            Err(error) if error.kind() == io::ErrorKind::ReadOnlyFilesystem => {
                return Err(crate::document::Locked.into());
            }
            answer => answer?,
        };
        known::outdated(path.parent().unwrap_or(path));
        Ok(Meta::there(&answer.value).ok_or_else(unreadable)?)
    }

    /// The server refuses a name that is taken.
    fn say(error: io::Error, path: &Path) -> anyhow::Error {
        match error.kind() {
            io::ErrorKind::AlreadyExists => {
                anyhow::anyhow!("“{}” already exists", crate::document::name(path))
            }
            _ => error.into(),
        }
    }

    /// Make a file with these bytes or else a folder, with the folders around
    /// it.
    pub async fn create(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
        let what = if bytes.is_some() { "write" } else { "mkdir" };
        let made = ask(path, what, json!({"fresh": true}), bytes).await;
        path.ancestors().skip(1).for_each(known::outdated);
        made.map(drop).map_err(|error| say(error, path))
    }

    /// Give a file these bytes, whatever is in it now.
    pub async fn fill(path: &Path, bytes: &[u8]) -> Result<()> {
        let filled = ask(path, "write", Value::Null, Some(bytes)).await;
        known::outdated(path.parent().unwrap_or(path));
        Ok(filled.map(drop)?)
    }

    /// How something gets to another place.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct How {
        /// The old one stays.
        pub copy: bool,
        /// Whatever has the name goes.
        pub replace: bool,
    }

    /// Copy or move something to another name on the same computer.
    pub async fn carry(from: &Path, to: &Path, how: How) -> Result<()> {
        let target = link::name(to).context("Expected a path of the other computer")?;
        ensure!(
            remote::together(from, to),
            "Both names must be on the same computer"
        );
        let what = if how.copy { "copy" } else { "rename" };
        let more = json!({"to": target, "overwrite": how.replace});
        let carried = ask(from, what, more, None).await;
        for path in [from, to] {
            known::outdated_below(path);
            path.ancestors().skip(1).for_each(known::outdated);
        }
        carried.map(drop).map_err(|error| say(error, to))
    }

    /// Delete a file or a folder with everything in it for good.
    pub async fn delete(path: &Path) -> Result<()> {
        ask(path, "delete", Value::Null, None).await?;
        known::outdated_below(path);
        known::outdated(path.parent().unwrap_or(path));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loaded_file_can_be_read_without_waiting() {
        let path = remote::path("test+disk", "/work/a.txt").unwrap();
        let other = remote::path("test+disk", "/work/b.txt").unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_millis(1500);
        let meta = Meta::there(&json!({"type": 65, "mtime": 1500, "size": 2})).unwrap();
        assert_eq!((meta.file, meta.folder, meta.len), (true, false, 2));
        assert_eq!(meta.modified, Some(time));
        let file = Loaded {
            path: path.clone(),
            found: Ok(File {
                meta: meta.clone(),
                bytes: Some(b"hi".to_vec()),
            }),
        };
        assert!(!is_loaded(&path));
        with(file, || {
            assert!(is_loaded(&path) && !is_loaded(&other));
            assert_eq!(metadata(&path).unwrap(), meta);
            assert_eq!(read(&path, 10).unwrap(), b"hi");
            assert_eq!(read(&path, 1).unwrap(), b"h");
            let gone = Loaded {
                path: other.clone(),
                found: Err((io::ErrorKind::NotFound, "No such file".into())),
            };
            with(gone, || {
                assert_eq!(
                    metadata(&other).unwrap_err().kind(),
                    io::ErrorKind::NotFound
                );
                assert_eq!(read(&other, 10).unwrap_err().to_string(), "No such file");
            });
            assert!(is_loaded(&path));
        });
        // There is no connection.
        assert_eq!(
            metadata(&path).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        assert_eq!(
            read(&path, 1).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        assert!(modified(&path).is_none() && !is_dir(&path));
        assert_eq!(
            items(&path).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn files_of_this_computer_are_read_as_ever() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "hello").unwrap();
        fs::create_dir(dir.path().join("b")).unwrap();
        let mut rows: Vec<_> = (items(dir.path()).unwrap().into_iter())
            .map(|row| (crate::document::name(&row.path), row.folder, row.link))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [("a.txt".into(), false, false), ("b".into(), true, false)]
        );
        let file = dir.path().join("a.txt");
        assert_eq!(read(&file, 2).unwrap(), b"he");
        assert!(metadata(&file).unwrap().file && is_dir(dir.path()));
        assert_eq!(modified(&file), metadata(&file).unwrap().modified);
    }
}
