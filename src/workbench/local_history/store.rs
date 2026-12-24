//! Local history holds only bounded UTF-8 snapshots. The private index maps
//! immutable blobs to a path. Never use an index value as a storage filename
//! or as a restore destination without validating it.
use crate::{
    document::{self, Stamp},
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
pub(in crate::workbench) use found::Found;
pub(in crate::workbench) use moves::Moves;

/// What a comparison can show. The setting for the size is smaller.
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 2000;
const MAX_INDEX: usize = 8 * 1024 * 1024;
const MAX_NAME: usize = 1000;

/// How much is kept, from the settings for one file.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    pub file: usize,
    pub total: usize,
    /// Entries of one kind that are this close together become one.
    pub merge: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file: MAX_ENTRIES,
            total: MAX_ENTRIES,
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

pub(super) fn excluded(root: &Path, path: &Path, rules: &serde_json::Value) -> bool {
    let Some(rules) = rules.as_object() else {
        return false;
    };
    let mut builder = ignore::gitignore::GitignoreBuilder::new(root);
    builder.allow_unclosed_class(false);
    for (pattern, enabled) in rules {
        if enabled != true {
            continue;
        }
        let glob = if pattern.starts_with(['!', '#']) {
            format!("\\{pattern}")
        } else {
            pattern.trim_start_matches("./").to_owned()
        };
        if builder.add_line(None, &glob).is_err() {
            return true;
        }
    }
    match builder.build() {
        Ok(matcher) => matcher.matched_path_or_any_parents(path, false).is_ignore(),
        Err(_) => true,
    }
}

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
                && !matches!(part.as_str(), "node_modules" | "target" | "shadow")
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

fn eligible(text: &str) -> bool {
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
    hash.update(path.as_os_str().as_encoded_bytes());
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

fn read(path: &Path, limit: usize) -> Result<Option<Disk>> {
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
    pub(super) fn new(project: &Project) -> Result<Self> {
        let dir = workspace::normalize(project.profile()?.with_extension("history"));
        ensure!(
            dir.is_absolute()
                && !project
                    .folders
                    .iter()
                    .any(|f| dir.starts_with(&f.path) || f.path.starts_with(&dir)),
            "Local history requires application storage outside this workspace"
        );
        Ok(Self {
            dir,
            project: project.clone(),
            limits: Limits::default(),
        })
    }

    fn prepare(&self, create: bool) -> Result<bool> {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        for dir in self.dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
            match fs::symlink_metadata(dir) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    if !create {
                        return Ok(false);
                    }
                    builder.create(dir)?;
                }
                result => ensure!(result?.is_dir(), "Unsafe local history directory"),
            }
        }
        ensure!(
            workspace::canonicalize(&self.dir)? == self.dir,
            "Unsafe local history directory"
        );
        #[cfg(unix)]
        ensure!(
            std::os::unix::fs::MetadataExt::mode(&self.dir.metadata()?) & 0o077 == 0,
            "Local history directory must be private"
        );
        Ok(true)
    }

    // Former paths can be below a moved directory that no longer exists.
    // Check their names and workspace membership without following them.
    fn validate_name(&self, path: &Path) -> Result<()> {
        let root = &self.project.folder(path).context("Outside workspace")?.path;
        ensure!(
            allowed(path.strip_prefix(root)?) && !self.project.is_root(path),
            "File excluded from local history"
        );
        ensure!(
            root.file_name().is_none_or(|name| allowed(Path::new(name)))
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
        let parent = path.parent().context("Missing parent")?;
        ensure!(
            workspace::canonicalize(parent)? == parent && parent.is_dir(),
            "File directory changed"
        );
        Ok(())
    }

    pub(super) fn list(&self) -> Result<Vec<Entry>> {
        if !self.prepare(false)? {
            return Ok(vec![]);
        }
        let Some(data) = read(&self.dir.join("entries.json"), MAX_INDEX)? else {
            return Ok(vec![]);
        };
        let rows: Vec<Entry> = serde_json::from_str(&data.text)?;
        ensure!(
            rows.len() <= MAX_ENTRIES && rows.iter().all(|row| row.valid_in(self)),
            "Invalid local history index"
        );
        Ok(rows)
    }

    pub(super) fn clear(&self, reviewed: &Self, versions: &[Entry]) -> Result<()> {
        ensure!(
            self.dir == reviewed.dir && !versions.is_empty() && self.list()? == versions,
            "Local history changed. Review the entries again."
        );
        // Only clear files referenced by the confirmed, validated index. A
        // version can occur more than once and share the same immutable blob.
        let mut removed = HashSet::new();
        for entry in versions {
            if removed.insert(entry.blob()) {
                let blob = self.dir.join(entry.blob());
                if regular(&blob)?.is_some() {
                    fs::remove_file(blob)?;
                }
            }
        }
        fs::remove_file(self.dir.join("entries.json"))?;
        Ok(())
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
        if self.validate(path).is_err() || versions.iter().any(|v| !eligible(v.text)) {
            return Ok(false);
        }
        ensure!(
            versions.iter().filter_map(|v| v.name).all(named),
            "This name is too long or has control characters."
        );
        regular(path)?;
        self.prepare(true)?;
        let previous = self.list()?;
        let mut rows = previous.clone();
        let mut pending = Vec::new();
        let identity = found::identity(path);
        for &Version {
            event,
            name,
            text: data,
        } in versions
        {
            let digest = digest(path, data);
            let last = rows.iter().position(|r| r.path == path);
            let duplicate = last.map(|ix| &rows[ix]).filter(|r| r.digest == digest);
            if let Some(entry) = duplicate {
                ensure!(entry.matches(data), "Corrupted local history entry");
            }
            let blob = duplicate.map_or(digest.as_str(), Entry::blob);
            let file = self.dir.join(blob);
            if let Some(old) = read(&file, MAX_BYTES)? {
                ensure!(old.text == data, "Corrupted local history");
            } else {
                let mut temp = NamedTempFile::new_in(&self.dir)?;
                temp.write_all(data.as_bytes())?;
                crate::long_path::persist_new(temp, &file)?;
                // Until the index is published, roll back any new snapshots
                // on error. A repaired blob is already owned by the old index.
                if !previous.iter().any(|entry| entry.blob() == blob) {
                    pending.push(tempfile::TempPath::try_from_path(file)?);
                }
            }
            // Even a consecutive duplicate may be the only backup of the
            // file we are about to replace. Verify or repair its blob first.
            if let Some(ix) = last.filter(|_| duplicate.is_some() && event.plain()) {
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
        if previous == rows {
            return Ok(true);
        }
        let mut count = 0;
        rows.retain(|r| {
            count += usize::from(r.path == path);
            r.path != path || count <= self.limits.file
        });
        rows.truncate(self.limits.total);
        // A text of this call can be merged or dropped again right away.
        let kept = rows.iter().map(Entry::blob).collect::<HashSet<_>>();
        self.write_index(&rows)?;
        for mut blob in pending {
            let used = blob.file_name().and_then(|name| name.to_str());
            if used.is_some_and(|name| kept.contains(name)) {
                blob.disable_cleanup(true);
            }
        }
        self.sweep(&previous, &rows)?;
        Ok(true)
    }

    /// Remove the texts that no entry uses any more.
    fn sweep(&self, previous: &[Entry], rows: &[Entry]) -> Result<()> {
        let mut seen = rows.iter().map(Entry::blob).collect::<HashSet<_>>();
        for old in previous {
            if seen.insert(old.blob()) {
                let file = self.dir.join(old.blob());
                if regular(&file)?.is_some() {
                    fs::remove_file(file)?;
                }
            }
        }
        Ok(())
    }

    /// The entries of one file, newest first.
    pub(in crate::workbench) fn entries(&self, path: &Path) -> Result<Vec<Entry>> {
        let mut rows = self.list()?;
        rows.retain(|r| r.path == path);
        rows.sort_by_key(|r| std::cmp::Reverse(r.time));
        rows.truncate(self.limits.file);
        Ok(rows)
    }

    pub(super) fn rename(&self, entry: &Entry, name: &str) -> Result<Entry> {
        ensure!(
            named(name),
            "This name is too long or has control characters."
        );
        let mut rows = self.list()?;
        let row = rows
            .iter_mut()
            .find(|r| r.same(entry))
            .context("History entry expired. Choose another.")?;
        row.name = Some(name.to_owned());
        let renamed = row.clone();
        self.write_index(&rows)?;
        Ok(renamed)
    }

    /// Delete entries that the user confirmed. Others stay as they are.
    pub(super) fn delete(&self, entries: &[Entry]) -> Result<usize> {
        let previous = self.list()?;
        let mut rows = previous.clone();
        rows.retain(|row| !entries.iter().any(|entry| entry.same(row)));
        let count = previous.len() - rows.len();
        if count == 0 {
            return Ok(0);
        }
        if rows.is_empty() {
            fs::remove_file(self.dir.join("entries.json"))?;
        } else {
            self.write_index(&rows)?;
        }
        self.sweep(&previous, &rows)?;
        Ok(count)
    }

    /// The text of an entry. Its file and folder may be gone.
    pub(in crate::workbench) fn contents(&self, entry: &Entry) -> Result<String> {
        self.validate_name(&entry.path)?;
        ensure!(
            self.list()?.iter().any(|row| row.same(entry)),
            "History entry expired. Choose another."
        );
        self.snapshot(entry)
    }

    fn write_index(&self, rows: &[Entry]) -> Result<()> {
        let data = serde_json::to_vec(rows)?;
        ensure!(data.len() <= MAX_INDEX, "Local history index is full");
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(&data)?;
        document::replace(file, &self.dir.join("entries.json"))?;
        Ok(())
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

    /// The text of a file as it is on disk.
    pub(super) fn current(&self, path: &Path) -> Result<String> {
        self.validate(path)?;
        let file = read(path, MAX_BYTES)?.context("The file does not exist.")?;
        Ok(file.text)
    }

    /// The private file with the text of an entry.
    pub(super) fn location(&self, entry: &Entry) -> Result<PathBuf> {
        self.contents(entry)?;
        Ok(self.dir.join(entry.blob()))
    }

    pub(super) fn belongs_to(&self, other: &Self) -> bool {
        self.dir == other.dir
    }

    /// The folder of a file can be gone with it. What is left of the way to
    /// it must be in the workspace, and no link.
    fn validate_place(&self, path: &Path) -> Result<PathBuf> {
        self.validate_name(path)?;
        let folder = standing(path)?;
        let root = &self.project.folder(path).context("Outside workspace")?.path;
        ensure!(
            folder.starts_with(root)
                && folder.is_dir()
                && workspace::canonicalize(folder)? == folder,
            "File directory changed"
        );
        Ok(folder.to_owned())
    }

    fn snapshot(&self, entry: &Entry) -> Result<String> {
        let saved = read(&self.dir.join(entry.blob()), MAX_BYTES)?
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
        let folder_id = crate::installed::for_workspace(&folder)?;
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

    pub(super) fn restore(&self, review: &Review) -> Result<document::FileContents> {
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
