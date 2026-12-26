//! Workspace files that nobody has given a name yet. They are in the folder
//! of the profile until the user saves or discards them.
use super::*;
use std::fs;

const FOLDER: &str = "Workspaces";
const FILE: &str = "Untitled.code-workspace";

/// Whether a workspace has no place of its own yet.
pub(in crate::workbench) fn is_untitled(project: &Project) -> bool {
    let place = |file: &PathBuf| {
        let window = file.parent()?;
        let id = window.file_name()?.to_str()?;
        let known = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
        Some(known && file.ends_with(FILE) && window.parent()?.ends_with(FOLDER))
    };
    project.file.as_ref().and_then(place) == Some(true)
}

/// What a folder says in its settings, for the workspace that it goes into.
fn folder_settings(project: &Project) -> Value {
    match project.folders.as_slice() {
        [folder] if project.file.is_none() => {
            let path = folder.path.join(".vscode").join("settings.json");
            if !crate::remote::is(&path) {
                return crate::jsonc::read(&path, Value::Null).unwrap_or_default();
            }
            let text = crate::disk::kept::text(&path).and_then(Result::ok);
            let found = text.map(|text| crate::jsonc::found(&text, &path, Value::Null).0);
            found.unwrap_or_default()
        }
        _ => Value::Null,
    }
}

pub(super) fn copy(home: &Path, project: &Project) -> Result<Project> {
    let folder = home.join(FOLDER).join(windows::window_id());
    fs::create_dir_all(&folder)?;
    let file = folder.join(FILE);
    let mut text = workspace_text(project, &file)?;
    let settings = folder_settings(project);
    if settings.as_object().is_some_and(|map| !map.is_empty()) {
        // Nobody has written this text by hand yet.
        let mut whole: Value = serde_json::from_str(&text)?;
        whole["settings"] = settings;
        text = serde_json::to_string_pretty(&whole)? + "\n";
    }
    document::save(&file, &text, &Default::default(), true)?;
    Project::open(vec![file])
}

/// Forgets a workspace that the user does not want to keep.
pub(in crate::workbench) fn discard(home: &Path, project: &Project) -> Result<()> {
    ensure!(is_untitled(project), "This workspace has a name");
    let folder = project.file.as_deref().and_then(Path::parent);
    let folder = folder.context("Missing workspace directory")?;
    ensure!(
        folder.parent() == Some(&*workspace::canonicalize(home.join(FOLDER))?),
        "This workspace belongs to another profile"
    );
    fs::remove_file(folder.join(FILE))?;
    // Something else in there is not ours.
    let _ = fs::remove_dir(folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_has_the_folders_and_the_settings() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let [home, one, two] = ["home", "one", "two"].map(|name| dir.path().join(name));
        fs::create_dir_all(one.join(".vscode"))?;
        fs::create_dir(&two)?;
        fs::write(
            one.join(".vscode/settings.json"),
            "{\n  // Two\n  \"editor.tabSize\": 2\n}",
        )?;
        let single = Project::open(vec![one.clone()])?;
        let first = copy(&home, &single)?;
        assert_eq!(first.folders, single.folders);
        assert_eq!(first.name(), "Untitled (Workspace)");
        let read =
            |project: &Project| crate::jsonc::read(project.file.as_ref().unwrap(), Value::Null);
        assert_eq!(read(&first)?["settings"], json!({"editor.tabSize": 2}));
        // A copy of the copy is another workspace.
        let second = copy(&home, &first)?;
        assert_ne!(first.file, second.file);
        assert_eq!(read(&second)?["settings"], json!({"editor.tabSize": 2}));
        let both = copy(&home, &Project::open(vec![one, two])?)?;
        assert_eq!(both.folders.len(), 2);
        assert!(read(&both)?["settings"].is_null());
        Ok(())
    }

    #[test]
    fn only_a_workspace_without_a_name_goes_away() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let [home, folder] = ["home", "folder"].map(|name| dir.path().join(name));
        fs::create_dir(&folder)?;
        let project = Project::open(vec![folder.clone()])?;
        let untitled = copy(&home, &project)?;
        let saved = save_copy(&untitled, folder.join("Untitled"))?;
        assert!(is_untitled(&untitled));
        assert!(!is_untitled(&saved) && !is_untitled(&project));
        assert!(discard(&home, &saved).is_err());
        assert!(discard(&folder, &untitled).is_err());
        assert!(untitled.file.as_ref().unwrap().exists());
        discard(&home, &untitled)?;
        assert!(!untitled.file.unwrap().exists());
        assert!(saved.file.unwrap().exists() && folder.exists());
        Ok(())
    }
}
