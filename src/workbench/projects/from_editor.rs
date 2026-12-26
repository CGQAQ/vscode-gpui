//! A button over the text of a workspace file that opens the workspace.
use super::*;
use crate::workbench::windows::Place;
use gpui::Div;

pub(in crate::workbench) const OPEN: &str = "workbench.action.openWorkspaceFromEditor";

pub(in crate::workbench) fn is_workspace(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("code-workspace"))
}

impl Workbench {
    /// Open the workspace of a file, or of the one in front.
    pub(in crate::workbench) fn open_edited_workspace(
        &mut self,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = path.or_else(|| self.active_path().map(Path::to_owned));
        let Some(path) = path.filter(|path| is_workspace(path)) else {
            return self.message("info", "This is no workspace file.", cx);
        };
        if self.workspace.project.file.as_ref() == Some(&path) {
            return self.message("info", "This workspace is already open.", cx);
        }
        self.open_project(Project::open(vec![path]), Place::Usual, w, cx);
    }

    pub(in crate::workbench) fn workspace_button(
        &self,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let path = doc.path.clone().filter(|path| is_workspace(path))?;
        // Nobody opens workspaces from folders of extensions yet.
        if crate::remote::is(&path) && crate::remote::authority(&path).is_none() {
            return None;
        }
        Some(view::floating_button(
            "open-workspace",
            "Open Workspace".into(),
            cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_edited_workspace(Some(path.clone()), w, cx);
            }),
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_workspace_files_have_the_button() {
        assert!(is_workspace(Path::new("a/Demo.code-workspace")));
        assert!(is_workspace(Path::new("Demo.CODE-WORKSPACE")));
        assert!(!is_workspace(Path::new("a/code-workspace")));
        assert!(!is_workspace(Path::new("a/Demo.json")));
    }
}
