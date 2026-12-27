//! One file per process, beside a lock that the process holds while it runs.
use super::*;
use crate::profile_lock::ProfileLock;
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use std::fs;

const MAX_WINDOWS: usize = 100;
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// The ending of a file that asks something of a process.
pub(super) const WAKE: &str = "wake";
/// The ending of a file with files that a process shall open.
pub(super) const FILES: &str = "open";

/// One window, as it opens again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    /// Names a window without a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    empty: Option<String>,
    /// The other computer that such a window is connected to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entry: Option<recent::Entry>,
    /// What an extension calls the folders of a workspace without a file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    #[serde(default, deserialize_with = "Placement::read")]
    pub placement: Option<Placement>,
    /// Whether it has text that no file has.
    #[serde(default)]
    drafts: bool,
    /// The profile of a window without a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// The number in links that lead back to it.
    #[serde(default)]
    number: u32,
}

impl Saved {
    pub fn read(app: &Workbench, w: &Window, cx: &App) -> Self {
        let project = &app.workspace.project;
        let profile = project.window.as_ref().and(app.profiles.lasting());
        Self {
            profile,
            number: app.app_links.own(),
            ..Self::new(
                project,
                Some(Placement::capture(w, cx)),
                app.tabs.iter().any(Tab::dirty),
            )
        }
    }

    fn new(project: &workspace::Project, placement: Option<Placement>, drafts: bool) -> Self {
        let entry = recent::Entry::project(project);
        let names = match &entry {
            Some(recent::Entry::Folders(_)) => project.own_names(),
            _ => vec![],
        };
        Self {
            empty: project.window.clone(),
            at: project.place.clone(),
            entry,
            names,
            placement,
            drafts,
            profile: None,
            number: 0,
        }
    }

    fn valid(&self) -> bool {
        match (&self.empty, &self.entry) {
            (Some(id), None) => {
                (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
            }
            (None, Some(entry)) => !matches!(entry, recent::Entry::File(_)) && entry.valid(),
            _ => false,
        }
    }

    pub fn empty(&self) -> Option<String> {
        self.empty.clone()
    }

    /// A window that ended before the list had it.
    pub fn lost(id: String, at: Option<String>) -> Self {
        Self {
            at,
            ..Self::new(&workspace::Project::empty(id), None, true)
        }
    }

    /// Unsaved text in a window that nothing else leads back to.
    pub fn has_drafts(&self) -> bool {
        self.drafts && self.empty.is_some()
    }

    pub fn discard_drafts(&mut self) {
        self.drafts = false;
    }

    pub fn shows(&self, project: &workspace::Project) -> bool {
        self.entry.is_some() && self.entry == recent::Entry::project(project)
    }

    /// How well a file belongs here: to a workspace, to a near or a far folder,
    /// or not at all.
    pub fn fit(&self, path: &Path) -> usize {
        match &self.entry {
            Some(recent::Entry::Folder(folder)) if path.starts_with(folder) => {
                folder.components().count()
            }
            Some(recent::Entry::Workspace(_) | recent::Entry::Folders(_)) => {
                let holds = |project: workspace::Project| project.folder(path).is_some();
                match self.project().is_some_and(holds) {
                    true => usize::MAX,
                    false => 0,
                }
            }
            _ => 0,
        }
    }

    /// Nothing when the folder no longer exists.
    pub fn project(&self) -> Option<workspace::Project> {
        match (&self.empty, &self.entry) {
            (Some(id), _) => match &self.at {
                Some(place) => workspace::Project::empty_at(id.clone(), place),
                None => Some(workspace::Project::empty(id.clone())),
            },
            (None, Some(entry)) => {
                let mut project = workspace::Project::open(entry.paths().to_vec()).ok()?;
                project.call(&self.names);
                Some(project)
            }
            (None, None) => None,
        }
    }
}

/// `window.restoreWindows`
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Restore {
    Preserve,
    All,
    Folders,
    One,
    None,
}

impl Restore {
    pub fn read(settings: &Value) -> Self {
        match settings["window.restoreWindows"].as_str() {
            Some("preserve") => Self::Preserve,
            Some("folders") => Self::Folders,
            Some("one") => Self::One,
            Some("none") => Self::None,
            _ => Self::All,
        }
    }

    /// The windows to open again. `bare` means that nothing else was asked for.
    pub fn windows(self, bare: bool, earlier: &[Earlier]) -> Vec<Saved> {
        let all: Vec<_> = earlier.iter().flat_map(|list| &list.windows).collect();
        let last = all.len().saturating_sub(1);
        let mut found: Vec<Saved> = vec![];
        for (ix, saved) in all.into_iter().enumerate() {
            let wanted = match self {
                Self::Preserve => true,
                _ if !bare => false,
                Self::All => true,
                Self::Folders => saved.entry.is_some(),
                Self::One => ix == last,
                Self::None => false,
            };
            // Unsaved text must not get lost, whatever the settings say.
            if (wanted || saved.has_drafts())
                && !found
                    .iter()
                    .any(|old| (&old.empty, &old.entry) == (&saved.empty, &saved.entry))
            {
                found.push(saved.clone());
            }
        }
        found
    }
}

/// The windows of a process that has ended.
pub(super) struct Earlier {
    path: PathBuf,
    _lock: ProfileLock,
    pub windows: Vec<Saved>,
}

impl Earlier {
    pub fn forget(self) {
        let _ = fs::remove_file(self.path.with_extension("json"));
        drop(self._lock);
        let _ = fs::remove_file(&self.path);
    }
}

/// Where the last window was.
pub(super) fn last(earlier: &[Earlier]) -> Option<Placement> {
    earlier.last()?.windows.last()?.placement.clone()
}

pub(super) struct Store {
    dir: PathBuf,
    path: PathBuf,
    _lock: ProfileLock,
}

fn read(path: &Path) -> Vec<Saved> {
    let Ok(Value::Array(list)) = crate::jsonc::read(path, json!([])) else {
        return vec![];
    };
    list.into_iter()
        .take(MAX_WINDOWS)
        .filter_map(|item| serde_json::from_value::<Saved>(item).ok())
        .filter(Saved::valid)
        .collect()
}

/// The locks of all lists, except the one that guards a start.
fn locks(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = vec![];
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        if path.extension().is_some_and(|ext| ext == "lock")
            && path.file_stem().is_some_and(|name| name != "start")
        {
            found.push(path);
        }
    }
    Ok(found)
}

/// The locks of all running processes that have a window.
pub(super) fn running(dir: &Path) -> Vec<PathBuf> {
    let mut found = locks(dir).unwrap_or_default();
    found.retain(|path| {
        path.with_extension("json").is_file() && ProfileLock::acquire(path, "In use").is_err()
    });
    found.sort();
    found
}

/// The lock of the running process that has this window.
pub(super) fn holder(dir: &Path, number: u32) -> Option<PathBuf> {
    let mut all = running(dir).into_iter();
    all.find(|path| {
        let list = read(&path.with_extension("json"));
        list.iter().any(|saved| saved.number == number)
    })
}

/// The lock of the running process whose window was used last.
pub(super) fn latest(dir: &Path) -> Option<PathBuf> {
    nearest(dir, None)
}

/// The same, but a window with the folder of a file goes first.
pub(super) fn nearest(dir: &Path, file: Option<&Path>) -> Option<PathBuf> {
    let found = locks(dir).ok()?.into_iter().filter_map(|path| {
        let list = path.with_extension("json");
        let time = fs::metadata(&list).ok()?.modified().ok()?;
        let running = ProfileLock::acquire(&path, "In use").is_err();
        if !running {
            return None;
        }
        let windows = read(&list);
        let fits = windows
            .iter()
            .map(|saved| file.map_or(0, |file| saved.fit(file)));
        let fit = fits.max().unwrap_or(0);
        let mut places = windows.iter().filter_map(|saved| saved.placement.as_ref());
        let focused = places.any(|place| place.focused);
        Some((fit, focused, time, path))
    });
    let last = found.max_by_key(|(fit, focused, time, _)| (*fit, *focused, *time))?;
    Some(last.3)
}

impl Store {
    /// The lock of this process. Requests for it stand beside.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where another start puts files for this process.
    pub fn files(&self) -> PathBuf {
        self.path.with_extension(FILES)
    }

    /// Also returns the lists of ended processes, the latest one last.
    pub fn open(dir: &Path) -> Result<(Self, Vec<Earlier>)> {
        fs::create_dir_all(dir)?;
        // Two starts at once must not take over the same list.
        let mut tries = 0;
        let _start = loop {
            match ProfileLock::acquire(dir.join("start.lock"), "Another window is starting") {
                Ok(lock) => break lock,
                Err(error) if tries == 100 => return Err(error),
                Err(_) => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let mut earlier = vec![];
        for path in locks(dir)? {
            let Ok(lock) = ProfileLock::acquire(&path, "In use") else {
                continue;
            };
            let list = path.with_extension("json");
            let time = fs::metadata(&list).and_then(|meta| meta.modified()).ok();
            earlier.push((
                time,
                Earlier {
                    windows: read(&list),
                    path,
                    _lock: lock,
                },
            ));
        }
        earlier.sort_by_key(|(time, _)| *time);
        let path = dir.join(format!("{}.lock", window_id()));
        let store = Self {
            _lock: ProfileLock::acquire(&path, "In use").context("Cannot lock the window list")?,
            dir: dir.to_owned(),
            path,
        };
        Ok((store, earlier.into_iter().map(|(_, list)| list).collect()))
    }

    /// Whether another process has windows open. This one holds the locks of
    /// the `earlier` lists itself.
    pub fn shared(&self, earlier: &[Earlier]) -> bool {
        locks(&self.dir).is_ok_and(|found| {
            found.iter().any(|path| {
                *path != self.path
                    && earlier.iter().all(|list| list.path != *path)
                    && ProfileLock::acquire(path, "In use").is_err()
            })
        })
    }

    /// Where the windows of other running processes are.
    pub fn others(&self) -> Vec<Placement> {
        locks(&self.dir)
            .unwrap_or_default()
            .iter()
            .filter(|path| **path != self.path && ProfileLock::acquire(path, "In use").is_err())
            .flat_map(|path| read(&path.with_extension("json")))
            .filter_map(|saved| saved.placement)
            .collect()
    }

    pub fn write(&self, windows: &[Saved]) -> Result<()> {
        let path = self.path.with_extension("json");
        if windows.is_empty() {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        let first = windows.len().saturating_sub(MAX_WINDOWS);
        let bytes = serde_json::to_vec(&windows[first..])?;
        ensure!(bytes.len() <= MAX_BYTES, "The window list is too large");
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        std::io::Write::write_all(file.as_file_mut(), &bytes)?;
        crate::long_path::persist(file, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &Path, drafts: bool) -> Saved {
        Saved::new(&workspace::Project::single(path.to_owned()), None, drafts)
    }

    fn empty(id: &str, drafts: bool) -> Saved {
        Saved::new(&workspace::Project::empty(id.into()), None, drafts)
    }

    #[test]
    fn folders_keep_the_names_that_an_extension_gave_them() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        let paths = ["one", "two"].map(|name| root.join(name));
        for path in &paths {
            fs::create_dir(path)?;
        }
        let mut project = workspace::Project::open(paths.to_vec())?;
        let plain = Saved::new(&project, None, false);
        assert!(plain.names.is_empty());
        project.folders[1].name = "Second".into();
        let saved = Saved::new(&project, None, false);
        let text = serde_json::to_string(&saved)?;
        let again: Saved = serde_json::from_str(&text)?;
        let names = |saved: &Saved| {
            let folders = saved.project().unwrap().folders.into_iter();
            folders.map(|folder| folder.name).collect::<Vec<_>>()
        };
        assert_eq!(names(&again), ["one", "Second"]);
        assert!(again.shows(&project) && plain.shows(&project));
        // The names may not match when a folder is gone.
        fs::remove_dir(&paths[0])?;
        assert!(
            again
                .project()
                .is_none_or(|project| project.folders.len() == 1)
        );
        Ok(())
    }

    #[test]
    fn a_start_takes_over_the_lists_of_ended_processes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        let dir = root.join("windows");
        let (first, earlier) = Store::open(&dir)?;
        assert!(earlier.is_empty() && !first.shared(&[]));
        let list = [folder(&root, false), empty("a1", true)];
        first.write(&list)?;

        // Nothing is taken from a process that still runs.
        let (second, earlier) = Store::open(&dir)?;
        assert!(earlier.is_empty() && second.shared(&[]) && first.shared(&[]));
        second.write(&[empty("b2", false)])?;
        assert!(first.others().is_empty());
        let placed: Placement =
            serde_json::from_value(json!({"frame":[1,2,600,400],"focused":true}))?;
        second.write(&[Saved {
            placement: Some(placed.clone()),
            ..empty("b2", false)
        }])?;
        assert_eq!(first.others(), [placed]);
        assert!(second.others().is_empty());
        drop(first);
        assert!(!second.shared(&[]));
        std::thread::sleep(Duration::from_millis(20));
        second.write(&[empty("c3", false)])?;
        drop(second);

        let (third, earlier) = Store::open(&dir)?;
        assert_eq!(earlier.len(), 2);
        assert!(!third.shared(&earlier));
        assert_eq!(earlier[0].windows, list);
        assert_eq!(earlier[1].windows, [empty("c3", false)]);
        assert_eq!(earlier[0].windows[0].project().unwrap().root(), root);
        third.write(&list)?;
        earlier.into_iter().for_each(Earlier::forget);
        drop(third);
        let (_fourth, earlier) = Store::open(&dir)?;
        assert_eq!(earlier.len(), 1);
        assert_eq!(earlier[0].windows, list);
        Ok(())
    }

    #[test]
    fn damaged_entries_are_left_out() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        let path = root.join("list.json");
        let good = serde_json::to_value(folder(&root, false))?;
        fs::write(
            &path,
            json!([1, {}, {"empty":"../x"}, {"entry":{"Folder":"relative"}},
                {"entry":{"File":root}}, {"empty":"a","entry":{"Folder":root}}, good,
                {"empty":"a1","placement":{"frame":["x"]}}])
            .to_string(),
        )?;
        assert_eq!(read(&path), [folder(&root, false), empty("a1", false)]);
        fs::write(&path, "[")?;
        assert!(read(&path).is_empty());
        let gone = folder(&root.join("missing"), false);
        assert!(gone.project().is_none());
        Ok(())
    }

    #[test]
    fn settings_choose_the_windows_but_unsaved_text_always_returns() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        let list = vec![
            folder(&a, true),
            empty("text", true),
            empty("plain", false),
            folder(&b, false),
            folder(&a, false),
        ];
        let (store, _) = Store::open(tmp.path())?;
        let earlier = [Earlier {
            path: store.path.clone(),
            _lock: store._lock,
            windows: list,
        }];
        let ids = |how: Restore, bare| -> Vec<String> {
            how.windows(bare, &earlier)
                .iter()
                .map(|saved| match &saved.empty {
                    Some(id) => id.clone(),
                    None => name(&saved.entry.as_ref().unwrap().paths()[0]),
                })
                .collect()
        };
        assert_eq!(ids(Restore::All, true), ["a", "text", "plain", "b"]);
        assert_eq!(ids(Restore::All, false), ["text"]);
        assert_eq!(ids(Restore::Preserve, false), ["a", "text", "plain", "b"]);
        assert_eq!(ids(Restore::Folders, true), ["a", "text", "b"]);
        assert_eq!(ids(Restore::One, true), ["text", "a"]);
        assert_eq!(ids(Restore::None, true), ["text"]);
        assert_eq!(Restore::read(&json!({})), Restore::All);
        Ok(())
    }
}
