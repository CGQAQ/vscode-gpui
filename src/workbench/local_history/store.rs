//! Local history holds only bounded UTF-8 snapshots. The private index maps
//! immutable blobs to a path. Never use an index value as a storage filename
//! or as a restore destination without validating it.
use crate::{
    disk,
    document::{self, Stamp},
    remote,
    workspace::{self, Project},
};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
mod found;
mod moves;
mod shelf;
pub(in crate::workbench) use found::Found;
pub(in crate::workbench) use moves::Moves;

/// What a comparison can show. The setting for the size is smaller.
pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Those of the files that share an index.
const MAX_ENTRIES: usize = 2000;
const MAX_INDEX: usize = 8 * 1024 * 1024;
const MAX_NAME: usize = 1000;

/// How much is kept, from the settings for one file.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    pub file: usize,
    /// Entries of one kind that are this close together become one.
    pub merge: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file: MAX_ENTRIES,
            merge: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) enum Event {
    BeforeSave,
    Saved,
    Replaced,
    Deleted,
    BeforeRestore,
    Created,
    Restored,
    Moved,
    Renamed,
}

impl Event {
    /// Entries that only keep a text. The same text twice is one of them.
    fn plain(self) -> bool {
        !matches!(
            self,
            Self::Created | Self::Restored | Self::Moved | Self::Renamed
        )
    }

    /// The text from before a change must survive the next change.
    fn merges(self) -> bool {
        !matches!(self, Self::BeforeSave | Self::BeforeRestore | Self::Deleted)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workbench) struct Entry {
    #[serde(with = "remote::written")]
    pub(in crate::workbench) path: PathBuf,
    pub(in crate::workbench) time: i64,
    pub(super) event: Event,
    /// The name that the user gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<String>,
    /// Where a moved file came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) note: Option<String>,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved: Option<moves::Origin>,
    /// What the system called the file then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    /// The file was deleted here, with this text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
}

impl Entry {
    /// The same version, whatever its name is now.
    pub(in crate::workbench) fn same(&self, other: &Self) -> bool {
        self.time == other.time
            && self.event == other.event
            && self.digest == other.digest
            && self.path == other.path
            && self.moved == other.moved
    }

    #[cfg(test)]
    pub(super) fn sample(path: &Path, time: i64) -> Self {
        Self {
            path: path.to_owned(),
            time,
            event: Event::Saved,
            name: None,
            note: None,
            digest: digest(path, "text"),
            moved: None,
            file: None,
            deleted: false,
        }
    }

    /// Tells entries of one file apart in an address.
    pub(in crate::workbench) fn id(&self) -> String {
        format!("{}-{}", self.time, &self.digest[..12])
    }
}

/// A text to keep.
pub(super) struct Version<'a> {
    pub event: Event,
    pub name: Option<&'a str>,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
struct Disk {
    text: String,
    stamp: Stamp,
}

#[derive(Debug)]
pub(in crate::workbench) struct Review {
    pub(in crate::workbench) entry: Entry,
    dir: PathBuf,
    /// The folder of the file, or the one where its folder is made again.
    folder: PathBuf,
    folder_id: PathBuf,
    current: Option<Disk>,
    pub(in crate::workbench) unchanged: bool,
}

impl Review {
    pub(super) fn current_size(&self) -> usize {
        self.current.as_ref().map_or(0, |file| file.text.len())
    }

    pub(in crate::workbench) fn exists(&self) -> bool {
        self.current.is_some()
    }
}

pub(in crate::workbench) struct Store {
    project: Project,
    dir: PathBuf,
    pub(super) limits: Limits,
}

/// What an address has below its drive.
fn below<'a>(drive: &str, address: &'a str) -> Option<&'a str> {
    let (start, rest) = address.split_at_checked(drive.len())?;
    start.eq_ignore_ascii_case(drive).then_some(rest)
}

/// A path of another computer without the colon of a drive. Patterns would take
/// it for a drive of this one.
fn flat(there: &str) -> String {
    match there.as_bytes() {
        [b'/', letter, b':', ..] if letter.is_ascii_alphabetic() => {
            format!("/{}{}", letter.to_ascii_lowercase() as char, &there[3..])
        }
        _ => there.to_owned(),
    }
}

/// A pattern with a whole address, for files of this computer or for those that
/// are `there`.
fn whole(pattern: &str, there: bool) -> Option<String> {
    let text = pattern.replace('\\', "/");
    if !there {
        return Path::new(pattern).is_absolute().then_some(text);
    }
    match text.as_bytes() {
        [b'/', ..] => Some(flat(&text)),
        [_, b':', b'/', ..] => Some(flat(&format!("/{text}"))),
        _ => None,
    }
}

pub(super) fn excluded(root: &Path, path: &Path, rules: &serde_json::Value) -> bool {
    let Some(rules) = rules.as_object().filter(|rules| !rules.is_empty()) else {
        return false;
    };
    let there = |path: &Path| remote::there(path).map(|path| flat(&path));
    let far = there(path).zip(there(root));
    let (path, root) = match &far {
        Some((path, root)) => (Path::new(path), Path::new(root)),
        None => (path, root),
    };
    let drive = path.ancestors().last().unwrap_or(root);
    let mut builders = [root, drive].map(|root| {
        let mut builder = ignore::gitignore::GitignoreBuilder::new(root);
        builder.allow_unclosed_class(false);
        builder
    });
    for (pattern, enabled) in rules {
        if enabled != true {
            continue;
        }
        let whole = whole(pattern, far.is_some());
        let is_whole = whole.is_some();
        let glob = if let Some(pattern) = whole {
            let drive = drive.to_string_lossy().replace('\\', "/");
            let Some(rest) = below(&drive, &pattern).map(str::to_owned) else {
                continue;
            };
            format!("/{rest}")
        } else if pattern.starts_with(['!', '#']) {
            format!("\\{pattern}")
        } else {
            pattern.trim_start_matches("./").to_owned()
        };
        if builders[usize::from(is_whole)]
            .add_line(None, &glob)
            .is_err()
        {
            return true;
        }
    }
    builders.iter().any(|builder| match builder.build() {
        Ok(matcher) => matcher.matched_path_or_any_parents(path, false).is_ignore(),
        Err(_) => true,
    })
}

/// Folders that are made by programs. Outside of a workspace the name of a
/// folder says nothing.
fn is_made(path: &Path) -> bool {
    path.components().any(|part| {
        let part = part.as_os_str();
        part.eq_ignore_ascii_case("node_modules") || part.eq_ignore_ascii_case("target")
    })
}

/// Whether nothing in this address looks like a secret.
fn allowed(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        && path.components().all(|component| {
            let Component::Normal(part) = component else {
                return false;
            };
            let part = part.to_string_lossy().to_lowercase();
            !part.starts_with('.')
                && !part.contains([':', '\\'])
                && !part.ends_with(['.', ' '])
                && !matches!(
                    part.split('.').next(),
                    Some(
                        "token"
                            | "tokens"
                            | "auth"
                            | "passwd"
                            | "id_rsa"
                            | "id_ecdsa"
                            | "id_ed25519"
                            | "id_dsa"
                    )
                )
                && part != "shadow"
                && ![
                    "secret",
                    "password",
                    "credential",
                    "private_key",
                    "private-key",
                    "access_token",
                    "access-token",
                    "api_key",
                    "api-key",
                    "apikey",
                ]
                .iter()
                .any(|s| part.contains(s))
                && ![
                    "env",
                    "key",
                    "pem",
                    "pfx",
                    "cer",
                    "crt",
                    "p12",
                    "kdbx",
                    "keystore",
                    "jks",
                    "ppk",
                    "gpg",
                    "asc",
                    "token",
                    "code-workspace",
                    "code-search",
                ]
                .contains(&part.rsplit('.').next().unwrap_or_default())
        })
}

/// The names in an address, without the drive and the computer.
fn names(path: &Path) -> PathBuf {
    let Some(there) = remote::there(path) else {
        let names = path.components();
        return names
            .filter(|part| matches!(part, Component::Normal(_)))
            .collect();
    };
    let names = there.split('/').filter(|name| !name.is_empty());
    names.skip(remote::on_windows(path).into()).collect()
}

/// A whole address without ways around it.
fn is_plain(path: &Path) -> bool {
    let text = match remote::is(path) {
        true => remote::there(path),
        false => (path.is_absolute().then(|| path.to_str()).flatten()).map(str::to_owned),
    };
    text.is_some_and(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
}

pub(super) fn eligible(text: &str) -> bool {
    text.len() <= MAX_BYTES
        && !text
            .bytes()
            .any(|b| b < 32 && !matches!(b, b'\n' | b'\r' | b'\t'))
        && !text.contains("PRIVATE KEY-----")
        && text.bytes().filter(|b| *b == b'\n').count() < 100_000
}

fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control)
}

fn digest(path: &Path, data: &str) -> String {
    let mut hash = Sha256::new();
    match remote::uri(path) {
        Some(address) => hash.update(address),
        None => hash.update(path.as_os_str().as_encoded_bytes()),
    }
    hash.update([0]);
    hash.update(data.as_bytes());
    format!("{:x}", hash.finalize())
}

// Reject symlinks (including dangling ones), devices, hard links and
// reparse points before opening anything. Never treat access errors as absence.
fn regular(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    ensure!(meta.is_file(), "Expected a regular file");
    #[cfg(unix)]
    ensure!(
        std::os::unix::fs::MetadataExt::nlink(&meta) == 1,
        "Linked files are excluded"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Linked files are excluded"
        );
        ensure!(
            information(path)?.nNumberOfLinks == 1,
            "Linked files are excluded"
        );
    }
    Ok(Some(meta))
}

#[cfg(windows)]
fn information(
    path: &Path,
) -> Result<windows::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
    };
    let file = fs::File::open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns a live handle throughout this synchronous call.
    unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info)?;
    }
    Ok(info)
}

pub(in crate::workbench) fn single_file(path: &Path) -> bool {
    matches!(regular(path), Ok(Some(_)))
}

// Use the same path plus volume/file identity used for workspace trust.
// A missing file may be recreated only inside the directory that was shown.
fn parent_id(path: &Path) -> Result<PathBuf> {
    crate::installed::for_workspace(path.parent().context("Missing parent")?)
}

/// The nearest folder of a file that still exists.
fn standing(path: &Path) -> Result<&Path> {
    let mut folders = path.ancestors().skip(1);
    folders
        .find(|folder| !found::is_gone(folder))
        .context("Missing parent")
}

/// The same for a file of another computer. That one knows about its links.
fn read_there(path: &Path, limit: usize) -> Result<Option<Disk>> {
    let file = match disk::fetch(path, limit as u64) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    ensure!(file.meta.file, "Expected a regular file");
    let stamp = Stamp::there(&file.meta).context("Unknown file identity")?;
    let bytes = file.bytes.filter(|bytes| bytes.len() <= limit);
    let text = String::from_utf8(bytes.context("File exceeds the history limit")?)?;
    Ok(Some(Disk { text, stamp }))
}

fn read(path: &Path, limit: usize) -> Result<Option<Disk>> {
    if remote::is(path) {
        return read_there(path, limit);
    }
    let Some(meta) = regular(path)? else {
        return Ok(None);
    };
    ensure!(meta.len() <= limit as u64, "File exceeds the history limit");
    let stamp = Stamp::new(&meta).context("Unknown file identity")?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let file = options.open(path)?;
    ensure!(Stamp::new(&file.metadata()?) == Some(stamp), "File changed");
    let mut text = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() <= limit && Stamp::read(path) == Some(stamp),
        "File changed while reading"
    );
    Ok(Some(Disk { text, stamp }))
}

impl Store {
    /// All windows share the entries. The folders of this one decide what
    /// the names in an address mean.
    pub(super) fn new(project: &Project) -> Result<Self> {
        let first = project.main().map(|folder| &*folder.path);
        let dir = crate::installed::shared(first)?.join("local-history");
        let dir = workspace::normalize(dir);
        ensure!(dir.is_absolute(), "Local history requires a data directory");
        Ok(Self {
            dir,
            project: project.clone(),
            limits: Limits::default(),
        })
    }

    // Former paths can be below a moved directory that no longer exists.
    // Check their names without following them.
    fn validate_name(&self, path: &Path) -> Result<()> {
        ensure!(
            is_plain(path) && !path.starts_with(&self.dir),
            "File excluded from local history"
        );
        let Some(folder) = self.project.folder(path) else {
            // Nobody chose a folder around it, so every name counts.
            ensure!(allowed(&names(path)), "File excluded from local history");
            return Ok(());
        };
        let root = &folder.path;
        let inside = path.strip_prefix(root)?;
        ensure!(
            allowed(inside) && !is_made(inside) && !self.project.is_root(path),
            "File excluded from local history"
        );
        ensure!(
            (names(root).file_name()).is_none_or(|name| allowed(Path::new(name)))
                && !root.iter().any(|s| matches!(
                    s.to_string_lossy().to_lowercase().as_str(),
                    ".ssh"
                        | ".aws"
                        | ".gnupg"
                        | ".kube"
                        | ".git"
                        | ".azure"
                        | ".config"
                        | "secrets"
                )),
            "Credential folders are excluded"
        );
        Ok(())
    }

    fn validate(&self, path: &Path) -> Result<()> {
        self.validate_name(path)?;
        if remote::is(path) {
            return Ok(());
        }
        let parent = path.parent().context("Missing parent")?;
        ensure!(
            workspace::canonicalize(parent)? == parent && parent.is_dir(),
            "File directory changed"
        );
        Ok(())
    }

    /// Whether this window may show an entry. Another one can have a folder
    /// that explains a name, a way to the computer of the file, or the
    /// extension that provides it.
    fn knows(&self, entry: &Entry) -> bool {
        let is_near = match remote::authority(&entry.path) {
            Some(place) => Some(place) == self.project.authority(),
            None => remote::provided::scheme(&entry.path).is_none_or(|scheme| {
                let mut folders = self.project.folders.iter();
                folders.any(|folder| remote::provided::scheme(&folder.path) == Some(scheme))
            }),
        };
        is_near
            && entry
                .locations()
                .all(|path| self.validate_name(path).is_ok())
    }

    /// The entries of all files, newest first.
    pub(super) fn list(&self) -> Result<Vec<Entry>> {
        let mut rows = self.all()?;
        rows.retain(|row| self.knows(row));
        Ok(rows)
    }

    pub(super) fn record(&self, path: &Path, versions: &[(Event, &str)]) -> Result<()> {
        let versions = versions.iter().map(|&(event, text)| Version {
            event,
            name: None,
            text,
        });
        self.add(path, &versions.collect::<Vec<_>>()).map(|_| ())
    }

    /// False when this file or text is never kept.
    pub(super) fn add(&self, path: &Path, versions: &[Version]) -> Result<bool> {
        // A deleted file can have lost its folder, too.
        let place = match versions.iter().all(|v| v.event == Event::Deleted) {
            true => self.validate_place(path).map(|_| ()),
            false => self.validate(path),
        };
        if place.is_err() || versions.iter().any(|v| !eligible(v.text)) {
            return Ok(false);
        }
        ensure!(
            versions.iter().filter_map(|v| v.name).all(named),
            "This name is too long or has control characters."
        );
        if !remote::is(path) {
            regular(path)?;
        }
        let turn = self.turn()?;
        let mut shelf = self.shelf(path, &turn)?;
        let identity = found::identity(path);
        for &Version {
            event,
            name,
            text: data,
        } in versions
        {
            let digest = digest(path, data);
            let rows = &shelf.rows;
            let last = rows.iter().position(|r| r.path == path);
            let duplicate = last.map(|ix| &rows[ix]).filter(|r| r.digest == digest);
            if let Some(entry) = duplicate {
                ensure!(entry.matches(data), "Corrupted local history entry");
            }
            let is_same = duplicate.is_some();
            let blob = duplicate.map_or(digest.as_str(), Entry::blob).to_owned();
            shelf.put(&blob, data)?;
            let rows = &mut shelf.rows;
            // Even a consecutive duplicate may be the only backup of the
            // file we are about to replace. Verify or repair its blob first.
            if let Some(ix) = last.filter(|_| is_same && event.plain()) {
                rows[ix].file.clone_from(&identity);
                rows[ix].deleted = event == Event::Deleted;
                continue;
            }
            let time = jiff::Timestamp::now().as_millisecond();
            if let Some(ix) = last
                && self.limits.merge > 0
                && event.merges()
                && rows[ix].event == event
                && rows[ix].name.as_deref() == name
                && time.saturating_sub(rows[ix].time) <= self.limits.merge
            {
                rows.remove(ix);
            }
            rows.insert(
                0,
                Entry {
                    path: path.to_owned(),
                    time,
                    event,
                    name: name.map(str::to_owned),
                    note: None,
                    digest,
                    moved: None,
                    file: identity.clone(),
                    deleted: false,
                },
            );
        }
        let mut count = 0;
        shelf.rows.retain(|r| {
            count += usize::from(r.path == path);
            r.path != path || count <= self.limits.file
        });
        shelf.save()?;
        Ok(true)
    }

    /// The entries of one file, newest first.
    pub(in crate::workbench) fn entries(&self, path: &Path) -> Result<Vec<Entry>> {
        let mut rows = self.beside(path)?;
        rows.retain(|r| r.path == path && self.knows(r));
        rows.sort_by_key(|r| std::cmp::Reverse(r.time));
        rows.truncate(self.limits.file);
        Ok(rows)
    }

    pub(super) fn rename(&self, entry: &Entry, name: &str) -> Result<Entry> {
        ensure!(
            named(name),
            "This name is too long or has control characters."
        );
        let turn = self.turn()?;
        let mut shelf = self.shelf(&entry.path, &turn)?;
        let row = (shelf.rows)
            .iter_mut()
            .find(|r| r.same(entry))
            .context("History entry expired. Choose another.")?;
        row.name = Some(name.to_owned());
        let renamed = row.clone();
        shelf.save()?;
        Ok(renamed)
    }

    /// Delete entries that the user confirmed. Others stay as they are.
    pub(super) fn delete(&self, entries: &[Entry]) -> Result<usize> {
        let mut known = vec![];
        for entry in entries {
            if self.beside(&entry.path)?.iter().any(|row| row.same(entry)) {
                known.push(entry.clone());
            }
        }
        self.change(&known, vec![])?;
        Ok(known.len())
    }

    /// The text of an entry. Its file and folder may be gone.
    pub(in crate::workbench) fn contents(&self, entry: &Entry) -> Result<String> {
        let is_there = || {
            self.beside(&entry.path)
                .map(|rows| rows.iter().any(|row| row.same(entry)))
        };
        ensure!(
            self.knows(entry) && is_there()?,
            "History entry expired. Choose another."
        );
        self.snapshot(entry)
    }

    pub(super) fn before_delete(&self, path: &Path, expected: Stamp) -> Option<String> {
        self.validate(path).ok()?;
        let old = read(path, MAX_BYTES).ok()??;
        (old.stamp == expected && eligible(&old.text)).then_some(old.text)
    }

    /// How an entry was stored and where its file was before.
    pub(super) fn format(&self, entry: &Entry, saved: &str) -> String {
        let encoding = if saved.starts_with('\u{feff}') {
            "UTF-8 BOM"
        } else {
            "UTF-8"
        };
        let eol = if !saved.contains('\n') {
            ""
        } else if !saved.contains("\r\n") {
            " · LF"
        } else if saved.matches('\n').count() == saved.matches("\r\n").count() {
            " · CRLF"
        } else {
            " · Mixed line endings"
        };
        format!(
            "{encoding}{eol} · {} bytes{}",
            saved.len(),
            entry.former_label(&self.project)
        )
    }

    /// The text of a file as it is on disk, if there is one.
    pub(super) fn current(&self, path: &Path) -> Result<Option<String>> {
        if !remote::is(path) && !path.exists() {
            return Ok(None);
        }
        self.validate(path)?;
        Ok(read(path, MAX_BYTES)?.map(|file| file.text))
    }

    /// The private file with the text of an entry.
    pub(super) fn location(&self, entry: &Entry) -> Result<PathBuf> {
        self.contents(entry)?;
        Ok(self.file(entry))
    }

    /// The folder of a file can be gone with it. What is left of the way to
    /// it must be in the same folder of the workspace, and no link.
    fn validate_place(&self, path: &Path) -> Result<PathBuf> {
        self.validate_name(path)?;
        if remote::is(path) {
            return Ok(path.parent().context("Missing parent")?.to_owned());
        }
        let folder = standing(path)?;
        let root = self.project.folder(path);
        ensure!(
            root.is_none_or(|root| folder.starts_with(&root.path))
                && folder.is_dir()
                && workspace::canonicalize(folder)? == folder,
            "File directory changed"
        );
        Ok(folder.to_owned())
    }

    fn snapshot(&self, entry: &Entry) -> Result<String> {
        let saved = read(&self.file(entry), MAX_BYTES)?
            .context("Missing history entry")?
            .text;
        ensure!(
            eligible(&saved) && entry.matches(&saved),
            "Corrupted local history entry"
        );
        Ok(saved)
    }

    #[cfg(test)]
    fn contains(&self, review: &Review) -> bool {
        self.dir == review.dir
            && self
                .list()
                .is_ok_and(|entries| entries.iter().any(|row| row.same(&review.entry)))
    }

    pub(super) fn review(&self, entry: Entry) -> Result<(Review, String, String)> {
        let folder = self.validate_place(&entry.path)?;
        let saved = self.contents(&entry)?;
        let folder_id = match remote::is(&folder) {
            true => PathBuf::new(),
            false => crate::installed::for_workspace(&folder)?,
        };
        let current = read(&entry.path, MAX_BYTES)?;
        let before = current.as_ref().map(|d| d.text.clone()).unwrap_or_default();
        ensure!(eligible(&before), "Cannot compare this file");
        Ok((
            Review {
                unchanged: current.is_some() && saved == before,
                folder,
                folder_id,
                entry,
                dir: self.dir.clone(),
                current,
            },
            before,
            saved,
        ))
    }

    /// Restore a file of another computer. That one refuses a file that is new
    /// or not the one that the user has seen.
    pub(super) async fn restore_there(&self, review: &Review) -> Result<document::FileContents> {
        ensure!(self.dir == review.dir, "Workspace changed. Review again.");
        let path = &review.entry.path;
        self.validate_name(path)?;
        let saved = self.contents(&review.entry)?;
        let bytes = saved.as_bytes();
        let meta = if let Some(current) = &review.current {
            self.record(path, &[(Event::BeforeRestore, &current.text)])?;
            let (stamp, before) = (Some(current.stamp), current.text.as_bytes());
            let written = disk::there::save(path, bytes, stamp, before, Default::default()).await;
            written.map_err(|error| match error.is::<document::Conflict>() {
                true => anyhow::anyhow!("File changed since review. Compare again."),
                false => error,
            })?
        } else {
            disk::there::create(path, Some(bytes)).await?;
            disk::look(path).await?
        };
        Ok(document::FileContents::from_disk(
            saved,
            document::Encoding::Utf8,
            Stamp::there(&meta),
        ))
    }

    pub(super) fn restore(&self, review: &Review) -> Result<document::FileContents> {
        remote::here(&review.entry.path, "Restoring in this way")?;
        ensure!(self.dir == review.dir, "Workspace changed. Review again.");
        let path = &review.entry.path;
        ensure!(
            self.validate_place(path)? == review.folder
                && crate::installed::for_workspace(&review.folder)? == review.folder_id,
            "File directory changed. Review again."
        );
        let saved = self.contents(&review.entry)?;
        ensure!(
            read(path, MAX_BYTES)? == review.current,
            "File changed since review. Compare again."
        );
        fs::create_dir_all(path.parent().context("Missing parent")?)?;
        self.validate(path)?;
        let folder_id = parent_id(path)?;
        let mut output = NamedTempFile::new_in(path.parent().unwrap())?;
        output.write_all(saved.as_bytes())?;
        output.as_file().sync_all()?;
        if let Some(current) = &review.current {
            let meta = regular(path)?.context("File disappeared. Review again.")?;
            ensure!(!meta.permissions().readonly(), "The file is read-only");
            output.as_file().set_permissions(meta.permissions())?;
            self.record(path, &[(Event::BeforeRestore, &current.text)])?;
        }
        self.validate(path)?;
        ensure!(
            parent_id(path)? == folder_id && read(path, MAX_BYTES)? == review.current,
            "File changed since review. Compare again."
        );
        let stamp = Stamp::new(&output.as_file().metadata()?);
        if review.exists() {
            document::replace(output, path)?;
        } else {
            crate::long_path::persist_new(output, path)?;
        }
        Ok(document::FileContents::from_disk(
            saved,
            document::Encoding::Utf8,
            stamp,
        ))
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod there_tests;
