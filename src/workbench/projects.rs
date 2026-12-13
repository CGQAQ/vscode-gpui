//! Project files and window-level folder changes.
mod changes;
use super::*;
use anyhow::{Context as _, Result, ensure};
pub(super) use changes::FolderChanges;
use workspace::Project;

fn workspace_text(project: &Project, destination: &Path) -> Result<String> {
    let parent = workspace::canonicalize(
        destination
            .parent()
            .context("Missing workspace directory")?,
    )?;
    let mut folders = Vec::new();
    for folder in &project.folders {
        let path = folder.path.strip_prefix(&parent).unwrap_or(&folder.path);
        let path = if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        };
        let mut entry = json!({"path":path.to_str().context("Workspace paths must be Unicode")?});
        if folder.name != name(&folder.path) {
            entry["name"] = json!(folder.name);
        }
        folders.push(entry);
    }
    if let Some(file) = &project.file {
        // Keep settings, tasks, launch configurations and other contributions.
        let raw = std::fs::read_to_string(file)?;
        settings::updated(&raw, "folders", &Value::Array(folders))
    } else {
        Ok(serde_json::to_string_pretty(&json!({"folders":folders}))? + "\n")
    }
}

fn save_copy(project: &Project, mut path: PathBuf) -> Result<Project> {
    if !path.extension().is_some_and(|ext| ext == "code-workspace") {
        path.as_mut_os_string().push(".code-workspace");
    }
    let text = workspace_text(project, &path)?;
    ensure!(
        text.len() <= 2 * 1024 * 1024,
        "Workspace file exceeds 2 MiB"
    );
    ensure!(
        !path.try_exists()?,
        "A workspace already exists at {}. Choose a new name.",
        path.display()
    );
    document::save(&path, &text, &Default::default(), true)?;
    Project::open(vec![path])
}

impl Workbench {
    pub(super) fn open_project(&mut self, project: Result<Project>, cx: &mut Context<Self>) {
        match project {
            Ok(project) => crate::open(
                Launch {
                    project,
                    files: vec![],
                    extensions: vec![],
                    disable_extensions: self.disable_extensions,
                },
                cx,
            ),
            Err(error) => self.message("error", format!("{error:#}"), cx),
        }
    }

    pub(super) fn save_project_as(&mut self, project: Project, cx: &mut Context<Self>) {
        let dir = project
            .file
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(&self.workspace.root);
        let dialog = cx.prompt_for_new_path(dir, Some("Project.code-workspace"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = dialog.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if let Some(file) = &project.file
                    && app.index(file).is_some_and(|i| app.tabs[i].dirty())
                {
                    return app.message("warn", "Save changes to the workspace file first.", cx);
                }
                app.open_project(save_copy(&project, path), cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn save_workspace_round_trips_paths_preserving_the_original() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        fs::create_dir(root.join("web"))?;
        fs::create_dir(root.join("api"))?;
        let project = Project::open(vec![root.join("api"), root.join("web")])?;
        let file = root.join("Demo.code-workspace");
        let saved = save_copy(&project, root.join("Demo"))?;
        assert_eq!(saved.file.as_deref(), Some(file.as_path()));
        assert_eq!(saved.folders[1].path, root.join("web"));
        let raw = fs::read_to_string(&file)?;
        assert!(raw.contains(r#""path": "api""#));
        assert!(save_copy(&project, file.clone()).is_err());
        assert_eq!(fs::read_to_string(&file)?, raw);
        let original = r#"{/* settings */"settings":{"editor.tabSize":8},"folders":[{"path":"api","name":"Backend"}],"launch":{"configurations":[]}}"#;
        fs::write(&file, original)?;
        let named = Project::open(vec![file.clone()])?;
        let copy = save_copy(&named, root.join("web/Other"))?;
        assert_eq!(copy.folders[0].path, root.join("api"));
        assert_eq!(copy.folders[0].name, "Backend");
        let text = fs::read_to_string(copy.file.unwrap())?;
        assert!(text.contains("/* settings */"));
        let value = crate::jsonc::jsonc(&text)?;
        assert_eq!(value["settings"]["editor.tabSize"], 8);
        assert_eq!(value["launch"]["configurations"], json!([]));
        assert_eq!(fs::read_to_string(file)?, original);
        Ok(())
    }
}
