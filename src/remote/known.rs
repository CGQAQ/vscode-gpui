//! What is known about the folders of other computers. A view can't wait for
//! an answer while it draws, so it gets what came last and draws again when
//! more has come.
use super::link;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub folder: bool,
    pub link: bool,
}

#[derive(Default)]
struct Folder {
    rows: Option<Arc<[Row]>>,
    /// Nothing has changed since then, as far as this app knows.
    fresh: bool,
    asked: bool,
    /// Counts how often the rows changed.
    version: u64,
    /// Why nobody can read it.
    fault: Option<String>,
}

/// What a file is protected from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub readonly: bool,
    /// Its permissions are against changes, but its owner can change them.
    pub locked: bool,
}

/// Only files that are protected from something.
static LIMITS: Mutex<BTreeMap<PathBuf, Limits>> = Mutex::new(BTreeMap::new());

fn limited() -> MutexGuard<'static, BTreeMap<PathBuf, Limits>> {
    LIMITS.lock().unwrap_or_else(|lock| lock.into_inner())
}

/// The bits as VS Code numbers them.
pub fn permits(path: &Path, bits: u64) {
    let limits = Limits {
        readonly: bits & 1 != 0,
        locked: bits & 2 != 0,
    };
    match limits == Limits::default() {
        true => limited().remove(path),
        false => limited().insert(path.to_owned(), limits),
    };
}

/// What the last answer about a file said.
pub fn limits(path: &Path) -> Limits {
    limited().get(path).copied().unwrap_or_default()
}

static FOLDERS: Mutex<Option<HashMap<PathBuf, Folder>>> = Mutex::new(None);

struct Folders(MutexGuard<'static, Option<HashMap<PathBuf, Folder>>>);

impl Folders {
    fn get(&mut self) -> &mut HashMap<PathBuf, Folder> {
        self.0.get_or_insert_default()
    }
}

fn folders() -> Folders {
    Folders(FOLDERS.lock().unwrap_or_else(|lock| lock.into_inner()))
}

/// The rows of a folder, if they have come. Otherwise this asks for them.
pub fn list(folder: &Path) -> Option<Arc<[Row]>> {
    let (rows, ask) = {
        let mut all = folders();
        let known = all.get().entry(folder.to_owned()).or_default();
        let ask = !known.fresh && !known.asked;
        known.asked |= ask;
        (known.rows.clone(), ask)
    };
    if ask && !link::to(folder).is_ok_and(|link| link.list(folder)) {
        unanswered(folder);
    }
    rows
}

/// The next look at this folder asks again.
pub fn unanswered(folder: &Path) {
    if let Some(known) = folders().get().get_mut(folder) {
        known.asked = false;
    }
}

/// Why the folder couldn't be read the last time. Says whether that is new.
pub fn failed(folder: &Path, fault: Option<String>) -> bool {
    let mut all = folders();
    let known = all.get().entry(folder.to_owned()).or_default();
    let is_new = known.fault != fault;
    known.fault = fault;
    is_new
}

pub fn fault(folder: &Path) -> Option<String> {
    folders().get().get(folder)?.fault.clone()
}

/// Changes whenever the rows do. The Explorer compares such times.
pub fn version(folder: &Path) -> Option<SystemTime> {
    let version = folders().get().get(folder)?.version;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(version))
}

/// What the folder around a path says about it. The outer option is empty as
/// long as nobody has read that folder.
pub fn row(path: &Path) -> Option<Option<Row>> {
    let name = path.file_name()?.to_str()?;
    let mut all = folders();
    if all
        .get()
        .get(path)
        .is_some_and(|folder| folder.rows.is_some())
    {
        return Some(Some(Row {
            name: name.into(),
            folder: true,
            link: false,
        }));
    }
    let known = all.get().get(path.parent()?)?;
    let rows = known.rows.as_ref()?;
    Some(rows.iter().find(|row| row.name == name).cloned())
}

/// Everything below a folder that has come so far, and whether it is a folder
/// too.
pub fn below(root: &Path) -> Vec<(PathBuf, bool)> {
    let mut all = folders();
    let all = all.get().iter();
    let known = all.filter(|(folder, _)| folder.starts_with(root));
    let known = known.filter_map(|(folder, known)| Some((folder, known.rows.as_ref()?)));
    known
        .flat_map(|(folder, rows)| {
            let row = |row: &Row| (folder.join(&row.name), row.folder);
            rows.iter().map(row).collect::<Vec<_>>()
        })
        .collect()
}

/// An answer. Says whether anybody sees a difference. Without rows, those that
/// came before stay.
pub fn arrived(folder: &Path, rows: Option<Vec<Row>>) -> bool {
    let mut all = folders();
    let known = all.get().entry(folder.to_owned()).or_default();
    known.asked = false;
    known.fresh = true;
    let rows = match (rows, &known.rows) {
        (Some(rows), _) => rows,
        (None, Some(_)) => return false,
        (None, None) => vec![],
    };
    if known.rows.as_deref() == Some(&*rows) {
        return false;
    }
    known.rows = Some(rows.into());
    known.version += 1;
    true
}

/// The rows of a folder may have changed. It keeps them until the new ones
/// have come.
pub fn outdated(folder: &Path) {
    if let Some(known) = folders().get().get_mut(folder) {
        known.fresh = false;
    }
}

/// The same for every folder below this one.
pub fn outdated_below(folder: &Path) {
    let mut all = folders();
    for (path, known) in all.get() {
        if path.starts_with(folder) {
            known.fresh = false;
        }
    }
}

/// Something else in this folder changed. Says whether the Explorer has seen it.
pub fn changed(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let mut all = folders();
    // A folder can be gone, or another one can be there now.
    if all.get().contains_key(path) {
        for (inside, known) in all.get() {
            if inside.starts_with(path) {
                known.fresh = false;
            }
        }
    }
    let around = all.get().get_mut(parent);
    around.map(|known| known.fresh = false).is_some()
}

/// Nobody shows this computer any more, or it can't answer now.
pub fn forget(authority: &str) {
    folders()
        .get()
        .retain(|path, _| super::authority(path) != Some(authority));
    limited().retain(|path, _| super::authority(path) != Some(authority));
}

/// The same for the folders of extensions.
pub fn forget_provided(key: &str) {
    folders()
        .get()
        .retain(|path, _| super::provided::key(path) != Some(key));
    limited().retain(|path, _| super::provided::key(path) != Some(key));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote;

    fn row_of(name: &str, folder: bool) -> Row {
        Row {
            name: name.into(),
            folder,
            link: false,
        }
    }

    #[test]
    fn a_folder_keeps_its_rows_until_new_ones_come() {
        let at = |text: &str| remote::path("test+known", text).unwrap();
        let folder = at("/work");
        // Nobody can answer.
        assert_eq!(list(&folder), None);
        assert_eq!(row(&at("/work/a.txt")), None);
        assert!(arrived(
            &folder,
            Some(vec![row_of("a.txt", false), row_of("src", true)])
        ));
        let first = version(&folder);
        assert_eq!(list(&folder).unwrap().len(), 2);
        assert_eq!(row(&at("/work/a.txt")), Some(Some(row_of("a.txt", false))));
        assert_eq!(row(&at("/work/b.txt")), Some(None));
        assert_eq!(row(&at("/work/src/b.txt")), None);
        assert!(!arrived(
            &folder,
            Some(vec![row_of("a.txt", false), row_of("src", true)])
        ));
        assert_eq!(version(&folder), first);

        outdated_below(&at("/"));
        assert_eq!(list(&folder).unwrap().len(), 2);
        assert!(!arrived(&folder, None));
        assert_eq!(list(&folder).unwrap().len(), 2);
        assert!(arrived(&folder, Some(vec![])));
        assert_ne!(version(&folder), first);
        assert!(changed(&at("/work/new")) && !changed(&at("/other/new")));
        assert_eq!(list(&folder).unwrap().len(), 0);
        assert_eq!(row(&folder), Some(Some(row_of("work", true))));
        permits(&folder, 3);
        assert!(limits(&folder).readonly && limits(&folder).locked);
        permits(&folder, 0);
        assert_eq!(limits(&folder), Limits::default());
        permits(&folder, 1);
        forget("test+known");
        assert_eq!(version(&folder), None);
        assert_eq!(limits(&folder), Limits::default());
    }
}
