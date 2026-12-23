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
    collections::HashMap,
    fs,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
mod moves;
pub(in crate::workbench) use moves::Moves;

const MAX_BYTES: usize = 256 * 1024;
const PER_FILE: usize = 16;
const MAX_ENTRIES: usize = 128;
const MAX_INDEX: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) enum Event {
    BeforeSave,
    Saved,
    Replaced,
    Deleted,
    BeforeRestore,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workbench) struct Entry {
    pub(in crate::workbench) path: PathBuf,
    pub(super) time: i64,
    pub(super) event: Event,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved: Option<moves::Origin>,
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
    parent_id: PathBuf,
    current: Option<Disk>,
    pub(in crate::workbench) unchanged: bool,
    pub(in crate::workbench) format: String,
}

impl Review {
    pub(super) fn current_size(&self) -> usize {
        self.current.as_ref().map_or(0, |file| file.text.len())
    }

    pub(in crate::workbench) fn exists(&self) -> bool {
        self.current.is_some()
    }
}

pub(super) struct Store {
    project: Project,
    dir: PathBuf,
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
        ensure!(info.nNumberOfLinks == 1, "Linked files are excluded");
    }
    Ok(Some(meta))
}

pub(in crate::workbench) fn single_file(path: &Path) -> bool {
    matches!(regular(path), Ok(Some(_)))
}

// Use the same path plus volume/file identity used for workspace trust.
// A missing file may be recreated only inside the directory that was shown.
fn parent_id(path: &Path) -> Result<PathBuf> {
    crate::installed::for_workspace(path.parent().context("Missing parent")?)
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
        let mut removed = std::collections::HashSet::new();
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
        if self.validate(path).is_err() || versions.iter().any(|(_, text)| !eligible(text)) {
            return Ok(());
        }
        regular(path)?;
        self.prepare(true)?;
        let previous = self.list()?;
        let mut rows = previous.clone();
        let mut pending = Vec::new();
        for &(event, data) in versions {
            let digest = digest(path, data);
            let duplicate = rows
                .iter()
                .find(|r| r.path == path)
                .filter(|r| r.digest == digest);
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
                temp.persist_noclobber(&file)?;
                // Until the index is published, roll back any new snapshots
                // on error. A repaired blob is already owned by the old index.
                if !previous.iter().any(|entry| entry.blob() == blob) {
                    pending.push(tempfile::TempPath::try_from_path(file)?);
                }
            }
            // Even a consecutive duplicate may be the only backup of the
            // file we are about to replace. Verify or repair its blob first.
            if duplicate.is_some() {
                continue;
            }
            rows.insert(
                0,
                Entry {
                    path: path.to_owned(),
                    time: jiff::Timestamp::now().as_millisecond(),
                    event,
                    digest,
                    moved: None,
                },
            );
        }
        if previous == rows {
            return Ok(());
        }
        let mut counts = HashMap::new();
        rows.retain(|r| {
            let count = counts.entry(r.path.clone()).or_insert(0usize);
            *count += 1;
            *count <= PER_FILE
        });
        rows.truncate(MAX_ENTRIES);
        self.write_index(&rows)?;
        for mut blob in pending {
            blob.disable_cleanup(true);
        }
        for old in previous {
            if !rows.iter().any(|r| r.blob() == old.blob()) {
                let file = self.dir.join(old.blob());
                if regular(&file)?.is_some() {
                    fs::remove_file(file)?;
                }
            }
        }
        Ok(())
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

    fn selected(&self, entry: &Entry) -> Result<String> {
        self.validate(&entry.path)?;
        ensure!(
            self.list()?.contains(entry),
            "History entry expired. Choose another."
        );
        self.snapshot(entry)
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

    pub(super) fn contains(&self, review: &Review) -> bool {
        self.dir == review.dir
            && self
                .list()
                .is_ok_and(|entries| entries.contains(&review.entry))
    }

    pub(super) fn review(&self, entry: Entry) -> Result<(Review, String, String)> {
        let saved = self.selected(&entry)?;
        let parent_id = parent_id(&entry.path)?;
        let current = read(&entry.path, MAX_BYTES)?;
        let before = current.as_ref().map(|d| d.text.clone()).unwrap_or_default();
        ensure!(eligible(&before), "Cannot compare this file");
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
        Ok((
            Review {
                unchanged: current.is_some() && saved == before,
                format: format!(
                    "{encoding}{eol} · {} bytes{}",
                    saved.len(),
                    entry.former_label(&self.project)
                ),
                parent_id,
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
            parent_id(path)? == review.parent_id,
            "File directory changed. Review again."
        );
        let saved = self.selected(&review.entry)?;
        ensure!(
            read(path, MAX_BYTES)? == review.current,
            "File changed since review. Compare again."
        );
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
            parent_id(path)? == review.parent_id && read(path, MAX_BYTES)? == review.current,
            "File changed since review. Compare again."
        );
        let stamp = Stamp::new(&output.as_file().metadata()?);
        if review.exists() {
            document::replace(output, path)?;
        } else {
            output.persist_noclobber(path)?;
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
