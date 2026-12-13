//! An ordered snapshot of the local folders approved for one window.
//! Live edits are planned against one snapshot and checked again before writing.
mod change;
pub use change::FolderChange;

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
}

fn basename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Project {
    pub fn single(path: PathBuf) -> Self {
        let path = super::normalize(path);
        Self {
            folders: vec![Folder {
                name: basename(&path),
                path,
            }],
            file: None,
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
        let mut folders = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |path: PathBuf, alias: Option<&str>| -> Result<()> {
            let path =
                resolve(&path).with_context(|| format!("Cannot open folder {}", path.display()))?;
            ensure!(path.is_dir(), "Expected a folder at {}", path.display());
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
        let file = if paths.len() == 1 && paths[0].is_file() {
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
                    let uri = url::Url::parse(
                        entry["uri"]
                            .as_str()
                            .context("Expected a folder path or file URI")?,
                    )?;
                    uri.to_file_path()
                        .map_err(|_| anyhow::anyhow!("Only local file URIs are supported"))?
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
        ensure!(!folders.is_empty(), "Choose at least one workspace folder");
        Ok(Self { folders, file })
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
            None => self.folders[0].name.clone(),
        }
    }

    pub fn description(&self) -> String {
        self.file
            .iter()
            .chain(self.folders.iter().map(|f| &f.path))
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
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

    pub fn relative(&self, path: &Path) -> PathBuf {
        let Some(folder) = self.folder(path) else {
            return path.to_owned();
        };
        let rel = path.strip_prefix(&folder.path).unwrap();
        if !self.multi() {
            return rel.to_owned();
        }
        if rel.as_os_str().is_empty() {
            return folder.name.clone().into();
        }
        PathBuf::from(&folder.name).join(rel)
    }

    // Bind trust, installed extensions and recovery to every folder identity.
    // Preserve the existing single-folder profile exactly.
    pub fn profile(&self) -> Result<PathBuf> {
        let primary = crate::installed::for_workspace(&self.folders[0].path)?;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{
        Workspace, list_files,
        search::{self, Query},
    };
    use std::fs;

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
                include: "./index.ts".into(),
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
    fn rejects_incomplete_or_remote_workspaces() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("test.code-workspace");
        for contents in [
            r#"{"folders":[]}"#,
            r#"{"folders":[{"path":"."},{"path":"missing"}]}"#,
            r#"{"folders":[{"uri":"vscode-remote://other/dir"}]}"#,
        ] {
            fs::write(&file, contents)?;
            assert!(Project::open(vec![file.clone()]).is_err());
        }
        Ok(())
    }
}
