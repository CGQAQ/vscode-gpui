//! File > Open Recent is profile-wide. A project is reopened through the
//! regular launch path so a saved workspace is parsed and checked for trust again.
use super::*;
use crate::remote::{self, provided};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};

const MAX_ENTRIES: usize = 100;
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Entry {
    Folder(#[serde(with = "remote::written::folder")] PathBuf),
    Workspace(#[serde(with = "remote::written")] PathBuf),
    Folders(#[serde(with = "remote::written::list")] Vec<PathBuf>),
    File(#[serde(with = "remote::written")] PathBuf),
}

impl Entry {
    /// Nothing for a window without a folder.
    pub fn project(project: &workspace::Project) -> Option<Self> {
        let plain = |folder: &workspace::Folder| provided::plain(&folder.path);
        Some(if let Some(path) = &project.file {
            Self::Workspace(path.clone())
        } else if project.multi() {
            Self::Folders(project.folders.iter().map(plain).collect())
        } else {
            Self::Folder(plain(project.folders.first()?))
        })
    }

    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Self::File(p) | Self::Folder(p) | Self::Workspace(p) => std::slice::from_ref(p),
            Self::Folders(v) => v,
        }
    }

    pub fn label(&self) -> String {
        let text = self.short_label();
        // The place belongs to the name, as in VS Code.
        if let [path] = self.paths() {
            let place = remote::authority(path).map(remote::place);
            if let Some(place) = place.or_else(|| provided::called(path)) {
                return format!("{text} [{place}]");
            }
        }
        text
    }

    fn short_label(&self) -> String {
        match self {
            Self::Workspace(path) => format!(
                "{} (Workspace)",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ),
            Self::Folders(v) => v.iter().map(|p| name(p)).collect::<Vec<_>>().join(", "),
            Self::File(p) | Self::Folder(p) => name(p),
        }
    }

    /// The whole path, as menus show it.
    pub fn whole(&self) -> String {
        match self {
            Self::Workspace(path) => {
                let place = path.with_extension("");
                format!("{} (Workspace)", workspace::full_label(&place))
            }
            Self::Folders(_) => self.label(),
            Self::File(path) | Self::Folder(path) => workspace::full_label(path),
        }
    }

    pub fn detail(&self) -> String {
        let kind = match self {
            Self::File(_) => "File",
            Self::Folder(_) => "Folder",
            Self::Workspace(_) | Self::Folders(_) => "Workspace",
        };
        let paths = self
            .paths()
            .iter()
            .map(|p| workspace::full_label(p))
            .collect::<Vec<_>>()
            .join(" · ");
        format!("{kind} · {paths}")
    }

    pub fn parent(&self) -> String {
        match self {
            Self::Folders(paths) => format!("{} folders", paths.len()),
            // The names of these are often the same, or say nothing.
            Self::Folder(path) if provided::scheme(path).is_some() => workspace::full_label(path),
            Self::File(path) | Self::Folder(path) | Self::Workspace(path) if remote::is(path) => {
                remote::label(path.parent().unwrap_or(path))
            }
            Self::File(path) | Self::Folder(path) | Self::Workspace(path) => {
                path.parent().map(name).unwrap_or_default()
            }
        }
    }

    pub fn valid(&self) -> bool {
        !self.paths().is_empty()
            && self
                .paths()
                .iter()
                .all(|path| (path.is_absolute() || remote::is(path)) && path.to_str().is_some())
    }
}

fn load(dir: &Path) -> Result<Vec<Entry>> {
    let path = dir.join("recent.json");
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= MAX_BYTES,
        "Recent list is too large"
    );
    let mut entries: Vec<Entry> = crate::small_file::read(file)?;
    entries.retain(Entry::valid);
    entries.truncate(MAX_ENTRIES);
    Ok(entries)
}

fn lock(dir: &Path) -> Result<crate::profile_lock::ProfileLock> {
    fs::create_dir_all(dir)?;
    let path = dir.join("recent.lock");
    crate::profile_lock::ProfileLock::acquire(path, "Recent list is busy")
}

/// Nothing to add means that all entries go.
fn update(dir: &Path, entry: Option<&Entry>) -> Result<Vec<Entry>> {
    let Some(entry) = entry else {
        let _lock = lock(dir)?;
        return write(dir, vec![]);
    };
    ensure!(entry.valid(), "Expected an absolute Unicode path");
    change(dir, |entries| {
        entries.retain(|old| old != entry);
        entries.insert(0, entry.clone());
        entries.truncate(MAX_ENTRIES);
    })
}

/// Extensions write the drive with a small letter.
pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && !remote::is(a) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

/// Files, folders and workspaces with these paths go.
fn drop_paths(dir: &Path, paths: &[PathBuf]) -> Result<Vec<Entry>> {
    let gone = |entry: &Entry| match entry {
        Entry::Folders(_) => false,
        entry => {
            let is_gone = |path: &PathBuf| paths.iter().any(|gone| same_path(path, gone));
            entry.paths().iter().any(is_gone)
        }
    };
    change(dir, |entries| entries.retain(|entry| !gone(entry)))
}

fn change(dir: &Path, change: impl FnOnce(&mut Vec<Entry>)) -> Result<Vec<Entry>> {
    let _lock = lock(dir)?;
    // Re-read under the lock so a stale window cannot overwrite newer entries.
    let old = load(dir)?;
    let mut entries = old.clone();
    change(&mut entries);
    if entries == old {
        return Ok(entries);
    }
    write(dir, entries)
}

fn write(dir: &Path, entries: Vec<Entry>) -> Result<Vec<Entry>> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &entries)?;
    ensure!(
        file.as_file().metadata()?.len() <= MAX_BYTES,
        "Recent list is too large"
    );
    crate::document::replace(file, &dir.join("recent.json"))?;
    Ok(entries)
}

/// The list as it is now.
pub(super) fn read(cx: &gpui::App) -> Result<Vec<Entry>> {
    load(&profile(cx)?)
}

/// The same, but only read if no window has done so.
pub(super) fn known(cx: &gpui::App) -> Vec<Entry> {
    match cx.try_global::<List>() {
        Some(list) => list.0.clone(),
        None => read(cx).unwrap_or_default(),
    }
}

/// Take out what has exactly these paths, and return the rest.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn forget(gone: &[Vec<PathBuf>], cx: &gpui::App) -> Result<Vec<Entry>> {
    without(&profile(cx)?, gone)
}

fn without(dir: &Path, gone: &[Vec<PathBuf>]) -> Result<Vec<Entry>> {
    change(dir, |entries| {
        entries.retain(|entry| gone.iter().all(|paths| entry.paths() != paths));
    })
}

#[derive(Default)]
pub(super) struct List(pub Vec<Entry>);
impl gpui::Global for List {}

/// Keeps the list as it is while a window opens what somebody named with
/// `--skip-add-to-recently-opened`.
#[derive(Default)]
pub(super) struct Quiet {
    now: bool,
    /// What the window will have that opens so.
    next: Option<Option<Entry>>,
}
impl gpui::Global for Quiet {}

impl Quiet {
    pub fn expect(project: &workspace::Project, cx: &mut gpui::App) {
        cx.default_global::<Self>().next = Some(Entry::project(project));
    }

    /// A new window begins to open its files.
    pub fn begin(project: &workspace::Project, cx: &mut gpui::App) {
        if cx.has_global::<Self>() {
            let quiet = cx.global_mut::<Self>();
            let entry = Entry::project(project);
            quiet.now = quiet.next.take_if(|next| *next == entry).is_some();
        }
    }

    pub fn set(now: bool, cx: &mut gpui::App) {
        if now || cx.has_global::<Self>() {
            cx.default_global::<Self>().now = now;
        }
    }
}

#[cfg(feature = "smoke")]
pub(super) struct SmokeProfile(pub PathBuf);
#[cfg(feature = "smoke")]
impl gpui::Global for SmokeProfile {}

pub(super) fn profile(_cx: &gpui::App) -> Result<PathBuf> {
    #[cfg(feature = "smoke")]
    if let Some(dir) = _cx.try_global::<SmokeProfile>() {
        return Ok(dir.0.clone());
    }
    settings::profile()
}

impl Workbench {
    pub(super) fn record_recent(&mut self, entry: Entry, cx: &mut Context<Self>) {
        let quiet = cx.try_global::<Quiet>().is_some_and(|quiet| quiet.now);
        if quiet || self.develops() {
            return;
        }
        // Nothing says which extension could show the file in another window.
        if let Entry::File(path) = &entry
            && provided::scheme(path).is_some()
        {
            return;
        }
        // The message of a commit is not something to come back to.
        if let Entry::File(path) = &entry
            && path.components().any(|part| part.as_os_str() == ".git")
        {
            return;
        }
        match profile(cx).and_then(|dir| update(&dir, Some(&entry))) {
            Ok(entries) => cx.set_global(List(entries)),
            Err(err) => self.log(format!("Could not update recent items. {err}")),
        }
    }

    pub(super) fn forget_recent(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        match profile(cx).and_then(|dir| drop_paths(&dir, paths)) {
            Ok(entries) => cx.set_global(List(entries)),
            Err(err) => self.log(format!("Could not update recent items. {err}")),
        }
    }

    pub(super) fn open_recent(
        &mut self,
        entry: Entry,
        place: windows::Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Entry::File(path) = &entry
            && remote::is(path)
        {
            self.open_there(path, place, window, cx);
        } else if let Entry::File(path) = &entry {
            if !path.is_file() && self.index(path).is_none() {
                self.message(
                    "error",
                    format!("File unavailable · {}", path.display()),
                    cx,
                );
            } else if place != windows::Place::Same
                && (place == windows::Place::New
                    || windows::arrivals::apart(windows::arrivals::Source::Elsewhere, cx))
            {
                self.open_in_empty_window(vec![path.clone()], cx);
            } else {
                self.open_file(path, None, window, cx);
            }
        } else if Entry::project(&self.workspace.project).as_ref() == Some(&entry) {
            self.focus_editor(window, cx);
        } else {
            let project = workspace::Project::open(entry.paths().to_vec());
            self.open_project(project, place, window, cx);
        }
    }

    pub(super) fn choose_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match profile(cx).and_then(|dir| load(&dir)) {
            Ok(entries) => {
                cx.set_global(List(entries));
                self.pick(Picker::Recent, window, cx);
            }
            Err(err) => self.message("error", format!("Cannot load recent items. {err}"), cx),
        }
    }

    pub(super) fn clear_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = window.ask(
            PromptLevel::Info,
            "Clear recently opened files and workspaces?",
            Some("This clears the list for all windows. Files and open tabs stay in place."),
            &["Clear", "Cancel"],
            cx,
        );
        let dir = profile(cx);
        cx.spawn(async move |this, cx| {
            if let Ok(0) = ask.await {
                let result = dir.and_then(|dir| update(&dir, None));
                let _ = this.update(cx, |app, cx| match result {
                    Ok(entries) => cx.set_global(List(entries)),
                    Err(err) => {
                        app.message("error", format!("Cannot clear recent items. {err}"), cx)
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_a_bad_file_can_be_cleared() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let path = root.join("recent.json");
        let old: Vec<_> = (0..MAX_ENTRIES)
            .map(|ix| Entry::File(root.join(ix.to_string())))
            .collect();
        fs::write(&path, serde_json::to_vec(&old)?)?;
        let new = Entry::Folder(root.into());
        update(root, Some(&new))?;
        let entries = load(root)?;
        assert_eq!(entries[0], new);
        assert_eq!(entries[1..], old[..MAX_ENTRIES - 1]);
        fs::write(&path, b"malformed")?;
        assert!(update(root, Some(&new)).is_err());
        assert_eq!(fs::read(&path)?, b"malformed");
        update(root, None)?;
        assert!(load(root)?.is_empty());
        Ok(())
    }
    #[test]
    fn files_and_workspaces_deduplicate_and_clear_without_touching_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("example.txt");
        fs::write(&file, "keep")?;
        let folder = Entry::Folder(root.into());
        let doc = Entry::File(file.clone());
        update(root, Some(&folder))?;
        update(root, Some(&doc))?;
        update(root, Some(&folder))?;
        assert_eq!(load(root)?, [folder.clone(), doc.clone()]);
        let both = Entry::Folders(vec![root.into(), root.join("other")]);
        update(root, Some(&both))?;
        assert_eq!(drop_paths(root, &[root.join("missing")])?.len(), 3);
        assert_eq!(drop_paths(root, &[root.into()])?, [both, doc.clone()]);
        update(root, None)?;
        update(root, Some(&doc))?;
        update(root, Some(&folder))?;
        without(root, &[vec![root.into(), file.clone()]])?;
        assert_eq!(load(root)?, [folder, doc.clone()]);
        assert_eq!(without(root, &[vec![root.into()]])?, [doc]);
        assert_eq!(load(root)?.len(), 1);
        update(root, None)?;
        assert!(load(root)?.is_empty());
        assert_eq!(fs::read_to_string(file)?, "keep");
        Ok(())
    }
    #[test]
    fn folders_of_other_computers_are_kept_by_their_address() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let there = remote::path("test+recent", "/work/a b").unwrap();
        let entry = Entry::Folder(there.clone());
        update(temp.path(), Some(&entry))?;
        let text = fs::read_to_string(temp.path().join("recent.json"))?;
        assert!(text.contains("vscode-remote://test%2Brecent/work/a%20b"));
        assert_eq!(load(temp.path())?, std::slice::from_ref(&entry));
        assert_eq!(
            (entry.label().as_str(), entry.parent().as_str()),
            ("a b [test+recent]", "/work")
        );
        assert_eq!(entry.detail(), "Folder · /work/a b");
        let folder = Entry::Folder(provided::folder("memfs:/").unwrap());
        let shown = [folder.label(), folder.parent(), folder.detail()];
        assert_eq!(shown, ["/", "memfs:/", "Folder · memfs:/"]);
        assert_eq!(drop_paths(temp.path(), &[there])?, []);
        Ok(())
    }
    #[test]
    fn reopens_workspace_file_instead_of_caching_its_roots() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("example.code-workspace");
        fs::write(&file, r#"{"folders":[{"path":"."}]}"#)?;
        let project = workspace::Project::open(vec![file])?;
        let entry = Entry::project(&project).unwrap();
        assert!(matches!(entry, Entry::Workspace(_)));
        let path = root.join("new");
        fs::create_dir(&path)?;
        fs::write(&entry.paths()[0], r#"{"folders":[{"path":"new"}]}"#)?;
        let next = workspace::Project::open(entry.paths().to_vec())?;
        assert_eq!(next.folders[0].path, workspace::canonicalize(path)?);
        assert!(!Entry::File(PathBuf::from("relative.txt")).valid());
        Ok(())
    }
}
