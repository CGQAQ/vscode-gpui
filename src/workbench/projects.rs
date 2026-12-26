//! Project files and window-level folder changes.
mod changes;
pub(super) mod commands;
mod dropped;
mod found;
pub(super) mod from_editor;
pub(super) mod untitled;
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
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
        folders.push(workspace::folder_entry(folder, &parent)?);
    }
    let text = match &project.file {
        // Keep settings, tasks, launch configurations and other contributions.
        Some(file) => {
            let raw = std::fs::read_to_string(file)?;
            settings::updated(&raw, "folders", &Value::Array(folders))?
        }
        None => serde_json::to_string_pretty(&json!({"folders":folders}))? + "\n",
    };
    // VS Code needs the name of the computer to find the folders.
    match project.authority() {
        Some(name) => settings::updated(&text, "remoteAuthority", &json!(name)),
        None => Ok(text),
    }
}

pub(super) fn save_copy(project: &Project, mut path: PathBuf) -> Result<Project> {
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
    /// The question for the place of a workspace file.
    pub(super) fn workspace_ask(&self, project: &Project) -> Ask {
        let named = project
            .file
            .as_deref()
            .filter(|_| !untitled::is_untitled(project));
        let folder = named.and_then(Path::parent);
        let folder = folder.map_or_else(|| self.workspace_folder(), Path::to_owned);
        Ask {
            label: Some("Save".into()),
            types: vec!["code-workspace".into()],
            ..Ask::new(Kind::Save, folder)
                .title("Save Workspace")
                .name("Project.code-workspace")
        }
    }

    pub(super) fn save_project_as(
        &mut self,
        project: Project,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = self.ask_path(self.workspace_ask(&project), w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = dialog.await else {
                return;
            };
            let _ = this.update_here(cx, |app, w, cx| {
                if let Some(file) = &project.file
                    && app.index(file).is_some_and(|i| app.tabs[i].dirty())
                {
                    return app.message("warn", "Save changes to the workspace file first.", cx);
                }
                match save_copy(&project, path) {
                    // The folders are the same, so their trust is, too.
                    Ok(saved) if project == app.workspace.project => {
                        if let Err(error) = app.copy_trust(&saved) {
                            app.log(format!("Could not keep workspace trust. {error:#}"));
                        }
                        app.move_to(saved, w, cx);
                    }
                    saved => app.open_project(saved, windows::Place::Usual, w, cx),
                }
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
    fn a_saved_workspace_names_the_computer_of_its_folders() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let at = |path| crate::remote::path("ssh+box", path).unwrap();
        let project = Project::open(vec![at("/work/api"), at("/work/web")])?;
        let saved = save_copy(&project, tmp.path().join("Far"))?;
        assert_eq!(saved.folders, project.folders);
        let value = crate::jsonc::jsonc(&fs::read_to_string(saved.file.as_ref().unwrap())?)?;
        assert_eq!(
            value,
            json!({
                "folders": [
                    {"uri": "vscode-remote://ssh%2Bbox/work/api"},
                    {"uri": "vscode-remote://ssh%2Bbox/work/web"},
                ],
                "remoteAuthority": "ssh+box",
            })
        );
        let copy = save_copy(&saved, tmp.path().join("Copy"))?;
        assert_eq!(copy.folders, project.folders);
        assert_eq!(copy.authority(), Some("ssh+box"));
        Ok(())
    }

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
