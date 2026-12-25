//! Files of a repository, on the computer that has it. The names are those of
//! `std::fs`. A link stays a link here, which matters for Git.
use super::ahead;
use crate::{disk, document::Stamp, remote};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
    Link,
    Other,
}

/// Who may do what with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights {
    pub readonly: bool,
    /// The bits of Unix, if there are any.
    pub mode: Option<u32>,
}

impl Rights {
    fn new(readonly: bool, mode: Option<u32>) -> Self {
        let mode = mode.map(|mode| mode & 0o7777);
        Self { readonly, mode }
    }

    /// Whether its owner can run it, if the system knows that at all.
    pub fn runs(self) -> Option<bool> {
        Some(self.mode? & 0o100 != 0)
    }
}

/// What is known about a file without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    kind: Kind,
    len: u64,
    modified: Option<SystemTime>,
    stamp: Option<Stamp>,
    rights: Rights,
    links: u64,
    /// Where it is. Two names of one file have the same.
    place: Option<(String, String)>,
}

impl Kind {
    fn new(name: &str) -> Self {
        match name {
            "file" => Self::File,
            "folder" => Self::Folder,
            "link" => Self::Link,
            _ => Self::Other,
        }
    }
}

impl From<fs::FileType> for Kind {
    fn from(kind: fs::FileType) -> Self {
        if kind.is_symlink() {
            Self::Link
        } else if kind.is_dir() {
            Self::Folder
        } else if kind.is_file() {
            Self::File
        } else {
            Self::Other
        }
    }
}

impl Metadata {
    fn here(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let (mode, links, place) = {
            use std::os::unix::fs::MetadataExt;
            let place = (meta.dev().to_string(), meta.ino().to_string());
            (Some(meta.mode()), meta.nlink(), Some(place))
        };
        #[cfg(not(unix))]
        let (mode, links, place) = (None, 1, None);
        Self {
            kind: meta.file_type().into(),
            len: meta.len(),
            modified: meta.modified().ok(),
            stamp: Stamp::new(meta),
            rights: Rights::new(meta.permissions().readonly(), mode),
            links,
            place,
        }
    }

    fn there(path: &Path, value: &Value) -> Option<Self> {
        let time = value["time"].as_f64().filter(|time| *time >= 0.);
        let time = time.and_then(|time| Duration::try_from_secs_f64(time / 1000.).ok());
        let modified = time.map(|time| SystemTime::UNIX_EPOCH + time);
        // Windows only knows whether somebody may write.
        let mode = value["mode"].as_u64()? as u32;
        let is_windows = remote::there(path)?.as_bytes().get(2) == Some(&b':');
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        let kind = Kind::new(value["kind"].as_str()?);
        let len = value["size"].as_u64()?;
        let meta = disk::Meta {
            folder: kind == Kind::Folder,
            file: kind == Kind::File,
            len,
            modified,
        };
        Some(Self {
            kind,
            len,
            modified,
            stamp: Stamp::there(&meta),
            rights: Rights::new(mode & 0o222 == 0, (!is_windows).then_some(mode)),
            links: value["links"].as_u64().unwrap_or(1),
            place: text("dev").zip(text("ino")),
        })
    }

    pub fn is_file(&self) -> bool {
        self.kind == Kind::File
    }

    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Folder
    }

    pub fn is_symlink(&self) -> bool {
        self.kind == Kind::Link
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified
            .ok_or_else(|| io::ErrorKind::Unsupported.into())
    }

    /// The same as an editor keeps for its file.
    pub fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    pub fn rights(&self) -> Rights {
        self.rights
    }

    pub fn links(&self) -> u64 {
        self.links
    }

    pub fn place(&self) -> Option<&(String, String)> {
        self.place.as_ref()
    }
}

fn question(path: &Path, what: &str, more: Value) -> io::Result<Value> {
    let mut question = json!({"do": what});
    question["path"] = remote::there(path)
        .ok_or(io::ErrorKind::InvalidInput)?
        .into();
    if let (Some(question), Value::Object(more)) = (question.as_object_mut(), more) {
        question.extend(more);
    }
    Ok(question)
}

/// Ask the other computer about this path.
fn ask(path: &Path, what: &str, more: Value) -> io::Result<Value> {
    ahead::file(path, question(path, what, more)?)
}

fn unreadable() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Unreadable answer")
}

/// The other end of a rename or a copy, on the same computer.
fn target(from: &Path, to: &Path) -> io::Result<String> {
    let same = remote::authority(from) == remote::authority(to);
    let to = remote::there(to).filter(|_| same);
    to.ok_or_else(|| io::ErrorKind::CrossesDevices.into())
}

pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    if !remote::is(path) {
        return Ok(Metadata::here(&fs::symlink_metadata(path)?));
    }
    let value = ask(path, "lstat", Value::Null)?;
    Metadata::there(path, &value).ok_or_else(unreadable)
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    if !remote::is(path) {
        return Ok(Metadata::here(&fs::metadata(path)?));
    }
    let value = ask(path, "stat", Value::Null)?;
    Metadata::there(path, &value).ok_or_else(unreadable)
}

pub fn try_exists(path: impl AsRef<Path>) -> io::Result<bool> {
    match metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    try_exists(path).unwrap_or(false)
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|meta| meta.is_file())
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// The path without links, as the app writes it.
pub fn canonicalize(path: impl AsRef<Path>) -> anyhow::Result<PathBuf> {
    let path = path.as_ref();
    let Some(authority) = remote::authority(path) else {
        return Ok(crate::workspace::canonicalize(path)?);
    };
    let real = ask(path, "real", Value::Null)?;
    let real = real.as_str().and_then(|real| remote::path(authority, real));
    Ok(real.ok_or_else(unreadable)?)
}

/// The first bytes of a file, and what is known about just this one.
pub fn open(path: impl AsRef<Path>, most: u64) -> io::Result<(Metadata, Vec<u8>)> {
    use io::Read;
    let path = path.as_ref();
    if !remote::is(path) {
        let file = fs::File::open(path)?;
        let (meta, mut bytes) = (Metadata::here(&file.metadata()?), vec![]);
        file.take(most).read_to_end(&mut bytes)?;
        return Ok((meta, bytes));
    }
    let value = ask(path, "read", json!({"most": most}))?;
    let data = value["data"].as_str().ok_or_else(unreadable)?;
    let bytes = BASE64_STANDARD.decode(data).map_err(|_| unreadable())?;
    Ok((Metadata::there(path, &value).ok_or_else(unreadable)?, bytes))
}

pub fn read_most(path: impl AsRef<Path>, most: u64) -> io::Result<Vec<u8>> {
    Ok(open(path, most)?.1)
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    match remote::is(path) {
        true => read_most(path, crate::document::MOST as u64),
        false => fs::read(path),
    }
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// One row of a folder.
pub struct Entry {
    path: PathBuf,
    kind: Kind,
}

impl Entry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Folder
    }

    pub fn is_link(&self) -> bool {
        self.kind == Kind::Link
    }
}

pub fn read_dir(folder: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    let folder = folder.as_ref();
    if !remote::is(folder) {
        let entry = |entry: fs::DirEntry| Entry {
            path: entry.path(),
            kind: entry.file_type().map_or(Kind::Other, Kind::from),
        };
        return Ok(fs::read_dir(folder)?.flatten().map(entry).collect());
    }
    rows(folder, &ask(folder, "list", Value::Null)?)
}

/// The same for several folders. One question is enough for all of them.
pub fn read_dirs(folders: &[PathBuf]) -> Vec<io::Result<Vec<Entry>>> {
    let first = folders.first().filter(|folder| remote::is(folder));
    let Some(first) = first else {
        return folders.iter().map(read_dir).collect();
    };
    let questions = folders
        .iter()
        .map(|folder| question(folder, "list", Value::Null));
    let answers = questions.collect::<io::Result<_>>();
    match answers.and_then(|questions| ahead::all(first, questions)) {
        Ok(answers) => {
            let all = folders.iter().zip(answers);
            all.map(|(folder, answer)| rows(folder, &answer?)).collect()
        }
        Err(error) => {
            let fail = |_| Err(io::Error::new(error.kind(), error.to_string()));
            folders.iter().map(fail).collect()
        }
    }
}

fn rows(folder: &Path, rows: &Value) -> io::Result<Vec<Entry>> {
    let rows = rows.as_array().ok_or_else(unreadable)?.iter();
    let rows = rows.filter_map(|row| Some((row[0].as_str()?, row[1].as_str()?)));
    let entry = |(name, kind): (&str, &str)| Entry {
        path: folder.join(name),
        kind: Kind::new(kind),
    };
    // Some names can't be part of a path on this computer.
    Ok(rows
        .filter(|(name, _)| remote::usable(name))
        .map(entry)
        .collect())
}

pub fn create_dir_all(folder: impl AsRef<Path>) -> io::Result<()> {
    let folder = folder.as_ref();
    match remote::is(folder) {
        true => ask(folder, "mkdir", Value::Null).map(drop),
        false => fs::create_dir_all(folder),
    }
}

fn data(bytes: &[u8]) -> Value {
    json!({"data": BASE64_STANDARD.encode(bytes)})
}

/// Write a file. On the other computer nobody ever sees a half of it.
pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let path = path.as_ref();
    match remote::is(path) {
        true => ask(path, "write", data(bytes.as_ref())).map(drop),
        false => fs::write(path, bytes),
    }
}

/// Write a file that nobody has made yet.
pub fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::Write;
    if remote::is(path) {
        let mut more = data(bytes);
        more["fresh"] = true.into();
        return ask(path, "write", more).map(drop);
    }
    let mut new = fs::OpenOptions::new();
    new.write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    if !remote::is(from) && !remote::is(to) {
        return fs::rename(from, to);
    }
    let to = target(from, to)?;
    ask(from, "rename", json!({"to": to, "over": true})).map(drop)
}

/// The same, but only if nothing has the new name. For another computer alone.
pub(super) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let to = target(from, to)?;
    ask(from, "rename", json!({"to": to})).map(drop)
}

/// The place that the other computer has given to a file.
fn placed(path: &Path, value: &Value) -> io::Result<PathBuf> {
    let place = value["path"].as_str().zip(remote::authority(path));
    let place = place.and_then(|(place, authority)| remote::path(authority, place));
    place.ok_or_else(unreadable)
}

/// See `Temp`. All three are for another computer.
pub(super) fn beside(path: &Path, bytes: &[u8], rights: Option<Rights>) -> io::Result<PathBuf> {
    let mut more = data(bytes);
    if let Some(mode) = rights.and_then(|rights| rights.mode) {
        more["mode"] = mode.into();
    }
    placed(path, &ask(path, "beside", more)?)
}

pub(super) fn aside(path: &Path) -> io::Result<PathBuf> {
    placed(path, &ask(path, "aside", Value::Null)?)
}

/// Remove a file, and don't wait for that.
pub(super) fn forget(path: &Path) {
    if let Some(there) = remote::there(path) {
        ahead::tell(path, json!({"do": "remove", "path": there}));
    }
}

pub fn set_rights(path: &Path, rights: Rights) -> io::Result<()> {
    if remote::is(path) {
        return match rights.mode {
            Some(mode) => ask(path, "chmod", json!({"mode": mode})).map(drop),
            None => Ok(()),
        };
    }
    #[cfg(unix)]
    if let Some(mode) = rights.mode {
        let rights = std::os::unix::fs::PermissionsExt::from_mode(mode);
        return fs::set_permissions(path, rights);
    }
    let mut now = fs::metadata(path)?.permissions();
    if now.readonly() != rights.readonly {
        now.set_readonly(rights.readonly);
        fs::set_permissions(path, now)?;
    }
    Ok(())
}

/// Copy a file with its rights, also over another one.
pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    if !remote::is(from) && !remote::is(to) {
        return fs::copy(from, to).map(drop);
    }
    let to = target(from, to)?;
    ask(from, "copy", json!({"to": to})).map(drop)
}

/// Make a link that leads to a folder of the same computer.
pub fn link_folder(folder: &Path, at: &Path) -> io::Result<()> {
    if !remote::is(folder) && !remote::is(at) {
        return super::links::to_folder(folder, at);
    }
    let at = target(folder, at)?;
    ask(folder, "link", json!({"to": at})).map(drop)
}

/// Copy files and whole folders from one folder to another one of the same
/// computer, unless something is there. Says which could not be copied.
pub fn bring(from: &Path, to: &Path, names: &[String]) -> io::Result<Vec<String>> {
    if names.is_empty() {
        return Ok(vec![]);
    }
    if remote::is(from) || remote::is(to) {
        let to = target(from, to)?;
        let missed = ask(from, "bring", json!({"to": to, "names": names}))?;
        return serde_json::from_value(missed).map_err(|_| unreadable());
    }
    let one = |name: &String| -> io::Result<()> {
        let (from, to) = (from.join(name), to.join(name));
        match fs::symlink_metadata(&to) {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::create_dir_all(to.parent().unwrap_or(&to))?;
        super::links::copy(&from, &to)
    };
    // Many small files take most of their time to open.
    let next = AtomicUsize::new(0);
    let work = || {
        let mut missed = vec![];
        while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
            if let Err(error) = one(name) {
                missed.push(format!("{name}: {error}"));
            }
        }
        missed
    };
    Ok(std::thread::scope(|scope| {
        let workers: Vec<_> = (0..names.len().min(8)).map(|_| scope.spawn(work)).collect();
        let missed = workers.into_iter().map(|worker| worker.join());
        missed
            .flat_map(|missed| missed.unwrap_or_default())
            .collect()
    }))
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    match remote::is(path) {
        true => ask(path, "remove", Value::Null).map(drop),
        false => fs::remove_file(path),
    }
}

/// Remove a link to a folder, and not what is in that folder.
pub fn remove_link(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    match cfg!(windows) && !remote::is(path) {
        true => fs::remove_dir(path),
        false => remove_file(path),
    }
}

/// Remove a folder if nothing is in it.
pub fn remove_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    match remote::is(path) {
        true => ask(path, "rmdir", Value::Null).map(drop),
        false => fs::remove_dir(path),
    }
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    match remote::is(path) {
        true => ask(path, "removeAll", Value::Null).map(drop),
        false => fs::remove_dir_all(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_computers_describe_a_file_the_same_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        create(&file, b"one").unwrap();
        assert!(create(&file, b"two").is_err());
        assert_eq!(read_to_string(&file).unwrap(), "one");
        assert_eq!(read_most(&file, 2).unwrap(), b"on");
        let here = symlink_metadata(&file).unwrap();
        assert!(here.is_file() && !here.is_dir() && here.len() == 3 && !here.rights().readonly);
        let rows = read_dir(dir.path()).unwrap();
        assert!(rows.len() == 1 && rows[0].path() == file && !rows[0].is_dir());

        let path = remote::path("test+git", "/work/a.txt").unwrap();
        let value = json!({"kind": "link", "size": 3, "time": 1500.25, "mode": 0o100555,
            "links": 2, "ino": "7", "dev": "1"});
        let there = Metadata::there(&path, &value).unwrap();
        assert!(there.is_symlink() && there.rights().readonly && there.links() == 2);
        assert_eq!(there.rights().mode, Some(0o555));
        assert_eq!(there.rights().runs(), Some(true));
        assert_eq!(there.place(), Some(&("1".into(), "7".into())));
        let path = remote::path("test+git", "/c:/work").unwrap();
        assert_eq!(Metadata::there(&path, &value).unwrap().rights().mode, None);
        assert_eq!(Metadata::there(&path, &json!({"kind": "file"})), None);
    }

    #[test]
    fn nothing_falls_back_to_this_computer() {
        let path = remote::path("test+nobody", "/").unwrap();
        for error in [
            symlink_metadata(&path).unwrap_err(),
            read(&path).unwrap_err(),
            create_dir_all(&path).unwrap_err(),
            remove_dir_all(&path).unwrap_err(),
            write(&path, "x").unwrap_err(),
            create(&path, b"x").unwrap_err(),
            link_folder(&path, &path.join("to")).unwrap_err(),
            bring(&path, &path.join("to"), &["a".into()]).unwrap_err(),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::NotConnected);
        }
        assert!(canonicalize(&path).is_err() && !exists(&path));
        let here = tempfile::tempdir().unwrap();
        for (from, to) in [(path.as_path(), here.path()), (here.path(), &path)] {
            assert!(rename(from, to).is_err() && copy(from, to).is_err());
            assert!(link_folder(from, to).is_err() && bring(from, to, &["a".into()]).is_err());
        }
    }
}
