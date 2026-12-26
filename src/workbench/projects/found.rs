//! A folder that has workspace files, and is open without one, offers them.
use super::{from_editor::is_workspace, *};
use crate::disk;
use notices::{
    model::{Act, Button, Level, Notice, Owner},
    text::Text,
};

const HELP_PAGE: &str = "https://go.microsoft.com/fwlink/?linkid=2025315";

/// It is there if this folder shall not ask again.
fn marker(project: &Project) -> Result<PathBuf> {
    Ok(project.profile()?.with_extension("workspaces"))
}

fn workspaces(folder: &Path) -> Vec<PathBuf> {
    let items = disk::items(folder).unwrap_or_default().into_iter();
    let files = items.filter(|item| !item.folder).map(|item| item.path);
    let mut files: Vec<_> = files.filter(|path| is_workspace(path)).collect();
    files.sort();
    files
}

fn question(files: &[PathBuf]) -> String {
    let text = match files {
        [file] => format!(
            "This folder contains a workspace file '{}'. Do you want to open it?",
            name(file)
        ),
        _ => "This folder contains multiple workspace files. Do you want to open one?".to_owned(),
    };
    let more = phrase("Learn more");
    format!("{} [{more}]({HELP_PAGE})", phrase(&text))
}

impl Workbench {
    /// `is_new` tells that this folder was never open before. Later the
    /// question is only in the list of messages.
    pub(in crate::workbench) fn find_workspaces(
        &mut self,
        is_new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_owned(Owner::Workspaces, cx);
        let project = self.workspace.project.clone();
        let [folder] = &project.folders[..] else {
            return;
        };
        if project.file.is_some() {
            return;
        }
        if crate::remote::is(&folder.path) {
            // Workspace files of extensions can't be open here.
            if self.authority().is_none() {
                return;
            }
            // Nobody can look yet.
            if self.distant.reach() != distant::Reach::Here {
                self.distant.finds = Some(is_new);
                return;
            }
        }
        let folder = folder.path.clone();
        let asked = project.clone();
        let find = cx.background_spawn(async move {
            match marker(&project).is_ok_and(|path| path.exists()) {
                true => vec![],
                false => workspaces(&folder),
            }
        });
        cx.spawn_in(w, async move |app, cx| {
            let files = find.await;
            let _ = app.update_here(cx, |app, w, cx| {
                if !files.is_empty() && app.workspace.project == asked {
                    // It must not cover what someone types into.
                    let editor = app.tabs.get(app.active).and_then(Tab::editor);
                    let writes = editor.is_some_and(|it| it.focus_handle(cx).is_focused(w));
                    let silent = !is_new || writes || app.is_typing(w, cx);
                    app.offer_workspaces(files, silent, cx);
                }
            });
        })
        .detach();
    }

    fn offer_workspaces(&mut self, files: Vec<PathBuf>, silent: bool, cx: &mut Context<Self>) {
        let button = |label: &str, act| Button {
            label: label.to_owned(),
            act,
        };
        let label = match files.len() {
            1 => "Open Workspace",
            _ => "Select Workspace",
        };
        let text = Text::linked(question(&files));
        let mut notice = Notice::new(Level::Info, text)
            .with_buttons(vec![button(label, Act::OpenWorkspace(files))]);
        notice.more = vec![button("Don't Show Again", Act::HideWorkspaces)];
        notice.silent = silent;
        notice.owner = Owner::Workspaces;
        self.post(notice, cx);
    }

    pub(in crate::workbench) fn open_found_workspace(
        &mut self,
        mut files: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match files.len() {
            1 => self.open_edited_workspace(files.pop(), w, cx),
            _ => self.pick(Picker::Workspaces(files), w, cx),
        }
    }

    pub(in crate::workbench) fn hide_found_workspaces(&mut self, cx: &mut Context<Self>) {
        self.drop_owned(Owner::Workspaces, cx);
        let saved = marker(&self.workspace.project).and_then(|path| {
            std::fs::create_dir_all(path.parent().context("Missing profile")?)?;
            Ok(std::fs::write(path, "")?)
        });
        if let Err(error) = saved {
            let text = format!("Code GPUI will ask again next time. {error:#}");
            self.message("warn", text, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_workspace_files_of_the_folder_itself_are_offered() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir_all(root.join("inner.code-workspace"))?;
        for file in ["b.code-workspace", "A.Code-Workspace", "code-workspace"] {
            std::fs::write(root.join(file), "{}")?;
        }
        std::fs::write(root.join("inner.code-workspace/c.code-workspace"), "{}")?;
        let mut names: Vec<_> = workspaces(root).iter().map(|path| name(path)).collect();
        names.sort();
        assert_eq!(names, ["A.Code-Workspace", "b.code-workspace"]);
        let one = question(&[root.join("b.code-workspace")]);
        assert!(one.contains("'b.code-workspace'") && one.ends_with(&format!("({HELP_PAGE})")));
        Ok(())
    }
}
