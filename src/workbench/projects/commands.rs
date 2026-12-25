//! Commands that open files, folders and workspaces somewhere else, and those
//! for the workspace itself.
use super::{untitled, *};
use crate::workbench::windows::{Place, arrivals};

pub(in crate::workbench) const EITHER: &str = "workbench.action.files.openFileFolder";
pub(in crate::workbench) const EITHER_NEW: &str =
    "workbench.action.files.openFileFolderInNewWindow";
pub(in crate::workbench) const FILE_NEW: &str = "workbench.action.files.openFileInNewWindow";
pub(in crate::workbench) const FOLDER_NEW: &str = "workbench.action.files.openFolderInNewWindow";
pub(in crate::workbench) const WORKSPACE_NEW: &str = "workbench.action.openWorkspaceInNewWindow";
pub(in crate::workbench) const CONFIG: &str = "workbench.action.openWorkspaceConfigFile";
pub(in crate::workbench) const REMOVE: &str = "workbench.action.removeRootFolder";
pub(in crate::workbench) const REMOVE_ROOT: &str = "removeRootFolder";
pub(in crate::workbench) const SET: &str = "setRootFolder";
pub(in crate::workbench) const DUPLICATE: &str = "workbench.action.duplicateWorkspaceInNewWindow";

/// Commands for keys, which the command palette leaves out.
fn hidden(id: &str) -> bool {
    matches!(
        id,
        EITHER_NEW | FILE_NEW | FOLDER_NEW | WORKSPACE_NEW | REMOVE_ROOT | SET
    )
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    hidden(id) || matches!(id, EITHER | CONFIG | REMOVE | DUPLICATE)
}

/// Whether a dialog asks for files or folders, which can be anywhere.
pub(in crate::workbench) fn finds(id: &str) -> bool {
    matches!(id, EITHER | EITHER_NEW | FILE_NEW | FOLDER_NEW)
}

/// What a dialog has to ask for, and where the answer opens.
fn choice(id: &str) -> Option<(Kind, Place)> {
    Some(match id {
        EITHER => (Kind::Either, Place::Usual),
        EITHER_NEW => (Kind::Either, Place::New),
        FILE_NEW | WORKSPACE_NEW => (Kind::File, Place::New),
        FOLDER_NEW => (Kind::Folder, Place::New),
        _ => return None,
    })
}

/// Folders and workspaces, and the other files.
fn sorted(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let is_project = |path: &PathBuf| {
        crate::disk::is_dir(path) || path.extension().is_some_and(|ext| ext == "code-workspace")
    };
    paths.into_iter().partition(is_project)
}

impl Workbench {
    /// Whether the palette leaves a command out.
    pub(in crate::workbench) fn hides_project_command(&self, id: &str) -> bool {
        let project = &self.workspace.project;
        match id {
            // Elsewhere no dialog has both.
            EITHER => !(cfg!(target_os = "macos") || self.simple_dialogs()),
            CONFIG => project.file.is_none(),
            REMOVE | DUPLICATE => project.is_empty(),
            _ => hidden(id),
        }
    }

    pub(in crate::workbench) fn project_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((kind, place)) = choice(id) {
            return self.pick_to_open(kind, place, id == WORKSPACE_NEW, w, cx);
        }
        let project = &self.workspace.project;
        match id {
            CONFIG => match project.file.clone() {
                Some(file) => {
                    if self.open_file(&file, None, w, cx) {
                        self.keep_preview(self.active, cx);
                    }
                }
                None => self.message("info", "This window has no workspace file.", cx),
            },
            REMOVE | REMOVE_ROOT | DUPLICATE if project.is_empty() => {
                self.message("info", "This window has no folder open.", cx);
            }
            REMOVE => self.pick(Picker::RemoveFolder, w, cx),
            REMOVE_ROOT => self.remove_root_folder(w, cx),
            SET => self.prompt("setFolder", w, cx),
            DUPLICATE => self.duplicate_workspace(w, cx),
            _ => {}
        }
    }

    /// The folder that is selected in Explorer goes. Otherwise a list asks.
    fn remove_root_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let selected = (self.explorer.focus.is_focused(w))
            .then(|| self.explorer.selection.cursor.clone())
            .flatten();
        let folders = &self.workspace.project.folders;
        match selected.filter(|path| folders.iter().any(|folder| folder.path == *path)) {
            Some(path) => self.change_folders(Some(&path), vec![], w, cx),
            None => self.pick(Picker::RemoveFolder, w, cx),
        }
    }

    fn pick_to_open(
        &mut self,
        kind: Kind,
        place: Place,
        workspace: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, folder) = match kind {
            Kind::Folder => ("Open Folder", self.folder_folder()),
            _ if workspace => ("Open Workspace from File", self.workspace_folder()),
            Kind::Either => ("Open", self.file_folder()),
            _ => ("Open File", self.file_folder()),
        };
        let ask = Ask {
            many: !workspace,
            types: workspace
                .then(|| "code-workspace".into())
                .into_iter()
                .collect(),
            there: !workspace,
            ..Ask::new(kind, folder).title(title)
        };
        let pick = self.ask_paths(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(paths) = pick.await else { return };
            let _ = this.update_here(cx, |app, w, cx| app.open_paths(paths, place, w, cx));
        })
        .detach();
    }

    fn open_paths(
        &mut self,
        paths: Vec<PathBuf>,
        place: Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (projects, files) = sorted(paths);
        if !projects.is_empty() {
            self.open_with(Project::open(projects), files, place, w, cx);
        } else if place == Place::New
            || (place == Place::Usual && arrivals::apart(arrivals::Source::Dialog, cx))
        {
            self.open_in_empty_window(files, cx);
        } else {
            self.let_in(files, w, cx, |app, files, w, cx| {
                for file in files {
                    app.open_file(&file, None, w, cx);
                }
            });
        }
    }

    /// The same folders and settings once more, in a workspace of its own.
    fn duplicate_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let copy = recent::profile(cx).and_then(|home| untitled::copy(&home, project));
        match copy {
            Ok(copy) => {
                // The folders are the same, so their trust is, too.
                if let Err(error) = self.copy_trust(&copy) {
                    self.log(format!("Could not keep workspace trust. {error:#}"));
                }
                self.open_project(Ok(copy), Place::New, w, cx);
            }
            Err(error) => {
                self.message(
                    "error",
                    format!("Could not duplicate the workspace. {error:#}"),
                    cx,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_workspaces_open_as_such() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = ["src", "a.code-workspace", "b.txt"].map(|name| dir.path().join(name));
        std::fs::create_dir(&paths[0])?;
        let (projects, files) = sorted(paths.to_vec());
        assert_eq!(projects, paths[..2]);
        assert_eq!(files, paths[2..]);
        Ok(())
    }

    #[test]
    fn commands_ask_for_what_they_open() {
        assert_eq!(choice(FOLDER_NEW), Some((Kind::Folder, Place::New)));
        assert_eq!(choice(FILE_NEW), Some((Kind::File, Place::New)));
        assert_eq!(choice(EITHER), Some((Kind::Either, Place::Usual)));
        assert_eq!(choice(DUPLICATE), None);
        assert!(
            [CONFIG, REMOVE, DUPLICATE, EITHER]
                .iter()
                .all(|id| handles(id) && !hidden(id))
        );
    }
}
