//! An ordered snapshot of the folders approved for one window. They are all
//! on this computer or on one other. Extensions can provide some of those on
//! this one, or all.
//! Live edits are planned against one snapshot and checked again before writing.
mod change;
use change::plain;
pub use change::{FolderChange, entry as folder_entry};

use crate::{
    disk::kept,
    remote::{self, provided},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub path: PathBuf,
    pub name: String,
}

impl Folder {
    /// Whether an extension provides it.
    pub fn is_provided(&self) -> bool {
        provided::key(&self.path).is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub folders: Vec<Folder>,
    pub file: Option<PathBuf>,
    /// Names a window without a folder, which has nothing else to go by.
    pub window: Option<String>,
    /// The other computer that a window without a folder is connected to.
    pub place: Option<String>,
}

/// Characters with a meaning in a glob stand for themselves in brackets.
pub fn escape_glob(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '?' | '*' | '[' | ']' | '{' | '}' => escaped.extend(['[', c, ']']),
            _ => escaped.push(c),
        }
    }
    escaped
}

pub fn is_workspace(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "code-workspace")
}

/// The name of a folder, together with the name of its computer or place if
/// an extension knows one.
fn shown(folder: &Folder) -> String {
    let place = match crate::remote::authority(&folder.path) {
        Some(authority) => crate::remote::called(authority),
        None => provided::called(&folder.path),
    };
    match place {
        Some(place) => format!("{} [{place}]", folder.name),
        None => folder.name.clone(),
    }
}

/// A window has a way to one computer at most. `place` is the one that the
/// workspace names.
fn one_kind(folders: &[Folder], place: Option<&str>) -> Result<()> {
    let is_provided = |folder: &&Folder| provided::scheme(&folder.path).is_some();
    let provided = folders.iter().any(|folder| is_provided(&folder));
    let mut computers = folders
        .iter()
        .filter(|folder| !is_provided(folder))
        .map(|folder| remote::authority(&folder.path));
    let first = place.or_else(|| computers.clone().next().flatten());
    ensure!(
        !provided || first.is_none(),
        "Virtual folders can't be in a workspace with folders of another computer yet."
    );
    let same = |one: Option<&str>| match (first, one) {
        (Some(first), Some(one)) => first.eq_ignore_ascii_case(one),
        (first, one) => first.is_none() && one.is_none(),
    };
    ensure!(
        computers.all(same),
        "All folders of a workspace must be on the same computer."
    );
    Ok(())
}

/// The computer that has a workspace file, if it isn't this one.
fn elsewhere(file: &Path) -> Option<&str> {
    remote::authority(file).filter(|_| is_workspace(file))
}

fn basename(path: &Path) -> String {
    if crate::remote::is(path) {
        return crate::remote::name(path);
    }
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Project {
    /// A window that shows no folder.
    pub fn empty(window: String) -> Self {
        Self {
            folders: vec![],
            file: None,
            window: Some(window),
            place: None,
        }
    }

    /// A window without a folder that shows files of another computer.
    pub fn empty_at(window: String, authority: &str) -> Option<Self> {
        crate::remote::path(authority, "/")?;
        Some(Self {
            place: Some(authority.into()),
            ..Self::empty(window)
        })
    }

    pub fn single(path: PathBuf) -> Self {
        let path = super::normalize(path);
        Self {
            folders: vec![Folder {
                name: basename(&path),
                path,
            }],
            file: None,
            window: None,
            place: None,
        }
    }

    /// The names of the folders, if any isn't the one of its path.
    pub fn own_names(&self) -> Vec<String> {
        let mut folders = self.folders.iter();
        match folders.any(|folder| folder.name != basename(&folder.path)) {
            true => self.folders.iter().map(|f| f.name.clone()).collect(),
            false => vec![],
        }
    }

    /// Give the folders these names, one for each.
    pub fn call(&mut self, names: &[String]) {
        if names.len() == self.folders.len() {
            for (folder, name) in self.folders.iter_mut().zip(names) {
                folder.name.clone_from(name);
            }
        }
    }

    pub fn open(paths: Vec<PathBuf>) -> Result<Self> {
        Self::open_with(paths, |path| Ok(super::canonicalize(path)?))
    }

    // The launcher may require stricter path checks. Apply them to each
    // folder entry in a saved workspace, including paths derived from URIs.
    pub(crate) fn open_with(
        paths: Vec<PathBuf>,
        resolve: impl Fn(&Path) -> Result<PathBuf>,
    ) -> Result<Self> {
        let there = |path: &&PathBuf| elsewhere(path).is_some();
        if let Some(path) = paths.iter().find(there).filter(|_| paths.len() > 1) {
            anyhow::bail!("Expected a folder at {}", remote::label(path));
        }
        let mut folders = Vec::new();
        let mut seen = HashSet::new();
        let computer = paths.first().and_then(|path| elsewhere(path));
        let computer = computer.map(str::to_owned);
        let from_file = computer.is_some() || (paths.len() == 1 && paths[0].is_file());
        let mut add = |path: PathBuf, alias: Option<&str>| -> Result<()> {
            // A workspace file must not lead to a stranger's computer. The
            // window asks about the paths that somebody chose.
            if from_file && let Some(host) = crate::unc::refused(&path) {
                anyhow::bail!(crate::unc::problem(&host));
            }
            // The window finds out later whether a folder exists elsewhere.
            let path = match remote::is(&path) {
                true => path,
                false => {
                    let path = resolve(&path)
                        .with_context(|| format!("Cannot open folder {}", path.display()))?;
                    ensure!(path.is_dir(), "Expected a folder at {}", path.display());
                    path
                }
            };
            if seen.insert(path.clone()) {
                let name = alias
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map_or_else(|| basename(&path), str::to_owned);
                ensure!(
                    !name.chars().any(char::is_control),
                    "Invalid workspace folder name"
                );
                folders.push(Folder { path, name });
            }
            Ok(())
        };
        let mut place = None;
        let file = if from_file {
            let file = match computer {
                Some(_) => paths[0].clone(),
                None => resolve(&paths[0])?,
            };
            ensure!(
                file.extension().is_some_and(|ext| ext == "code-workspace"),
                "Choose a .code-workspace file"
            );
            let value = match (&computer, kept::text(&file)) {
                (None, _) => crate::jsonc::read(&file, serde_json::Value::Null)?,
                (_, Some(text)) => crate::jsonc::jsonc(&text?)?,
                // The window looks for the folders as soon as it is connected.
                (place, None) => {
                    return Ok(Self {
                        folders,
                        place: place.clone(),
                        file: Some(file),
                        window: None,
                    });
                }
            };
            let entries = value["folders"]
                .as_array()
                .context("Expected a workspace folders array")?;
            // The computer with the file has the folders, too.
            place = computer.or_else(|| value["remoteAuthority"].as_str().map(str::to_owned));
            place = place.filter(|place| !place.is_empty());
            if let Some(place) = &place {
                ensure!(
                    remote::path(place, "/").is_some(),
                    "Invalid name of a computer: {place}"
                );
            }
            for entry in entries {
                let path = if let Some(path) = entry["path"].as_str() {
                    ensure!(!path.is_empty(), "Empty workspace folder path");
                    remote::resolve(file.parent().unwrap(), path)
                        .with_context(|| format!("Invalid workspace folder path {path}"))?
                } else {
                    let text = entry["uri"]
                        .as_str()
                        .context("Expected a folder path or file URI")?;
                    let uri = url::Url::parse(text)?;
                    let path = match uri.scheme() {
                        "file" => uri.to_file_path().ok(),
                        _ => provided::folder(text),
                    };
                    path.with_context(|| format!("Invalid address {text}"))?
                };
                add(path, entry["name"].as_str())?;
            }
            Some(file)
        } else {
            for path in paths {
                add(path, None)?;
            }
            None
        };
        ensure!(
            !folders.is_empty() || file.is_some(),
            "Choose at least one workspace folder"
        );
        one_kind(&folders, place.as_deref())?;
        Ok(Self {
            place: place.filter(|_| folders.is_empty()),
            folders,
            file,
            window: None,
        })
    }

    /// What the file of this workspace has now, if it names other folders.
    pub fn renewed(&self) -> Option<Self> {
        let file = self.file.as_ref()?;
        // Without an answer from there nothing is known.
        if elsewhere(file).is_some() && kept::text(file).is_none() {
            return None;
        }
        let now = Self::open(vec![file.clone()]).ok()?;
        (now != plain(self)).then_some(now)
    }

    /// Whether no folder is open. Nothing can be listed or searched then.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// The folder that stands for the window: the first one that no extension
    /// provides. Programs start there, and it decides what the window can do.
    pub fn main(&self) -> Option<&Folder> {
        self.folders.get(self.main_index())
    }

    pub fn main_index(&self) -> usize {
        let main = self.folders.iter().position(|folder| !folder.is_provided());
        main.unwrap_or(0)
    }

    /// Whether an extension provides some of the folders, or all.
    pub fn has_provided(&self) -> bool {
        self.folders.iter().any(Folder::is_provided)
    }

    /// The folders with files on a disk, here or on another computer, and
    /// their places in the list.
    pub fn on_disks(&self) -> impl Iterator<Item = (usize, &Folder)> {
        let folders = self.folders.iter().enumerate();
        folders.filter(|(_, folder)| !folder.is_provided())
    }

    /// The folders that tasks are for. Beside folders on a disk, where
    /// programs run, those of extensions have none.
    pub fn with_tasks(&self) -> impl Iterator<Item = (usize, &Folder)> {
        let all = self.on_disks().next().is_none();
        let folders = self.folders.iter().enumerate();
        folders.filter(move |(_, folder)| all || !folder.is_provided())
    }

    /// Where dialogs and terminals start. Without a folder this is a place
    /// to begin from, never one to list, watch or change.
    pub fn root(&self) -> PathBuf {
        if let Some(folder) = self.main() {
            return folder.path.clone();
        }
        let beside = self.file.as_deref().and_then(Path::parent);
        let beside = beside.map(Path::to_owned);
        if let Some(place) = self.over_there() {
            return beside.filter(|path| remote::is(path)).unwrap_or(place);
        }
        beside
            .or_else(|| super::canonicalize(std::env::home_dir()?).ok())
            .unwrap_or_else(std::env::temp_dir)
    }

    pub fn multi(&self) -> bool {
        self.file.is_some() || self.folders.len() > 1
    }

    pub fn name(&self) -> String {
        match &self.file {
            Some(path) => {
                let name = format!("{} (Workspace)", self.short_name());
                match elsewhere(path).and_then(remote::called) {
                    Some(place) => format!("{name} [{place}]"),
                    None => name,
                }
            }
            None if self.multi() => format!("{} (Workspace)", self.short_name()),
            None => self.folders.first().map(shown).unwrap_or_default(),
        }
    }

    /// The name alone, without what kind of thing it is and where.
    pub fn short_name(&self) -> String {
        match &self.file {
            Some(path) => path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            None if self.multi() => "Untitled".into(),
            None => (self.folders.first())
                .map(|folder| folder.name.clone())
                .unwrap_or_default(),
        }
    }

    pub fn description(&self) -> String {
        if let (Some(place), None) = (&self.place, &self.file) {
            return remote::place(place);
        }
        if self.window.is_some() {
            return "Windows without a folder".into();
        }
        self.file
            .iter()
            .chain(self.folders.iter().map(|f| &f.path))
            .map(|p| provided::label(p).unwrap_or_else(|| crate::remote::label(p)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The other computer that has the folders of this window.
    pub fn authority(&self) -> Option<&str> {
        match self.main() {
            Some(folder) => crate::remote::authority(&folder.path),
            None => self.place.as_deref(),
        }
    }

    /// Everything on the computer of a window without a folder.
    fn over_there(&self) -> Option<PathBuf> {
        crate::remote::path(self.place.as_deref()?, "/")
    }

    pub fn folder(&self, path: &Path) -> Option<&Folder> {
        self.folders
            .iter()
            .filter(|f| path.starts_with(&f.path))
            .max_by_key(|f| f.path.as_os_str().len())
    }

    pub fn is_root(&self, path: &Path) -> bool {
        self.folders.iter().any(|f| f.path == path)
    }

    /// Where a terminal starts. Without a folder, that is the home folder.
    pub fn shell_folder(&self, index: usize) -> Option<Folder> {
        if self.is_empty() {
            return Some(Folder {
                name: String::new(),
                path: self.root(),
            });
        }
        self.folders.get(index).cloned()
    }

    pub fn relative(&self, path: &Path) -> PathBuf {
        let Some(folder) = self.folder(path) else {
            return match crate::remote::is(path) {
                true => crate::remote::label(path).into(),
                false => path.to_owned(),
            };
        };
        let rel = path.strip_prefix(&folder.path).unwrap();
        if !self.multi() {
            // Windows reads both separators, and people see the one from there.
            return match crate::remote::is(path) {
                true => crate::remote::below(&folder.path, path).map_or(rel.into(), PathBuf::from),
                false => rel.to_owned(),
            };
        }
        if rel.as_os_str().is_empty() {
            return folder.name.clone().into();
        }
        PathBuf::from(&folder.name).join(rel)
    }

    /// What to write into a field of the Search view to name this place. The
    /// only root of a workspace needs no pattern.
    pub fn search_pattern(&self, path: &Path) -> String {
        let named = |folder: &Folder| {
            let same = |other: &&Folder| other.name == folder.name;
            self.folders.iter().filter(same).count() == 1
        };
        let text = match self.folder(path) {
            Some(folder) if !self.multi() || named(folder) => {
                let short = self.relative(path);
                match short.as_os_str().is_empty() {
                    true => return String::new(),
                    false => format!("./{}", short.to_string_lossy()),
                }
            }
            _ => crate::remote::label(path),
        };
        escape_glob(&match cfg!(windows) {
            true => text.replace('\\', "/"),
            false => text,
        })
    }

    /// What belongs to this window, such as its extensions and its session.
    pub fn profile(&self) -> Result<PathBuf> {
        match &self.file {
            // The window knows its folders later, and stays the same then.
            Some(file) if elsewhere(file).is_some() => crate::installed::for_workspace(file),
            _ => self.identity(),
        }
    }

    // Bind trust, installed extensions and recovery to every folder identity.
    // Preserve the existing single-folder profile exactly.
    pub fn identity(&self) -> Result<PathBuf> {
        let primary = match (self.folders.first(), self.over_there()) {
            (Some(folder), _) => crate::installed::for_workspace(&folder.path)?,
            (None, Some(place)) => crate::installed::for_workspace(&place)?,
            (None, None) => crate::installed::without_folder()?,
        };
        if !self.multi() {
            return Ok(primary);
        }
        let mut key = Sha256::new();
        key.update(b"workspace-v1\0");
        key.update(
            self.file
                .as_deref()
                .unwrap_or(Path::new(""))
                .as_os_str()
                .as_encoded_bytes(),
        );
        for folder in &self.folders {
            key.update([0]);
            key.update(folder.name.as_bytes());
            key.update([0]);
            let profile = crate::installed::for_workspace(&folder.path)?;
            key.update(profile.file_name().unwrap().as_encoded_bytes());
        }
        Ok(primary.with_file_name(format!("{:x}", key.finalize())))
    }

    /// Where the window's tabs and unsaved text are kept. Windows without a
    /// folder share their extensions, but each has tabs of its own.
    pub fn session(&self) -> Result<PathBuf> {
        let profile = self.profile()?;
        Ok(match &self.window {
            Some(window) => {
                ensure!(
                    window.chars().all(|c| c.is_ascii_alphanumeric()),
                    "Invalid window name"
                );
                profile.with_file_name(format!("empty-window-{window}.session"))
            }
            None => profile.with_extension("session"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{
        Workspace, list_files,
        search::{self, Query},
    };
    use std::fs;

    #[test]
    fn windows_without_a_folder_share_extensions_but_not_tabs() -> Result<()> {
        let first = Project::empty("a1".into());
        let second = Project::empty("b2".into());
        assert!(first.is_empty() && !first.multi() && first.name().is_empty());
        assert_eq!(first.profile()?, second.profile()?);
        assert_ne!(first.session()?, second.session()?);
        assert!(Project::empty("../x".into()).session().is_err());
        assert!(first.root().is_dir());
        assert!(!first.is_root(&first.root()));

        // A saved workspace may have lost its last folder.
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("None.code-workspace");
        fs::write(&file, r#"{"folders":[]}"#)?;
        let saved = Project::open(vec![file])?;
        assert!(saved.is_empty() && saved.multi());
        assert_eq!(saved.name(), "None (Workspace)");
        assert_ne!(saved.profile()?, first.profile()?);
        assert!(Workspace::from_project(saved).rows().is_empty());
        Ok(())
    }

    #[test]
    fn a_workspace_file_of_another_computer_names_folders_beside_it() -> Result<()> {
        let at = |path| remote::path("ssh+files", path).unwrap();
        let file = at("/work/Team.code-workspace");
        let early = Project::open(vec![file.clone()])?;
        assert!(early.folders.is_empty());
        assert_eq!(early.authority(), Some("ssh+files"));
        assert_eq!((early.file.as_ref(), early.renewed()), (Some(&file), None));
        assert_eq!(early.root(), at("/work"));

        let folders =
            r#"{"path":"api"},{"path":"../other/","name":"O"},{"path":"/srv"},{"path":"."}"#;
        kept::has(
            &file,
            &format!(r#"{{"folders":[{folders},{{"uri":"vscode-remote://ssh%2Bfiles/x"}}]}}"#),
        );
        let now = early.renewed().unwrap();
        let found: Vec<_> = now.folders.iter().map(|folder| &folder.path).collect();
        let expected = ["/work/api", "/other", "/srv", "/work", "/x"].map(at);
        assert_eq!(found, expected.iter().collect::<Vec<_>>());
        assert_eq!(
            (now.folders[1].name.as_str(), now.folders[3].name.as_str()),
            ("O", "work")
        );
        assert_eq!((now.short_name().as_str(), now.renewed()), ("Team", None));
        // The window stays the same, but trust is about the folders.
        assert_eq!(now.profile()?, early.profile()?);
        assert_ne!(now.identity()?, early.identity()?);

        assert!(Project::open(vec![file.clone(), at("/x")]).is_err());
        for wrong in ["vscode-remote://ssh%2Bother/x", "file:///c:/x", "memfs:/x"] {
            let text = format!(r#"{{"folders":[{{"path":"api"}},{{"uri":"{wrong}"}}]}}"#);
            kept::has(&file, &text);
            assert!(Project::open(vec![file.clone()]).is_err(), "{wrong}");
        }
        assert_eq!(now.renewed(), None);
        Ok(())
    }

    #[test]
    fn a_workspace_here_has_folders_of_one_other_computer() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("Far.code-workspace");
        let open = |text: &str| {
            fs::write(&file, text)?;
            Project::open(vec![file.clone()])
        };
        let at = |path| remote::path("ssh+box", path).unwrap();
        let first = r#"{"uri":"vscode-remote://ssh%2Bbox/work/api"}"#;
        let second = r#"{"uri":"vscode-remote://ssh%2Bbox/work/web","name":"Web"}"#;
        let named = r#""remoteAuthority":"ssh+box""#;
        // Other programs need the name of the computer. Here the folders tell.
        for more in [format!(",{named}"), String::new()] {
            let project = open(&format!(r#"{{"folders":[{first},{second}]{more}}}"#))?;
            let paths: Vec<_> = project.folders.iter().map(|folder| &folder.path).collect();
            assert_eq!(paths, [&at("/work/api"), &at("/work/web")]);
            assert_eq!(project.folders[1].name, "Web");
            assert_eq!(
                (project.authority(), &project.place),
                (Some("ssh+box"), &None)
            );
            assert_eq!(project.name(), "Far (Workspace)");
            assert_eq!(
                project.relative(&at("/work/web/a.txt")),
                Path::new("Web").join("a.txt")
            );
        }
        let none = open(&format!(r#"{{"folders":[],{named}}}"#))?;
        assert_eq!((none.authority(), none.root()), (Some("ssh+box"), at("/")));
        assert!(none.multi() && none.is_empty());
        assert!(none.description().ends_with("Far.code-workspace"));
        let other = r#"{"uri":"vscode-remote://ssh%2Bother/work"}"#;
        for (folders, more) in [
            (format!("{first},{other}"), ""),
            (format!(r#"{first},{{"path":"."}}"#), ""),
            (format!(r#"{{"path":"."}},{first}"#), ""),
            (format!(r#"{first},{{"uri":"memfs:/a"}}"#), ""),
            (other.into(), r#","remoteAuthority":"ssh+box""#),
            (r#"{"path":"."}"#.into(), r#","remoteAuthority":"ssh+box""#),
            (String::new(), r#","remoteAuthority":"no name""#),
        ] {
            let text = format!(r#"{{"folders":[{folders}]{more}}}"#);
            assert!(open(&text).is_err(), "{text}");
        }
        let both = Project::open(vec![at("/work/api"), at("/work/web")])?;
        assert_eq!((both.folders.len(), both.authority()), (2, Some("ssh+box")));
        assert!(Project::open(vec![at("/work"), tmp.path().into()]).is_err());
        assert_eq!(
            Project::open(vec![at("/work")])?,
            Project::single(at("/work"))
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn project_and_documents_share_the_host_file_uri_spelling() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("My Project #1");
        fs::create_dir(&folder)?;
        fs::write(folder.join("File.ts"), "hello")?;
        let project = Project::open(vec![folder.canonicalize()?])?;
        let root = &project.folders[0].path;
        let expected = root.join("File.ts");
        let file = crate::workspace::canonicalize(folder.join("File.ts"))?;
        assert_eq!(file.as_os_str(), expected.as_os_str());
        let save_as = crate::workspace::normalize(folder.canonicalize()?.join("New.ts"));
        assert_eq!(save_as.as_os_str(), root.join("New.ts").as_os_str());
        let name = file.to_str().unwrap();
        assert!(name.as_bytes()[0].is_ascii_lowercase());
        let url = url::Url::from_file_path(&file).unwrap();
        assert_eq!(url.host(), None);
        assert_eq!(url.to_file_path().unwrap(), file);
        Ok(())
    }

    #[test]
    fn named_nested_folders_have_distinct_rows_and_one_search_hit_per_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = crate::workspace::canonicalize(tmp.path())?;
        let inner = base.join("api/lib");
        let other = base.join("web");
        fs::create_dir_all(&inner)?;
        fs::create_dir(&other)?;
        let file = base.join("Sample.code-workspace");
        fs::write(
            &file,
            format!(
                r#"{{ // folders in UI order
            "folders":[{{"path":"api","name":"API"}},{{"path":"api/lib","name":"Shared"}},
                       {{"uri":"{}"}},{{"path":"./web"}},],
        }}"#,
                url::Url::from_directory_path(&other).unwrap()
            ),
        )?;
        for path in [base.join("api"), inner.clone(), other.clone()] {
            fs::write(path.join("index.ts"), "hello")?;
        }
        let project = Project::open(vec![file])?;
        assert_eq!(project.name(), "Sample (Workspace)");
        assert_eq!(project.folders.len(), 3);
        assert_eq!(
            project.relative(&inner.join("index.ts")),
            Path::new("Shared/index.ts")
        );
        assert_eq!(list_files(&project, &Default::default()).len(), 3);
        let result = search::find_all(
            &project,
            &Default::default(),
            &Query {
                term: "hello".into(),
                include: "index.ts".into(),
                ..Default::default()
            },
            &Default::default(),
            |_| Default::default(),
            || false,
        )?;
        assert_eq!(result.hits.len(), 3);
        let mut ws = Workspace::from_project(project);
        assert_eq!(ws.rows().len(), 6);
        ws.collapse_all();
        assert_eq!(ws.rows().len(), 3);
        ws.reveal(&inner.join("index.ts"));
        assert_eq!(ws.rows().len(), 4);
        assert_eq!(ws.rows()[2].path, inner.join("index.ts"));
        Ok(())
    }

    #[test]
    fn changes_to_any_folder_invalidate_trust_and_recovery_identity() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let primary = tmp.path().join("first");
        let other = tmp.path().join("second");
        fs::create_dir(&primary)?;
        fs::create_dir(&other)?;
        let project = Project::open(vec![primary.clone(), other.clone()])?;
        let key = project.profile()?;
        let single = Project::open(vec![primary.clone()])?;
        assert_eq!(
            single.profile()?,
            crate::installed::for_workspace(&primary)?
        );
        assert_ne!(key, single.profile()?);
        fs::rename(&other, tmp.path().join("old"))?;
        fs::create_dir(&other)?;
        assert_ne!(key, project.profile()?);
        Ok(())
    }

    #[test]
    fn restricted_folder_resolution_applies_to_workspace_paths_and_uris() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let config = tmp.path().join("demo.code-workspace");
        let blocked = tmp.path().join("blocked");
        fs::create_dir(&blocked)?;
        let uri = url::Url::from_file_path(&blocked).unwrap();
        for entry in [
            serde_json::json!({"path":"blocked"}),
            serde_json::json!({"uri":uri.as_str()}),
        ] {
            fs::write(&config, serde_json::json!({"folders":[entry]}).to_string())?;
            let err = Project::open_with(vec![config.clone()], |path| {
                ensure!(
                    path.file_name().is_none_or(|name| name != "blocked"),
                    "folder operation denied"
                );
                Ok(super::super::canonicalize(path)?)
            })
            .unwrap_err();
            assert!(format!("{err:#}").contains("folder operation denied"));
        }
        Ok(())
    }

    #[test]
    fn a_workspace_can_have_folders_of_extensions() -> Result<()> {
        let at = |uri| provided::folder(uri).unwrap();
        let single = Project::open(vec![at("memfs:/")])?;
        assert_eq!((single.name(), single.authority()), ("/".into(), None));
        assert_eq!(single.description(), "memfs:/");
        assert!(!single.multi() && single.root() == at("memfs:/"));
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("test.code-workspace");
        fs::write(
            &file,
            r#"{"folders":[{"uri":"memfs:/a%20b"},{"uri":"zip://x/y","name":"Z"}]}"#,
        )?;
        let several = Project::open(vec![file.clone()])?;
        let names: Vec<_> = several.folders.iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, ["a b", "Z"]);
        assert_eq!(several.folders[1].path, at("zip://x/y"));
        assert!(several.main().is_some_and(Folder::is_provided));
        assert_eq!((several.main_index(), several.on_disks().count()), (0, 0));
        Ok(())
    }

    #[test]
    fn folders_of_extensions_can_be_beside_those_of_this_computer() -> Result<()> {
        let at = |uri| provided::folder(uri).unwrap();
        let tmp = tempfile::tempdir()?;
        let here = super::super::canonicalize(tmp.path())?;
        let file = here.join("test.code-workspace");
        fs::write(&file, r#"{"folders":[{"uri":"memfs:/a"},{"path":"."}]}"#)?;
        let opened = Project::open(vec![file.clone()])?;
        let plain = Project::open(vec![at("memfs:/a"), here.clone()])?;
        for project in [opened, plain] {
            // The one on a disk stands for the window, wherever it is.
            assert_eq!((project.root(), project.main_index()), (here.clone(), 1));
            assert_eq!(project.authority(), None);
            assert!(project.has_provided());
            let disks: Vec<_> = project.on_disks().map(|(index, _)| index).collect();
            assert_eq!(disks, [1]);
        }
        // Those of another computer stay among themselves.
        let far = r#"{"folders":[{"uri":"memfs:/a"},{"uri":"vscode-remote://ssh+box/b"}]}"#;
        fs::write(&file, far)?;
        let error = Project::open(vec![file]).unwrap_err().to_string();
        assert!(error.contains("folders of another computer"), "{error}");
        Ok(())
    }

    #[test]
    fn names_that_are_not_those_of_the_paths_can_be_kept() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let here = super::super::canonicalize(tmp.path())?;
        let far = provided::folder("memfs:/a").unwrap();
        let mut project = Project::open(vec![here, far])?;
        assert_eq!(project.own_names(), Vec::<String>::new());
        project.folders[1].name = "Memory".into();
        let names = project.own_names();
        project.folders[1].name = "a".into();
        project.call(&names[..1]);
        assert_eq!(project.folders[1].name, "a");
        project.call(&names);
        assert_eq!(project.folders[1].name, "Memory");
        Ok(())
    }

    #[test]
    fn rejects_incomplete_workspaces() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("test.code-workspace");
        for contents in [
            r#"{"settings":{}}"#,
            r#"{"folders":[{"path":"."},{"path":"missing"}]}"#,
            r#"{"folders":[{"uri":"vscode-remote:///dir"}]}"#,
            r#"{"folders":[{"uri":"vscode-remote://box/dir"},{"path":"."}]}"#,
            r#"{"folders":[{"uri":"vscode-remote://box/dir"},{"uri":"vscode-remote://other/dir"}]}"#,
        ] {
            fs::write(&file, contents)?;
            assert!(Project::open(vec![file.clone()]).is_err());
        }
        Ok(())
    }
}
