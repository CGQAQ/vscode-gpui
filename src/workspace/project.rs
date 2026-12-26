//! An ordered snapshot of the local folders approved for one window.
//! Live edits are planned against one snapshot and checked again before writing.
mod change;
pub use change::{FolderChange, entry as folder_entry};

use crate::remote::provided;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub folders: Vec<Folder>,
    pub file: Option<PathBuf>,
    /// Names a window without a folder, which has nothing else to go by.
    pub window: Option<String>,
    /// The other computer that such a window is connected to.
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

/// Much still looks at the first folder alone.
fn one_kind(folders: &[Folder]) -> Result<()> {
    let provided = |folder: &Folder| crate::remote::is(&folder.path);
    ensure!(
        folders.iter().all(provided) || !folders.iter().any(provided),
        "Virtual folders can't be in a workspace with folders of this computer yet."
    );
    Ok(())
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

    pub fn open(paths: Vec<PathBuf>) -> Result<Self> {
        Self::open_with(paths, |path| Ok(super::canonicalize(path)?))
    }

    // The launcher may require stricter path checks. Apply them to each
    // folder entry in a saved workspace, including paths derived from URIs.
    pub(crate) fn open_with(
        paths: Vec<PathBuf>,
        resolve: impl Fn(&Path) -> Result<PathBuf>,
    ) -> Result<Self> {
        let there = |path: &&PathBuf| crate::remote::authority(path).is_some();
        if let Some(path) = paths.iter().find(there) {
            ensure!(
                paths.len() == 1,
                "A workspace with several folders can't be on another computer yet."
            );
            ensure!(
                !is_workspace(path),
                "The workspace file {} is on another computer. Code GPUI can't open it there yet.",
                crate::remote::label(path)
            );
            // The window finds out whether it exists.
            return Ok(Self::single(path.clone()));
        }
        let mut folders = Vec::new();
        let mut seen = HashSet::new();
        let from_file = paths.len() == 1 && paths[0].is_file();
        let mut add = |path: PathBuf, alias: Option<&str>| -> Result<()> {
            // A workspace file must not lead to a stranger's computer. The
            // window asks about the paths that somebody chose.
            if from_file && let Some(host) = crate::unc::refused(&path) {
                anyhow::bail!(crate::unc::problem(&host));
            }
            // An extension says later whether its folder exists.
            let path = match crate::remote::is(&path) {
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
        let file = if from_file {
            let file = resolve(&paths[0])?;
            ensure!(
                file.extension().is_some_and(|ext| ext == "code-workspace"),
                "Choose a .code-workspace file"
            );
            let value = crate::jsonc::read(&file, serde_json::Value::Null)?;
            let entries = value["folders"]
                .as_array()
                .context("Expected a workspace folders array")?;
            for entry in entries {
                let path = if let Some(path) = entry["path"].as_str() {
                    ensure!(!path.is_empty(), "Empty workspace folder path");
                    file.parent().unwrap().join(path)
                } else {
                    let text = entry["uri"]
                        .as_str()
                        .context("Expected a folder path or file URI")?;
                    let uri = url::Url::parse(text)?;
                    let path = match uri.scheme() {
                        "file" => uri.to_file_path().ok(),
                        crate::remote::SCHEME => None,
                        _ => provided::folder(text),
                    };
                    path.context("Folders of another computer can't be in a workspace file yet")?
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
        one_kind(&folders)?;
        Ok(Self {
            folders,
            file,
            window: None,
            place: None,
        })
    }

    /// Whether no folder is open. Nothing can be listed or searched then.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// Where dialogs and terminals start. Without a folder this is a place
    /// to begin from, never one to list, watch or change.
    pub fn root(&self) -> PathBuf {
        if let Some(folder) = self.folders.first() {
            return folder.path.clone();
        }
        if let Some(place) = self.over_there() {
            return place;
        }
        self.file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| super::canonicalize(std::env::home_dir()?).ok())
            .unwrap_or_else(std::env::temp_dir)
    }

    pub fn multi(&self) -> bool {
        self.file.is_some() || self.folders.len() > 1
    }

    pub fn name(&self) -> String {
        match &self.file {
            Some(path) => format!(
                "{} (Workspace)",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ),
            None if self.multi() => "Untitled (Workspace)".into(),
            None => self.folders.first().map(shown).unwrap_or_default(),
        }
    }

    pub fn description(&self) -> String {
        if let Some(place) = &self.place {
            return crate::remote::place(place);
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

    /// The other computer that has the folder of this window.
    pub fn authority(&self) -> Option<&str> {
        match self.folders.first() {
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

    // Bind trust, installed extensions and recovery to every folder identity.
    // Preserve the existing single-folder profile exactly.
    pub fn profile(&self) -> Result<PathBuf> {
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
        fs::write(&file, r#"{"folders":[{"uri":"memfs:/a"},{"path":"."}]}"#)?;
        assert!(Project::open(vec![file]).is_err());
        assert!(Project::open(vec![at("memfs:/a"), tmp.path().to_owned()]).is_err());
        Ok(())
    }

    #[test]
    fn rejects_incomplete_or_remote_workspaces() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("test.code-workspace");
        for contents in [
            r#"{"settings":{}}"#,
            r#"{"folders":[{"path":"."},{"path":"missing"}]}"#,
            r#"{"folders":[{"uri":"vscode-remote://other/dir"}]}"#,
        ] {
            fs::write(&file, contents)?;
            assert!(Project::open(vec![file.clone()]).is_err());
        }
        Ok(())
    }
}
