//! Where a new terminal opens, and the folder in which its shell starts.
use super::*;
use anyhow::{Result, ensure};
use gpui::App;
use std::path::Component;

impl Workbench {
    pub(in crate::workbench) fn terminal_setting(&self, name: &str) -> &Value {
        let key = format!("terminal.integrated.{name}");
        self.settings.get(&key, "")
    }

    /// The panel or the editors, if nothing else was asked for.
    pub(super) fn usual_place(&self) -> Destination {
        if self.terminal_setting("defaultLocation") == "editor" {
            Destination::Editor(None)
        } else {
            Destination::Panel(None)
        }
    }

    /// A terminal of the default profile. With several folders, ask for one.
    pub(in crate::workbench) fn new_shell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_shell_at(self.usual_place(), w, cx);
    }

    /// The panel shows it, whatever the usual place is.
    pub(in crate::workbench) fn new_panel_shell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_shell_at(Destination::Panel(None), w, cx);
    }

    /// The shells of the last window can still be on their way.
    pub(in crate::workbench) fn first_panel_shell(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show = |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.show_bottom(Bottom::Terminal, w, cx);
        };
        if !self.awaits_shells() || !self.shells_first(w, cx, show) {
            self.new_panel_shell(w, cx);
        }
    }

    pub(super) fn new_shell_at(
        &mut self,
        place: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.shell_starts(cx).as_slice() {
            [] => self.create_shell(0, place, w, cx),
            [(index, _)] => self.create_shell(*index, place, w, cx),
            _ => self.pick(Picker::TerminalFolder(place), w, cx),
        }
    }

    pub(in crate::workbench) fn create_shell(
        &mut self,
        index: usize,
        place: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_shell(index, place, None, w, cx);
    }

    fn start_shell(
        &mut self,
        index: usize,
        place: Destination,
        start: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The main window owns all shells, wherever they appear.
        let from = start.map(Path::to_owned);
        let panel = matches!(place, Destination::Panel(_));
        let there = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.start_shell(index, place, from.as_deref(), w, cx);
        };
        if self.in_main(panel, w, cx, there.clone()) || self.shells_first(w, cx, there.clone()) {
            return;
        }
        if let Some(offer) = self.usual_offer() {
            return self.start_offer(&offer, place, Some(index), start, w, cx);
        }
        if self.awaits_offers() {
            return self.terminals.waiting.push(Box::new(there));
        }
        if let Err(e) = self.launch_shell(index, place, None, start, w, cx) {
            self.message("error", format!("Could not start terminal. {e}"), cx);
        }
    }

    /// A shell that starts in any folder. Its workspace folder has the say
    /// about the profile and the environment.
    pub(in crate::workbench) fn shell_at(
        &mut self,
        folder: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.holds(folder);
        let index = index.unwrap_or_else(|| self.workspace.project.main_index());
        self.start_shell(index, self.usual_place(), Some(folder), w, cx);
    }

    fn holds(&self, folder: &Path) -> Option<usize> {
        let project = &self.workspace.project;
        let root = &project.folder(folder)?.path;
        project.folders.iter().position(|f| f.path == *root)
    }

    /// The choice after a question about the folder. A split starts right
    /// there, a new terminal where the settings say.
    pub(in crate::workbench) fn shell_in_folder(
        &mut self,
        index: usize,
        place: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = match place {
            Destination::Panel(Some(_)) => self.workspace.project.folders.get(index),
            _ => None,
        };
        let root = root.map(|folder| folder.path.clone());
        self.start_shell(index, place, root.as_deref(), w, cx);
    }

    pub(in crate::workbench) fn split_panel_terminal(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.terminals.layout.selected {
            Some(id) => self.split_shell(id, Destination::Panel(Some(id)), w, cx),
            None => self.new_panel_shell(w, cx),
        }
    }

    /// A shell beside another one.
    pub(super) fn split_shell(
        &mut self,
        parent: Id,
        place: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_local_shell(parent) {
            let start = self.terminals.panes[&parent].terminal.read(cx);
            let start = match self.terminal_setting("splitCwd").as_str() {
                Some("workspaceRoot") => None,
                Some("initial") => start.first_folder().map(Path::to_owned),
                _ => start.current_folder(),
            };
            return self.new_local_shell(place, start.as_deref(), w, cx);
        }
        let Some((index, start)) = self.split_start(parent, cx) else {
            return self.pick(Picker::TerminalFolder(place), w, cx);
        };
        self.start_shell(index, place, start.as_deref(), w, cx);
    }

    /// Where it starts: the workspace folder, and a folder of its own. None if
    /// somebody has to choose.
    pub(super) fn split_start(&self, parent: Id, cx: &App) -> Option<(usize, Option<PathBuf>)> {
        let pane = &self.terminals.panes[&parent];
        let term = pane.terminal.read(cx);
        let first = || term.first_folder().unwrap_or(&pane.folder).to_owned();
        let start = match self.terminal_setting("splitCwd").as_str() {
            Some("workspaceRoot") => {
                let project = &self.workspace.project;
                match shell_folders(project, None).as_slice() {
                    [] => None,
                    &[folder] => Some(project.folders[folder].path.clone()),
                    _ => return None,
                }
            }
            Some("initial") => Some(first()),
            _ => Some(term.current_folder().unwrap_or_else(first)),
        };
        let index = start.as_deref().and_then(|start| self.holds(start));
        let index = index.or_else(|| self.holds(&pane.folder));
        let index = index.unwrap_or_else(|| self.workspace.project.main_index());
        Some((index, start))
    }

    /// The folder where shells of this workspace folder start.
    pub(super) fn usual_start(&mut self, root: &Path, cx: &App) -> PathBuf {
        self.configured_start(root, cx).unwrap_or_else(|error| {
            self.log(format!("Could not resolve terminal cwd. {error}"));
            root.to_owned()
        })
    }

    fn configured_start(&self, root: &Path, cx: &App) -> Result<PathBuf> {
        let get = |key: &str| self.settings.at(Some(root), key, "");
        let text = get("terminal.integrated.cwd").as_str().unwrap_or_default();
        if text.is_empty() {
            return Ok(root.to_owned());
        }
        let mut values = self.variables(cx);
        values.folders.sort_by_key(|(_, path)| path != root);
        let text = values.fill(text, |key| get(key).clone())?;
        // Without a folder there is nothing a relative path could belong to.
        if self.workspace.project.is_empty() && !Path::new(unquoted(&text)).is_absolute() {
            return Ok(root.to_owned());
        }
        Ok(join(root, &text))
    }

    /// The workspace folders to choose from for a new terminal, that of the
    /// active file first, and where their shells start.
    pub(in crate::workbench) fn shell_starts(&self, cx: &App) -> Vec<(usize, PathBuf)> {
        let project = &self.workspace.project;
        let root = |index: usize| project.folders[index].path.as_path();
        let starts = shell_folders(project, self.editor_file().as_deref())
            .into_iter()
            .map(|index| {
                let start = self.configured_start(root(index), cx);
                (index, start.unwrap_or_else(|_| root(index).to_owned()))
            });
        distinct(starts, root)
    }
}

fn unquoted(text: &str) -> &str {
    let quoted = text.len() > 1 && text.starts_with(['\'', '"']) && text.ends_with(['\'', '"']);
    if quoted {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

fn join(root: &Path, text: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for part in root.join(unquoted(text)).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    path
}

/// Folders whose shells start in the same place are one choice: the one that
/// is this place, or else the first.
fn distinct<'a>(
    starts: impl Iterator<Item = (usize, PathBuf)>,
    root: impl Fn(usize) -> &'a Path,
) -> Vec<(usize, PathBuf)> {
    let mut kept: Vec<(usize, PathBuf)> = vec![];
    for (index, start) in starts {
        match kept.iter_mut().find(|(_, other)| *other == start) {
            None => kept.push((index, start)),
            Some(other) if root(index) == start => other.0 = index,
            Some(_) => {}
        }
    }
    kept
}

pub(super) fn check(start: &Path) -> Result<()> {
    let shown = start.display();
    ensure!(
        start.exists(),
        "Starting directory (cwd) \"{shown}\" does not exist."
    );
    ensure!(
        start.is_dir(),
        "Starting directory (cwd) \"{shown}\" is not a directory."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_can_be_relative_or_in_quotes() {
        let root = std::env::temp_dir();
        for (text, expected) in [
            ("", root.join("")),
            ("sub", root.join("sub")),
            ("./sub/../other", root.join("other")),
            ("'a b'", root.join("a b")),
            ("\"", root.join("\"")),
        ] {
            assert_eq!(join(&root, text), expected, "{text}");
        }
        let elsewhere = root.parent().unwrap().join("elsewhere");
        assert_eq!(join(&root, elsewhere.to_str().unwrap()), elsewhere);
    }

    #[test]
    fn folders_that_start_in_one_place_are_one_choice() {
        let roots = ["a", "b", "c"].map(PathBuf::from);
        let root = |index: usize| roots[index].as_path();
        let pick = |starts: [&str; 3]| {
            let starts = starts.map(PathBuf::from).into_iter().enumerate();
            let kept = distinct(starts, root).into_iter();
            kept.map(|(index, _)| index).collect::<Vec<_>>()
        };
        assert_eq!(pick(["a", "b", "c"]), [0, 1, 2]);
        assert_eq!(pick(["x", "x", "x"]), [0]);
        assert_eq!(pick(["c", "b", "c"]), [2, 1]);
    }

    #[test]
    fn a_missing_folder_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        std::fs::write(&file, "").unwrap();
        check(folder.path()).unwrap();
        let error = check(&file).unwrap_err().to_string();
        assert!(error.ends_with("file\" is not a directory."), "{error}");
        let error = check(&folder.path().join("none")).unwrap_err().to_string();
        assert!(error.ends_with("none\" does not exist."), "{error}");
    }
}
