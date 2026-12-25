//! Read snapshots from Git porcelain v2. Index operations always name one literal path.
pub(super) mod apart;
mod blame;
pub(super) mod create;
pub(in crate::workbench) mod discovery;
pub(in crate::workbench) mod facts;
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) mod fixture;
pub(super) mod foresee;
pub(super) mod furnish;
pub(in crate::workbench) mod graph;
pub(super) mod journal;
mod migrating;
pub(super) mod partial;
mod process;
pub(super) mod program;
pub(super) mod progress;
pub(super) mod refs;
pub(super) mod remotes;
pub(super) mod renames;
pub(super) mod status;
pub(in crate::workbench) mod submodules;
mod timeline;
pub(super) mod tool;
pub(super) mod tracking;
pub(in crate::workbench) mod versions;
pub(super) mod worktrees;
use super::ground::{self, Child, Command, Stdio, Temp, ahead, files};
use crate::{
    document::{self, Encoding, Stamp, TextEncoding},
    remote,
    workbench::media::{compare, viewer::Source},
};
use anyhow::{Context, Result, bail, ensure};
pub(in crate::workbench) use blame::Blame;
pub(in crate::workbench) use foresee::Move;
pub(in crate::workbench) use status::{Reading, ignored, ignores};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use submodules::Submodule;
pub(in crate::workbench) use timeline::Revision;

const LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Repository {
    pub branch: String,
    head: String,
    detached: bool,
    pub changes: Vec<Change>,
    /// The list only says what Git will say soon.
    pub foreseen: bool,
    /// There are more changes than this.
    pub limited: Option<usize>,
    /// How Git was asked for all this.
    pub reading: Reading,
    pub progress: progress::Progress,
    pub tracking: tracking::Tracking,
    renames: std::collections::BTreeMap<PathBuf, Arc<renames::Rename>>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    /// The file of the last commit, if it has another name now.
    pub from: Option<PathBuf>,
    pub status: String,
    pub staged: bool,
    pub conflict: bool,
    repo: Arc<Path>,
    head: Option<Blob>,
    index: Option<Blob>,
    submodule: Option<Submodule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Blob {
    mode: String,
    oid: String,
}

fn git_process(root: &Path) -> Command {
    process(root, true)
}

fn process(root: &Path, literal_paths: bool) -> Command {
    let mut git = Command::new();
    // An inherited GIT_DIR, GIT_INDEX_FILE or pathspec setting could redirect
    // a mutation into a different checkout than the one the user selected.
    let set = crate::shell_env::vars().map(|(name, _)| name.to_owned());
    for name in std::env::vars_os().map(|(name, _)| name).chain(set) {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            git.env_remove(name);
        }
    }
    git.current_dir(root)
        .env("LC_ALL", "C")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "submodule.recurse=false",
        ]);
    if literal_paths {
        git.arg("--literal-pathspecs");
    }
    only_for_tests(&mut git, root);
    git
}

/// In tests, a folder beside a file with this name belongs to somebody else.
/// The file is the configuration of the person then.
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) const FOREIGN: &str = "foreign.gitconfig";

/// Tests never see the configuration of the person who runs them.
fn only_for_tests(git: &mut Command, root: &Path) {
    if cfg!(test)
        || (cfg!(feature = "smoke")
            && std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--smoke-test")))
    {
        git.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("XDG_CONFIG_HOME", "/dev/null");
        #[cfg(any(test, feature = "smoke"))]
        if let config = root.with_file_name(FOREIGN)
            && files::is_file(&config)
        {
            git.env("GIT_CONFIG_GLOBAL", config)
                .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1");
        }
    }
    let _ = root;
}

// Reading status and updating the index must never run repository hooks.
fn git(root: &Path) -> Command {
    let mut cmd = git_process(root);
    cmd.args(["-c", "core.hooksPath=/dev/null"]);
    cmd
}

// Bound output while the child is running, including for compressed blobs.
fn output(git: &mut Command, limit: usize) -> Result<Vec<u8>> {
    let mut child = git
        .most(limit)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Could not start Git")?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut data);
    if read.is_err() || data.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    ensure!(data.len() <= limit, "Git output exceeds the size limit");
    ensure!(status.success(), "Git exited with {status}");
    Ok(data)
}

/// The question about the filters, the answer, and their names in it.
fn configured_filters(root: &Path) -> Result<(Command, Vec<u8>, BTreeSet<String>)> {
    let mut list = git(root);
    list.args(["config", "--null", "--name-only", "--list"]);
    let names = output(&mut list, 128 * 1024)?;
    let mut filters = BTreeSet::new();
    for key in names.split(|&b| b == 0) {
        if let Some(key) = key.strip_prefix(b"filter.")
            && let Some(name) = key
                .strip_suffix(b".process")
                .or_else(|| key.strip_suffix(b".clean"))
        {
            // Git's -c switch takes a key=value pair. An embedded equals sign
            // would override a different key and leave the real driver enabled.
            ensure!(!name.contains(&b'='), "Unsupported Git filter name");
            filters.insert(std::str::from_utf8(name)?.to_owned());
        }
    }
    Ok((list, names, filters))
}

// Git can invoke an arbitrary configured clean/process filter even for status.
// Never run such helpers during a refresh, and refuse to stage filtered files.
fn local_git(root: &Path) -> Result<Command> {
    local_git_without(root, BTreeSet::new())
}

/// The same without the filters of submodules, too.
fn local_git_without(root: &Path, more: BTreeSet<String>) -> Result<Command> {
    let (list, names, mut filters) = configured_filters(root)?;
    submodules::keep_filters(root, &filters);
    filters.extend(more);
    let mut cmd = git(root);
    for name in filters {
        for setting in ["clean=", "process=", "required=false"] {
            cmd.arg("-c").arg(format!("filter.{name}.{setting}"));
        }
    }
    // Another filter since the last time would run otherwise.
    cmd.only_after(&list, &names);
    Ok(cmd)
}

fn file_path(bytes: &[u8]) -> Result<&Path> {
    #[cfg(unix)]
    let path = Path::new(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes));
    #[cfg(not(unix))]
    let path = Path::new(std::str::from_utf8(bytes)?);
    ensure!(
        !path.as_os_str().is_empty()
            && path.components().all(|c| {
                matches!(c, Component::Normal(part) if !part.eq_ignore_ascii_case(".git"))
            }),
        "Unsafe Git path"
    );
    Ok(path)
}

/// A path that Git tells. On Linux it can have names that would lead to
/// another place on Windows.
fn told(bytes: &[u8]) -> Result<&Path> {
    let is_other = cfg!(windows) && bytes.contains(&b'\\');
    ensure!(!is_other, "Unsafe Git path");
    file_path(bytes)
}

/// Whether some files of a repository can't have a path here at all. Lists
/// leave them out then.
fn lacks_names(repo: &Path) -> bool {
    cfg!(windows) && remote::is(repo)
}

fn blob(mode: &[u8], oid: &[u8]) -> Result<Option<Blob>> {
    if mode == b"000000" {
        return Ok(None);
    }
    ensure!(
        mode.len() == 6
            && mode.iter().all(u8::is_ascii_digit)
            && matches!(oid.len(), 40 | 64)
            && oid.iter().all(u8::is_ascii_hexdigit),
        "Unexpected Git object identifier"
    );
    Ok(Some(Blob {
        mode: std::str::from_utf8(mode)?.into(),
        oid: std::str::from_utf8(oid)?.into(),
    }))
}

impl Repository {
    /// The branch as Git names it, or the commit without one.
    pub fn checked_out(&self) -> Option<String> {
        if self.branch.is_empty() {
            None
        } else if self.detached {
            Some(self.head.clone())
        } else {
            Some(format!("refs/heads/{}", self.branch))
        }
    }

    // Never reuse discover()'s parent checkout fallback here. The Git API
    // must not reveal paths outside an explicitly trusted workspace root.
    pub(super) fn extension_snapshot(root: &Path, reading: Reading) -> Option<serde_json::Value> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let meta = files::symlink_metadata(root.join(".git")).ok()?;
        if (!meta.is_file() && !meta.is_dir()) || files::canonicalize(root).ok()? != root {
            return None;
        }
        let mut repo = Self::status(root, &[Path::new(".")], reading).ok()?;
        repo.tracking.remotes = remotes::shown(root);
        let tracking = &repo.tracking;
        let upstream = tracking.upstream();
        let upstream =
            upstream.map(|(remote, name)| serde_json::json!({"remote": remote, "name": name}));
        let remotes = tracking.remotes.iter().map(|remote| {
            serde_json::json!({"name": remote.name, "fetchUrl": remote.url, "pushUrl": remote.push_url})
        });
        let remotes = remotes.collect::<Vec<_>>();
        let mut stamp = DefaultHasher::new();
        // Extensions also see worktrees, and the commit where a rebase waits.
        let own = Self::blame_directory(root)?;
        for name in ["config", "worktrees", "rebase-merge", "rebase-apply"] {
            let time = files::metadata(own.join(name)).and_then(|meta| meta.modified());
            time.ok().hash(&mut stamp);
        }
        let changes = repo
            .changes
            .iter()
            .filter_map(|change| {
                let path = change.relative().ok()?.to_str()?;
                // Status letters can stay the same when a modified file is
                // edited or staged again. Send an opaque revision, never bytes.
                if change.staged {
                    change.index.as_ref().map(|blob| &blob.oid).hash(&mut stamp);
                } else if let Ok(meta) = files::symlink_metadata(&change.path) {
                    meta.len().hash(&mut stamp);
                    meta.modified().ok().hash(&mut stamp);
                }
                let submodule = change.submodule.as_ref();
                submodule.map(Submodule::text).hash(&mut stamp);
                Some(serde_json::json!({"path":path,"staged":change.staged,"status":change.status}))
            })
            .collect::<Vec<_>>();
        Some(serde_json::json!({
            "root":root.to_str()?,
            "head": (repo.head != "(initial)").then_some(repo.head),
            "branch": (!repo.detached).then_some(repo.branch),
            "upstream": upstream,
            "ahead": tracking.ahead,
            "behind": tracking.behind,
            "remotes": remotes,
            "changes": changes,
            "revision": stamp.finish().to_string(),
        }))
    }

    /// Nothing while a commit is checked out instead of a branch.
    pub fn own_branch(&self) -> Option<&str> {
        (!self.detached && !self.branch.is_empty()).then_some(&self.branch)
    }

    /// The commit that is checked out.
    pub fn head(&self) -> &str {
        if self.has_commits() { &self.head } else { "" }
    }

    pub fn has_commits(&self) -> bool {
        !matches!(self.head.as_str(), "" | "(initial)")
    }

    #[cfg(any(test, feature = "smoke"))]
    pub fn load(root: &Path) -> Self {
        Self::load_as(root, Reading::default())
    }

    pub fn load_as(root: &Path, reading: Reading) -> Self {
        ahead::reading("status", root, || {
            let git = Self::discover(root, reading).unwrap_or_else(|err| Self {
                error: Some(format!("{err:#}")),
                ..Self::default()
            });
            Self { reading, ..git }
        })
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn init_fixture(path: &Path) {
        output(git(path).args(["init", "--template=", "-b", "main"]), 4096).unwrap();
    }

    fn worktree(root: &Path) -> Option<&Path> {
        // Above the name of another computer comes nothing.
        let mut folders = (root.ancestors()).take_while(|dir| !dir.as_os_str().is_empty());
        folders.find(|dir| files::exists(dir.join(".git")))
    }

    // Read one literal stage-zero entry. This also covers an unsaved editor
    // whose on-disk file is clean and therefore absent from porcelain status.
    pub fn gutter_base(root: &Path, path: &Path, fallback: Encoding) -> Result<String> {
        ahead::reading("lines", path, || {
            let repo = Self::worktree(root).context("No Git worktree")?;
            ensure!(
                path.starts_with(root)
                    && files::canonicalize(path)? == path
                    && !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
                "Unsafe Git path"
            );
            let relative = file_path(path.strip_prefix(repo)?.as_os_str().as_encoded_bytes())?;
            let base = Self::index_entry(repo, relative)?.context("Not tracked")?;
            read_blob(repo, Some(&base), fallback)
        })
    }

    fn index_entry(repo: &Path, relative: &Path) -> Result<Option<Blob>> {
        Self::read_index_entry(&mut git(repo), relative)
    }

    fn read_index_entry(cmd: &mut Command, relative: &Path) -> Result<Option<Blob>> {
        let raw = output(
            cmd.args(["ls-files", "--stage", "-z", "--"]).file(relative),
            65536,
        )?;
        if raw.is_empty() {
            return Ok(None);
        }
        let record = raw.strip_suffix(&[0]).context("Not tracked")?;
        let tab = record
            .iter()
            .position(|&b| b == b'\t')
            .context("Missing path")?;
        ensure!(
            file_path(&record[tab + 1..])? == relative,
            "Unexpected Git path"
        );
        let fields: Vec<_> = record[..tab].split(|&b| b == b' ').collect();
        ensure!(fields.len() == 3 && fields[2] == b"0", "Conflicted index");
        blob(fields[0], fields[1])
    }

    fn discover(root: &Path, reading: Reading) -> Result<Self> {
        let root = files::canonicalize(root)?;
        let Some(repo) = Self::worktree(&root) else {
            return Ok(Self::default());
        };
        let relative = root.strip_prefix(repo)?;
        let scope = if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        };
        let mut status = Self::status(repo, &[scope], reading)?;
        status.progress = progress::Progress::load(&root, repo);
        status.tracking.remotes = remotes::shown(repo);
        if repo == root
            && status
                .changes
                .iter()
                .any(|c| c.conflict && matches!(c.status.as_str(), "DD" | "UD" | "DU"))
        {
            // History may be incomplete. Never hide a conflict when attribution fails.
            status.renames = renames::detect(repo, &status).unwrap_or_default();
        }
        Ok(status)
    }

    fn status(repo: &Path, scope: &[&Path], reading: Reading) -> Result<Self> {
        ensure!(
            !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
            "Unsafe Git directory"
        );
        // A nested workspace limits status, but porcelain paths and the index
        // are always relative to the checkout root, including linked worktrees.
        let top = output(git(repo).args(["rev-parse", "--show-toplevel"]), 64 * 1024)?;
        let top = top.strip_suffix(b"\n").context("Missing Git worktree")?;
        let same = if remote::is(repo) {
            let top = ground::named(repo, std::str::from_utf8(top)?);
            top == repo || files::canonicalize(top)? == repo
        } else if cfg!(windows) {
            // Git for Windows prints forward slashes even for native paths.
            Path::new(std::str::from_utf8(top)?) == repo
        } else {
            top == repo.as_os_str().as_encoded_bytes()
        };
        ensure!(same, "Git worktree changed");
        let locked = Self::is_locked(repo);
        let ask = |filters, submodules: Option<&str>| {
            let mut list = local_git_without(repo, filters)?;
            list.args([
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--ahead-behind",
                "--untracked-files=all",
            ]);
            list.args(submodules).args(reading.renames()).arg("--");
            for path in scope {
                list.file(path);
            }
            status::records(&mut list, reading.most).context("Unable to read Git status")
        };
        // Git gives up if it can't read one of the submodules, but the other
        // files still count.
        let mut answer = None;
        if reading.submodules {
            if let Ok(Some(filters)) = submodules::filters(repo) {
                answer = ask(filters, None).ok();
            }
            let commits = || ask(BTreeSet::new(), Some("--ignore-submodules=dirty")).ok();
            answer = answer.or_else(commits);
        }
        let (data, more) = match answer {
            Some(answer) => answer,
            None => ask(BTreeSet::new(), Some("--ignore-submodules=all"))?,
        };
        let mut result = Self::default();
        if more && !locked && !Self::is_locked(repo) {
            result.limited = Some(reading.most);
        }
        let repo: Arc<Path> = repo.into();
        let mut head_oid = String::new();
        let mut entries = data.split(|&b| b == 0).filter(|e| !e.is_empty());
        while let Some(entry) = entries.next() {
            if let Some(branch) = entry.strip_prefix(b"# branch.head ") {
                result.branch = String::from_utf8_lossy(branch).into_owned();
                continue;
            }
            if let Some(oid) = entry.strip_prefix(b"# branch.oid ") {
                head_oid = String::from_utf8_lossy(oid).into_owned();
                continue;
            }
            if entry.starts_with(b"# ") {
                result.tracking.read(entry);
                continue;
            }
            // Split only the fixed fields. Filenames may include spaces, tabs,
            // newlines, pathspec magic, or bytes that are not valid UTF-8.
            let conflict = entry.starts_with(b"u ");
            let renamed = entry.starts_with(b"2 ");
            let n = if conflict {
                11
            } else if renamed {
                10
            } else if entry.starts_with(b"1 ") {
                9
            } else {
                2
            };
            let fields: Vec<_> = entry.splitn(n, |&b| b == b' ').collect();
            ensure!(fields.len() == n, "Malformed Git status record");
            if fields[n - 1].ends_with(b"/") {
                // An untracked nested repository is a directory, not a file.
                continue;
            }
            let old = match renamed {
                true => Some(entries.next().context("Missing old name")?),
                false => None,
            };
            let from = old.map(told).transpose();
            let (path, from) = match (told(fields[n - 1]), from) {
                (Ok(path), Ok(from)) => (repo.join(path), from.map(|from| repo.join(from))),
                _ if lacks_names(&repo) => continue,
                (path, from) => (repo.join(path?), from?.map(|from| repo.join(from))),
            };
            let (head, index) = match fields[0] {
                b"?" => (None, None),
                b"1" | b"2" => (blob(fields[3], fields[6])?, blob(fields[4], fields[7])?),
                // An unmerged index has no stage zero. Compare our side (stage 2)
                // to the current conflict resolution in the working tree.
                b"u" => (None, blob(fields[4], fields[8])?),
                _ => bail!("Unsupported Git status record"),
            };
            let mut push = |staged, status: &str| {
                let own = (fields[0] != b"?").then(|| fields[2]);
                let submodule =
                    own.and_then(|own| Submodule::read(own, staged, &path, index.as_ref()));
                result.changes.push(Change {
                    path: path.clone(),
                    from: from.clone(),
                    status: status.into(),
                    staged,
                    conflict,
                    repo: repo.clone(),
                    head: head.clone(),
                    index: index.clone(),
                    submodule,
                });
            };
            if fields[0] == b"?" {
                push(false, "U");
            } else {
                let xy = std::str::from_utf8(fields[1])?;
                ensure!(xy.len() == 2 && xy.is_ascii(), "Malformed Git status code");
                if conflict {
                    push(false, xy);
                } else {
                    if &xy[..1] != "." {
                        push(true, &xy[..1]);
                    }
                    if &xy[1..] != "." {
                        push(false, &xy[1..]);
                    }
                }
            }
        }
        if result.branch == "(detached)" {
            result.detached = true;
            result.branch = head_oid.chars().take(8).collect();
        }
        result.head = head_oid;
        result.sort();
        Ok(result)
    }
}

fn text(raw: Vec<u8>, fallback: Encoding) -> Result<(String, TextEncoding)> {
    ensure!(
        raw.len() <= document::MOST,
        "File exceeds the 50 MiB limit for comparisons"
    );
    let (mut raw, codec) = document::decode_as(raw, None, fallback)?;
    let bom = codec.unicode() && raw.starts_with('\u{feff}');
    if bom {
        raw.remove(0);
    }
    Ok((raw, TextEncoding::new(codec, bom)))
}

fn read_blob(repo: &Path, blob: Option<&Blob>, fallback: Encoding) -> Result<String> {
    Ok(read_encoded_blob(repo, blob, fallback)?.0)
}

fn read_encoded_blob(
    repo: &Path,
    blob: Option<&Blob>,
    fallback: Encoding,
) -> Result<(String, TextEncoding)> {
    let Some(blob) = blob else {
        return Ok(Default::default());
    };
    if blob.mode == submodules::MODE {
        return Ok((submodules::line(&blob.oid, false), Default::default()));
    }
    ensure!(
        matches!(blob.mode.as_str(), "100644" | "100755"),
        "Unsupported Git object type"
    );
    let bytes = output(
        git(repo).args(["cat-file", "blob", &blob.oid]),
        document::MOST,
    )
    .context("Cannot read local Git object (50 MiB limit)")?;
    text(bytes, fallback)
}

/// A version of a picture, if there is one.
fn read_picture(repo: &Path, path: &Path, blob: Option<&Blob>) -> Result<Option<Source>> {
    let Some(blob) = blob else {
        return Ok(None);
    };
    ensure!(
        matches!(blob.mode.as_str(), "100644" | "100755"),
        "Unsupported Git object type"
    );
    let bytes = output(
        git(repo).args(["cat-file", "blob", &blob.oid]),
        compare::MAX_KEPT,
    )
    .context("Cannot read local Git object (64 MiB limit)")?;
    Ok(Some(Source::Kept(path.into(), bytes.into())))
}

impl Change {
    fn relative(&self) -> Result<&Path> {
        let relative = self.path.strip_prefix(self.repo.as_ref())?;
        let path = file_path(relative.as_os_str().as_encoded_bytes())?;
        ensure!(
            files::canonicalize(&self.repo)? == self.repo.as_ref()
                && !files::symlink_metadata(self.repo.join(".git"))?.is_symlink(),
            "Git worktree moved"
        );
        let mut at = self.repo.to_path_buf();
        for part in path.components() {
            at.push(part);
            match files::symlink_metadata(&at) {
                Ok(meta) => ensure!(
                    if at == self.path {
                        meta.is_file() || (self.is_submodule() && meta.is_dir())
                    } else {
                        meta.is_dir()
                    },
                    "Only regular files inside the Git worktree are supported"
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(path)
    }

    /// The path is a folder with a repository of its own.
    pub fn is_submodule(&self) -> bool {
        self.submodule.is_some()
    }

    /// Recheck the live path on click, since status may predate a rename or link.
    pub fn open_path(&self) -> Result<&Path> {
        self.relative()?;
        let meta = files::symlink_metadata(&self.path).context("File no longer exists")?;
        ensure!(meta.is_file(), "Expected a regular file");
        ensure!(
            meta.len() <= document::MOST as u64,
            "File exceeds the 50 MiB editor limit"
        );
        Ok(&self.path)
    }

    /// The file as the last commit has it, or nothing if it is a new one.
    pub fn head_text(&self, fallback: Encoding) -> Result<Option<String>> {
        ahead::reading("head", &self.path, || {
            self.relative()?;
            let blob = self.head.as_ref();
            blob.map(|blob| read_blob(&self.repo, Some(blob), fallback))
                .transpose()
        })
    }

    #[cfg(test)]
    fn compare(&self, dirty: Option<String>) -> Result<(String, String)> {
        let (before, after, _) = self.compare_as(
            dirty.map(|text| (text, TextEncoding::default())),
            Encoding::Utf8,
        )?;
        Ok((before, after))
    }

    pub fn compare_as(
        &self,
        buffer: Option<(String, TextEncoding)>,
        fallback: Encoding,
    ) -> Result<(String, String, TextEncoding)> {
        ahead::reading("compare", &self.path, || {
            self.relative()?;
            let (indexed, encoding) = read_encoded_blob(&self.repo, self.index.as_ref(), fallback)?;
            if self.staged {
                return Ok((
                    read_blob(&self.repo, self.head.as_ref(), fallback)?,
                    indexed,
                    encoding,
                ));
            }
            let (after, encoding) = if let Some((text, encoding)) = buffer {
                ensure!(
                    text.len() <= document::MOST && !text.contains('\0'),
                    "Unsupported editor content"
                );
                (text, encoding)
            } else if let Some(text) = self.submodule.as_ref().and_then(Submodule::text) {
                (text, encoding)
            } else if self.status == "D" || (self.conflict && !files::try_exists(&self.path)?) {
                (String::new(), encoding)
            } else {
                let (meta, raw) = files::open(self.open_path()?, document::MOST as u64 + 1)?;
                ensure!(
                    meta.is_file() && files::canonicalize(&self.path)?.starts_with(&self.repo),
                    "File moved outside the Git worktree"
                );
                let now = files::symlink_metadata(&self.path)?;
                ensure!(now.place() == meta.place(), "File changed while opening");
                text(raw, fallback)?
            };
            Ok((indexed, after, encoding))
        })
    }

    /// Both sides of a changed picture.
    pub fn pictures(&self) -> Result<[Option<Source>; 2]> {
        ahead::reading("pictures", &self.path, || {
            self.relative()?;
            let read = |blob: &Option<Blob>| read_picture(&self.repo, &self.path, blob.as_ref());
            if self.staged {
                return Ok([read(&self.head)?, read(&self.index)?]);
            }
            let after = self.status != "D" && files::try_exists(&self.path)?;
            Ok([
                read(&self.index)?,
                after.then(|| Source::File(self.path.clone())),
            ])
        })
    }

    #[cfg(test)]
    fn stage(&self, stage: bool) -> Result<()> {
        let git = tool::Tool::new(&self.repo).map_err(|error| anyhow::anyhow!(error.text()))?;
        let paths = [self.path.clone()];
        let done = match stage {
            true => git.add(&paths, false),
            false => git.unstage(Some(&paths)),
        };
        done.map_err(|error| anyhow::anyhow!(error.text()))
    }
}

#[cfg(test)]
mod tests {
    mod blame_cases;
    use super::*;
    use std::fs;

    // All index writes and commits below happen in fresh, throwaway repositories.
    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = crate::workspace::canonicalize(dir.path())
                .unwrap()
                .join("fixture");
            fs::create_dir(&root).unwrap();
            let fixture = Self { _dir: dir, root };
            assert_eq!(fixture.load().branch, "");
            fixture.run(&["init", "--template=", "-b", "trunk"]);
            fixture
        }

        fn run(&self, args: &[&str]) {
            let result = git(&self.root)
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{args:?} failed: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }

        fn write(&self, path: &str, value: &str) {
            fs::write(self.root.join(path), value).unwrap();
        }

        fn load(&self) -> Repository {
            let repo = Repository::load(&self.root);
            assert!(repo.error.is_none(), "{repo:?}");
            repo
        }

        fn commit(&self, message: &str) {
            self.run(&["add", "-A"]);
            self.run(&["commit", "-qm", message]);
        }
    }

    #[test]
    fn extension_snapshot_tracks_index_worktree_and_detached_head() -> Result<()> {
        let fixture = Fixture::new();
        let snapshot =
            || Repository::extension_snapshot(&fixture.root, Reading::default()).unwrap();
        let unborn = snapshot();
        assert_eq!(unborn["branch"], "trunk");
        assert!(unborn["head"].is_null());
        fixture.write("a", "original");
        assert_eq!(snapshot()["changes"][0]["status"], "U");
        fixture.commit("initial");
        let clean = snapshot();
        assert!(clean["head"].as_str().is_some());
        assert!(clean["changes"].as_array().unwrap().is_empty());
        fixture.write("a", "staged");
        fixture.run(&["add", "a"]);
        fixture.write("a", "on disk");
        let modified = snapshot();
        assert_eq!(
            modified["changes"],
            serde_json::json!([
                {"path":"a","staged":true,"status":"M"},
                {"path":"a","staged":false,"status":"M"}
            ])
        );
        assert_eq!(modified, snapshot());
        fixture.write("a", "another edit");
        assert_ne!(modified["revision"], snapshot()["revision"]);
        let linked = fixture.root.with_file_name("linked");
        fixture.run(&["worktree", "add", "--detach", linked.to_str().unwrap()]);
        fs::write(linked.join("linked.txt"), "private contents")?;
        let other = Repository::extension_snapshot(&linked, Reading::default()).unwrap();
        assert!(other["branch"].is_null());
        assert_eq!(other["head"], clean["head"]);
        assert_eq!(other["changes"][0]["path"], "linked.txt");
        assert!(!other.to_string().contains("private contents"));
        assert_eq!(snapshot()["changes"], modified["changes"]);
        Ok(())
    }

    #[test]
    fn extension_snapshot_never_exposes_parent_checkout_or_symlinks() -> Result<()> {
        let fixture = Fixture::new();
        let nested = fixture.root.join("nested");
        fs::create_dir(&nested)?;
        fixture.write("outside", "private");
        assert!(Repository::extension_snapshot(&nested, Reading::default()).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(fixture.root.join("outside"), nested.join("link"))?;
            let status = Repository::extension_snapshot(&fixture.root, Reading::default()).unwrap();
            assert_eq!(status["changes"].as_array().unwrap().len(), 1);
            assert_eq!(status["changes"][0]["path"], "outside");
            symlink(fixture.root.join(".git"), nested.join(".git"))?;
            assert!(Repository::extension_snapshot(&nested, Reading::default()).is_none());
        }
        Ok(())
    }

    #[test]
    fn encoding_applies_to_index_and_disk_but_never_reinterprets_editor_text() -> Result<()> {
        let fixture = Fixture::new();
        let path = fixture.root.join("western.txt");
        fs::write(&path, b"\x80 staged\n")?;
        fixture.run(&["add", "western.txt"]);
        fs::write(&path, b"\x80 working\n")?;
        let status = fixture.load();
        let change = status.changes.iter().find(|c| !c.staged).unwrap();
        let codec = Encoding::Windows1252;
        assert_eq!(
            change.compare_as(None, codec)?,
            (
                "€ staged\n".into(),
                "€ working\n".into(),
                TextEncoding::new(codec, false)
            )
        );
        assert_eq!(
            change
                .compare_as(Some(("👋 editor".into(), TextEncoding::default())), codec)?
                .1,
            "👋 editor"
        );
        assert_eq!(
            Repository::gutter_base(&fixture.root, &path, codec)?,
            "€ staged\n"
        );
        let staged = status.changes.iter().find(|c| c.staged).unwrap();
        assert_eq!(
            staged.compare_as(None, codec)?,
            (
                String::new(),
                "€ staged\n".into(),
                TextEncoding::new(codec, false)
            )
        );
        assert_eq!(fs::read(path)?, b"\x80 working\n");
        Ok(())
    }

    #[test]
    fn timeline_compares_moves_at_their_original_paths_even_after_reuse() -> Result<()> {
        let f = Fixture::new();
        let start = "old [x].rs";
        let moved = "src/b #.rs";
        let latest = "src/renamed.rs";
        let original = "1\n2\n3\n4\n5\n6\n";
        let changed = "1\n2\n3\n4\n5\nchange\n";
        f.write(start, original);
        f.commit("Create");
        fs::create_dir(f.root.join("src"))?;
        f.run(&["mv", "--", start, moved]);
        f.write(moved, changed);
        f.commit("Move and edit");
        f.run(&["mv", "--", moved, latest]);
        f.commit("Rename");
        f.write(moved, "unrelated");
        f.write(start, "another file");
        f.commit("Reuse old paths");
        let path = f.root.join(latest);
        let history = Repository::timeline(&f.root, &path, 40, false)?;
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].paths(), (f.root.join(moved), path.clone()));
        assert_eq!(history[0].compare()?, (changed.into(), changed.into()));
        assert_eq!(history[1].paths(), (f.root.join(start), f.root.join(moved)));
        assert_eq!(history[1].compare()?, (original.into(), changed.into()));
        assert_eq!(history[2].paths(), (f.root.join(start), f.root.join(start)));
        assert_eq!(history[2].compare()?, (String::new(), original.into()));
        let page = Repository::timeline(&f.root, &path, 1, false)?;
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].compare()?, history[0].compare()?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn timeline_preserves_delimiters_in_old_names() -> Result<()> {
        let f = Fixture::new();
        let old = f.root.join("commit:⏎\t\n");
        fs::write(&old, "old")?;
        f.commit("original");
        let path = f.root.join("new.txt");
        fs::rename(&old, &path)?;
        f.commit("moved");
        let history = Repository::timeline(&f.root, &path, 10, false)?;
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].paths(), (old, path));
        assert_eq!(history[0].compare()?, ("old".into(), "old".into()));
        Ok(())
    }

    #[test]
    fn timeline_follows_one_literal_file_and_compares_immutable_commits() -> Result<()> {
        let f = Fixture::new();
        let root = f.root.join("src");
        fs::create_dir(&root)?;
        let path = root.join("item[ab].rs");
        f.write("src/item[ab].rs", "before");
        f.commit("First entry");
        f.write("src/itema.rs", "other");
        f.commit("Unrelated entry");
        f.write("src/item[ab].rs", "after");
        f.commit("Second entry");
        let recent = Repository::timeline(&root, &path, 1, false)?;
        assert_eq!(recent.len(), 1);
        let history = Repository::timeline(&root, &path, 40, false)?;
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].subject, "Second entry");
        assert_eq!(history[1].author, "Fixture");
        assert!(history[0].timestamp > 0);
        f.write("src/item[ab].rs", "later");
        f.commit("Later");
        assert_eq!(history[0].compare()?, ("before".into(), "after".into()));
        assert_eq!(history[1].compare()?, (String::new(), "before".into()));
        assert!(Repository::timeline(&root, &f.root.join("outside"), 1, false).is_err());
        Ok(())
    }

    #[test]
    fn gutter_base_reads_only_literal_tracked_content_from_the_index() -> Result<()> {
        let f = Fixture::new();
        fs::create_dir(f.root.join("src"))?;
        let root = f.root.join("src");
        let path = root.join("file[ab].rs");
        f.write("src/file[ab].rs", "before");
        f.write("src/filea.rs", "other");
        f.run(&["add", "-A"]);
        f.write("src/file[ab].rs", "after");
        assert_eq!(
            Repository::gutter_base(&root, &path, Encoding::Utf8)?,
            "before"
        );
        f.run(&["add", "-A"]);
        assert_eq!(
            Repository::gutter_base(&root, &path, Encoding::Utf8)?,
            "after"
        );
        f.write("src/new.rs", "untracked");
        assert!(Repository::gutter_base(&root, &root.join("new.rs"), Encoding::Utf8).is_err());
        assert!(Repository::gutter_base(&root, &f.root.join("other"), Encoding::Utf8).is_err());
        Ok(())
    }

    #[test]
    fn a_folder_inside_shows_only_its_own_changes() -> Result<()> {
        let b = Fixture::new();
        let inner = b.root.join("inner");
        fs::create_dir(&inner)?;
        b.write("outside", "excluded");
        b.write("inner/file", "inside");
        let repo = Repository::load(&inner);
        assert_eq!(repo.changes.len(), 1);
        assert_eq!(repo.changes[0].path, inner.join("file"));
        Ok(())
    }

    #[test]
    fn multi_root_staging_branch_and_commit_are_isolated() -> Result<()> {
        let a = Fixture::new();
        let b = Fixture::new();
        for repo in [&a, &b] {
            repo.write("same.txt", "base");
            repo.commit("initial");
            repo.write("same.txt", "changed");
        }
        let selected = &b.root;
        let first = a.load();
        let change = Repository::load(selected).changes.remove(0);
        assert!(!first.changes.contains(&change));
        change.stage(true)?;
        assert_eq!(a.load(), first);
        b.run(&["commit", "-m", "second only"]);
        let tool = tool::Tool::new(selected).unwrap();
        tool.create_branch("second-branch", "HEAD").unwrap();
        assert_eq!(b.load().branch, "second-branch");
        assert!(b.load().changes.is_empty());
        assert_eq!(a.load(), first);
        Ok(())
    }

    #[test]
    fn switching_never_forces_tracked_or_ignored_overwrites() -> Result<()> {
        let f = Fixture::new();
        f.write("a", "initial");
        f.write(".gitignore", "private.txt\n");
        f.commit("base");
        f.run(&["switch", "-c", "topic"]);
        f.write("a", "topic");
        f.write("private.txt", "topic");
        f.run(&["add", "-f", "private.txt"]);
        f.commit("change");
        f.run(&["switch", "trunk"]);
        let tool = tool::Tool::new(&f.root).unwrap();
        f.write("a", "work");
        let error = tool.checkout("topic", &[]).unwrap_err();
        assert_eq!(error.reason, tool::Reason::DirtyWorktree);
        assert_eq!(fs::read_to_string(f.root.join("a"))?, "work");
        f.write("a", "initial");
        f.write("private.txt", "private");
        assert!(tool.checkout("topic", &[]).is_err());
        assert_eq!(fs::read_to_string(f.root.join("private.txt"))?, "private");
        assert_eq!(f.load().branch, "trunk");
        Ok(())
    }

    #[test]
    fn nested_workspace_compares_head_index_worktree_and_dirty_buffers() -> Result<()> {
        let f = Fixture::new();
        assert_eq!(f.load().branch, "trunk");
        assert!(f.load().changes.is_empty());
        let subdir = f.root.join("sub");
        fs::create_dir(&subdir)?;
        f.write("sub/a", "head");
        f.commit("base");
        f.write("outside", "other");
        f.write("sub/a", "index");
        f.run(&["add", "sub/a"]);
        f.write("sub/a", "working");
        let repo = Repository::load(&subdir);
        assert_eq!(repo.changes.len(), 2, "{repo:?}");
        let staged = &repo.changes[0];
        let working = &repo.changes[1];
        assert_eq!(staged.path, subdir.join("a"));
        assert_eq!(staged.open_path()?, subdir.join("a"));
        assert!(staged.staged && !working.staged);
        assert_eq!(
            staged.compare(Some("dirty".into()))?,
            ("head".into(), "index".into())
        );
        assert_eq!(working.compare(None)?, ("index".into(), "working".into()));
        assert_eq!(
            working.compare(Some("dirty".into()))?,
            ("index".into(), "dirty".into())
        );
        staged.stage(false)?;
        let latest = Repository::load(&subdir);
        assert_eq!(latest.changes.len(), 1);
        assert_eq!(
            latest.changes[0].compare(None)?,
            ("head".into(), "working".into())
        );
        latest.changes[0].stage(true)?;
        assert!(Repository::load(&subdir).changes[0].staged);
        assert_eq!(fs::read_to_string(subdir.join("a"))?, "working");
        Ok(())
    }

    #[test]
    fn unborn_branch_and_literal_pathspec_never_change_another_file() -> Result<()> {
        let f = Fixture::new();
        #[cfg(not(windows))]
        let names = ["*.txt", "-n", ":(glob)*", "a, b\n🪴.txt"];
        #[cfg(windows)]
        let names = ["[ab].txt", "-n", "a.txt", "a, b 🪴.txt"];
        for name in names {
            f.write(name, name);
        }
        for name in names {
            let path = f.root.join(name);
            let repo = f.load();
            let change = repo.changes.iter().find(|c| c.path == path).unwrap();
            assert_eq!(change.status, "U");
            assert_eq!(change.compare(None)?, (String::new(), name.into()));
            change.stage(true)?;
            let repo = f.load();
            assert_eq!(repo.changes.iter().filter(|c| c.staged).count(), 1);
            assert_eq!(repo.changes[0].path, path);
            assert_eq!(repo.changes[0].status, "A");
            repo.changes[0].stage(false)?;
            assert!(!f.load().changes.iter().any(|c| c.staged));
            assert_eq!(fs::read_to_string(path)?, name);
        }
        Ok(())
    }

    #[test]
    fn a_deleted_and_a_new_file_are_one_when_both_are_staged() -> Result<()> {
        let f = Fixture::new();
        f.write("old", "base");
        f.commit("base");
        f.run(&["checkout", "--detach"]);
        fs::rename(f.root.join("old"), f.root.join("new"))?;
        let repo = f.load();
        assert_eq!(repo.branch.len(), 8);
        let deleted = repo.changes.iter().find(|c| c.status == "D").unwrap();
        assert!(deleted.open_path().is_err());
        assert_eq!(deleted.compare(None)?, ("base".into(), String::new()));
        deleted.stage(true)?;
        let other = f
            .load()
            .changes
            .into_iter()
            .find(|c| c.status == "U")
            .unwrap();
        other.stage(true)?;
        let repo = f.load();
        let [renamed] = repo.changes.as_slice() else {
            panic!("{:?}", repo.changes);
        };
        assert!(renamed.staged && renamed.status == "R");
        assert_eq!(renamed.from, Some(f.root.join("old")));
        assert_eq!(renamed.compare(None)?, ("base".into(), "base".into()));
        // Git still knows two files, and each can go its own way.
        renamed.stage(false)?;
        assert!(!f.root.join("old").exists());
        let changes = f.load().changes;
        let states: Vec<_> = changes.iter().map(|c| (&*c.status, c.staged)).collect();
        assert_eq!(states, [("D", true), ("U", false)]);
        Ok(())
    }

    #[test]
    fn conflicts_compare_our_side_then_stage_only_the_resolution() -> Result<()> {
        let f = Fixture::new();
        f.write("both", "base\n");
        f.commit("base");
        f.run(&["checkout", "-b", "other"]);
        f.write("both", "theirs\n");
        f.commit("theirs");
        f.run(&["checkout", "trunk"]);
        f.write("both", "ours\n");
        f.commit("ours");
        let merge = git(&f.root)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "merge",
                "--no-edit",
                "other",
            ])
            .output()?;
        assert_eq!(merge.status.code(), Some(1));
        let repo = f.load();
        assert_eq!(repo.changes.len(), 1);
        let change = &repo.changes[0];
        assert!(change.conflict && !change.staged);
        assert_eq!(change.status, "UU");
        let (ours, current) = change.compare(None)?;
        assert_eq!(ours, "ours\n");
        assert!(current.contains("<<<<<<<"));
        f.write("both", "resolved");
        change.stage(true)?;
        assert_eq!(
            f.load().changes[0].compare(None)?,
            ("ours\n".into(), "resolved".into())
        );
        Ok(())
    }

    #[test]
    fn binary_oversized_and_filtered_files_fail_safely() -> Result<()> {
        let f = Fixture::new();
        f.write("binary", "data\0");
        let file = fs::File::create(f.root.join("large"))?;
        file.set_len(document::MOST as u64 + 1)?;
        f.write("filtered", "raw");
        f.commit("base");
        f.write("filtered", "different");
        f.write(".gitattributes", "filtered filter=test\n");
        f.run(&["config", "filter.test.clean", "false"]);
        f.run(&["config", "filter.test.required", "true"]);
        let repo = f.load();
        assert!(
            repo.changes
                .iter()
                .find(|c| c.path.ends_with("filtered"))
                .unwrap()
                .stage(true)
                .is_err()
        );
        f.write("binary", "now text");
        f.write("large", "now small");
        let repo = f.load();
        for name in ["large", "binary"] {
            let change = repo
                .changes
                .iter()
                .find(|c| c.path.ends_with(name))
                .unwrap();
            assert!(change.compare(None).is_err());
        }
        assert!(repo.changes.iter().all(|c| !c.staged));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_directories_cannot_redirect_selection() -> Result<()> {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let outside = f.root.parent().unwrap().join("outside");
        fs::create_dir(&outside)?;
        fs::write(outside.join("file"), "private")?;
        fs::create_dir(f.root.join("dir"))?;
        f.write("dir/file", "selected");
        let change = f.load().changes.pop().unwrap();
        assert_eq!(change.open_path()?, f.root.join("dir/file"));
        fs::rename(f.root.join("dir"), f.root.join("moved"))?;
        symlink(&outside, f.root.join("dir"))?;
        assert!(change.open_path().is_err());
        assert!(change.compare(None).is_err());
        assert!(change.stage(true).is_err());
        let link = f
            .load()
            .changes
            .into_iter()
            .find(|c| c.path.ends_with("dir"))
            .unwrap();
        assert!(link.compare(None).is_err());
        assert!(link.open_path().is_err());
        assert!(f.load().changes.iter().all(|c| !c.staged));
        Ok(())
    }
}
