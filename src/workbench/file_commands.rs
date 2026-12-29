//! Commands about the files selected in Explorer while it has the keyboard,
//! and about the file in the active editor otherwise. An extension can name
//! another file.
use super::*;
pub(super) mod external;
pub(super) use external::Shell;

pub(super) const COPY_PATH: &str = "copyFilePath";
pub(super) const COPY_RELATIVE: &str = "copyRelativeFilePath";
pub(super) const COPY_ACTIVE: &str = "workbench.action.files.copyPathOfActiveFile";
pub(super) const REVEAL: &str = "revealFileInOS";
pub(super) const REVEAL_ACTIVE: &str = "workbench.action.files.revealActiveFileInWindows";
pub(super) const SHOW: &str = "revealInExplorer";
pub(super) const SHOW_ACTIVE: &str = "workbench.files.action.showActiveFileInExplorer";
pub(super) const FOCUS: &str = "workbench.files.action.focusFilesExplorer";
pub(super) const SELECT: &str = "selectForCompare";
pub(super) const COMPARE: &str = "compareFiles";
pub(super) const COMPARE_BOTH: &str = "compareSelected";
pub(super) const COMPARE_WITH: &str = "workbench.files.action.compareFileWith";
pub(super) const SHELL: &str = "openInIntegratedTerminal";
pub(super) const TERMINAL: &str = "openInTerminal";
pub(super) const CONSOLE: &str = "workbench.action.terminal.openNativeConsole";
pub(super) const FIND: &str = "filesExplorer.findInFolder";
pub(super) const NEW_WINDOW: &str = "workbench.action.files.showOpenedFileInNewWindow";
pub(super) const OPEN_WITH: &str = "explorer.openWith";
pub(super) const TO_SIDE: &str = "explorer.openToSide";
pub(super) const OPEN_FOCUS: &str = "explorer.openAndPassFocus";
pub(super) const OPEN_KEEP: &str = "filesExplorer.openFilePreserveFocus";
/// The folder with the user's settings.
pub(super) const REVEAL_DATA: &str = "workbench.action.revealUserDataFolder";

pub(super) const REVEAL_TITLE: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Reveal in File Explorer"
} else {
    "Open Containing Folder"
};

// Elsewhere this key works only outside of editors.
pub(super) const REVEAL_KEY: &str = if cfg!(windows) { "shift-alt-r" } else { "" };
pub(super) const CONSOLE_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-c"
} else {
    "ctrl-shift-c"
};
pub(super) const COPY_PATH_KEY: &str = if cfg!(windows) {
    "shift-alt-c"
} else {
    "cmd-k cmd-alt-c"
};
pub(super) const COPY_RELATIVE_KEY: &str = if cfg!(windows) {
    "cmd-k cmd-shift-c"
} else {
    "cmd-k cmd-shift-alt-c"
};
pub(super) const REVEAL_COMMAND: &str = if cfg!(target_os = "macos") {
    "File: Reveal in Finder"
} else if cfg!(windows) {
    "File: Reveal in File Explorer"
} else {
    "File: Open Containing Folder"
};

pub(super) fn handles(id: &str) -> bool {
    hidden(id)
        || matches!(
            id,
            COPY_PATH
                | COPY_RELATIVE
                | REVEAL
                | SHOW_ACTIVE
                | FOCUS
                | COMPARE_WITH
                | CONSOLE
                | NEW_WINDOW
                | REVEAL_DATA
        )
}

/// Commands for menus and keys, which the command palette leaves out.
pub(super) fn hidden(id: &str) -> bool {
    matches!(
        id,
        COPY_ACTIVE
            | REVEAL_ACTIVE
            | SHOW
            | SELECT
            | COMPARE
            | COMPARE_BOTH
            | SHELL
            | TERMINAL
            | FIND
            | OPEN_WITH
            | TO_SIDE
            | OPEN_FOCUS
            | OPEN_KEEP
            | media::carousel::OPEN
    )
}

/// The file URI that an extension passes along.
pub(super) fn named(arg: &Value) -> Option<PathBuf> {
    if arg["scheme"].as_str() != Some("file") {
        return None;
    }
    let path = Path::new(arg["fsPath"].as_str()?);
    workspace::canonicalize(path).ok()
}

/// One path on each line, with the separator that the setting asks for.
fn lines(paths: impl Iterator<Item = PathBuf>, separator: &Value) -> String {
    let paths = paths.map(|path| {
        if crate::remote::is(&path) {
            let separator = separator.as_str().filter(|text| ["/", "\\"].contains(text));
            let named = crate::remote::provided::copied(&path, separator);
            return named.unwrap_or_else(|| crate::remote::label(&path));
        }
        let mut path = path.to_string_lossy();
        if cfg!(windows) && path.as_bytes().get(1) == Some(&b':') {
            // VS Code writes drive letters in upper case.
            path = format!("{}{}", path[..1].to_ascii_uppercase(), &path[1..]).into();
        }
        match separator.as_str() {
            Some("/") if cfg!(windows) => path.replace('\\', "/"),
            Some("\\") => path.replace('/', "\\"),
            _ => path.into_owned(),
        }
    });
    let line = if cfg!(windows) { "\r\n" } else { "\n" };
    paths.collect::<Vec<_>>().join(line)
}

/// The reason if the terminal does not start.
pub(super) fn start_outside(
    shell: &Shell,
    mut command: std::process::Command,
    cx: &gpui::App,
) -> Result<(), String> {
    let child = command.spawn();
    let mut child = child.map_err(|error| format!("Could not start {}. {error}", shell.program))?;
    // This only collects what is left of it.
    let done = cx.background_executor().spawn(async move { child.wait() });
    done.detach();
    Ok(())
}

impl Workbench {
    /// The file that the active editor shows. For a comparison this is the
    /// changed side.
    pub(super) fn editor_file(&self) -> Option<PathBuf> {
        self.file_of(self.front_tab()?)
    }

    pub(super) fn file_of(&self, tab: &Tab) -> Option<PathBuf> {
        match tab {
            Tab::Diff(editor, _) => {
                let path = crate::address::file(&editor.modified)?;
                Some(workspace::canonicalize(&path).unwrap_or(path))
            }
            Tab::Images(pair) => {
                let path = pair.file()?;
                Some(workspace::canonicalize(&path).unwrap_or(path))
            }
            tab => tab.file().map(Path::to_owned),
        }
    }

    pub(super) fn chosen_files(&self, w: &Window) -> Vec<PathBuf> {
        if let Some(editors) = self.chosen_editors(w) {
            let paths = editors.iter().filter_map(|ix| self.tabs[*ix].file());
            return paths.map(Path::to_owned).collect();
        }
        if !self.explorer.focus.is_focused(w) || self.workspace.project.is_empty() {
            return self.editor_file().into_iter().collect();
        }
        let paths = self.explorer.selection.targets(&self.workspace, false);
        if paths.is_empty() {
            vec![self.workspace.root.clone()]
        } else {
            paths
        }
    }

    pub(super) fn file_command(
        &mut self,
        id: &str,
        named: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = match id {
            SELECT | COMPARE | COMPARE_BOTH => return self.compare_command(id, named, w, cx),
            FOCUS => {
                self.show_side(Sidebar::Explorer, w, cx);
                self.expanded = true;
                return w.focus(&self.explorer.focus, cx);
            }
            CONSOLE => {
                let mut folders = self.workspace.project.on_disks();
                let first = folders.next().map(|(_, folder)| folder.path.clone());
                if folders.next().is_some() {
                    drop(folders);
                    return self.pick(Picker::ExternalShell, w, cx);
                }
                drop(folders);
                let folder = match first {
                    Some(folder) => Some(folder),
                    None => self
                        .editor_file()
                        .and_then(|path| Some(path.parent()?.to_owned())),
                };
                return self.external_shell(folder, cx);
            }
            REVEAL_DATA => {
                return match recent::profile(cx) {
                    Ok(folder) => self.reveal_in_system(folder, cx),
                    Err(error) => self.message("error", format!("{error:#}"), cx),
                };
            }
            COPY_ACTIVE | REVEAL_ACTIVE | SHOW_ACTIVE | NEW_WINDOW | COMPARE_WITH => {
                self.editor_file().into_iter().collect()
            }
            _ => named.map_or_else(|| self.chosen_files(w), |path| vec![path]),
        };
        self.paths_command(id, paths, w, cx);
    }

    /// Run a command about one or more files.
    pub(super) fn paths_command(
        &mut self,
        id: &str,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = paths.first().cloned() else {
            return self.message("info", "Open or select a file first.", cx);
        };
        if self.files_refuse(id, &paths, cx) {
            return;
        }
        let project = &self.workspace.project;
        match id {
            COPY_PATH | COPY_ACTIVE => {
                let separator = self.settings.get("explorer.copyPathSeparator", "");
                let text = lines(paths.into_iter(), separator);
                self.copy_text(text, cx);
            }
            COPY_RELATIVE => {
                let separator = self.settings.get("explorer.copyRelativePathSeparator", "");
                let relative = |path: PathBuf| match project.folder(&path) {
                    Some(folder) => path.strip_prefix(&folder.path).unwrap().to_owned(),
                    None => path,
                };
                let text = lines(paths.into_iter().map(relative), separator);
                self.copy_text(text, cx);
            }
            REVEAL | REVEAL_ACTIVE => {
                for path in paths {
                    self.reveal_in_system(path, cx);
                }
            }
            SHOW | SHOW_ACTIVE => {
                if project.folder(&first).is_none() {
                    return self.message("info", "This file is outside the workspace.", cx);
                }
                self.show_side(Sidebar::Explorer, w, cx);
                self.expanded = true;
                self.show_in_tree(&first, true);
                w.focus(&self.explorer.focus, cx);
            }
            COMPARE_WITH => {
                self.pick(Picker::CompareFile(first), w, cx);
                self.index_quick_files(cx);
            }
            SHELL | TERMINAL => {
                let mut opened = vec![];
                for folder in paths.iter().filter_map(|path| holder(path)) {
                    if !opened.contains(&folder) {
                        opened.push(folder);
                    }
                }
                for folder in opened {
                    match id {
                        SHELL => self.shell_at(folder, w, cx),
                        _ => self.external_shell(Some(folder.to_owned()), cx),
                    }
                }
            }
            FIND => self.find_in_folders(&paths, w, cx),
            media::carousel::OPEN => self.browse_images(paths, w, cx),
            NEW_WINDOW => self.open_in_empty_window(vec![first], cx),
            OPEN_WITH if self.shows_file(&first) => self.open_file_with(&first, cx),
            TO_SIDE | OPEN_FOCUS | OPEN_KEEP => {
                let files = paths.into_iter().filter(|path| self.shows_file(path));
                for path in files.collect::<Vec<_>>() {
                    let placement = host::Placement {
                        preview: Some(id == OPEN_KEEP),
                        preserve_focus: id == OPEN_KEEP,
                        column: (id == TO_SIDE).then_some(-2),
                        ..Default::default()
                    };
                    self.open_file_as(&path, None, true, placement, w, cx);
                }
            }
            _ => self.message("info", "Select a file first.", cx),
        }
        cx.notify();
    }

    /// Whether this is a file. For another computer Explorer knows the folders.
    pub(super) fn shows_file(&self, path: &Path) -> bool {
        if !crate::remote::is(path) {
            return path.is_file();
        }
        let row = self.workspace.position(path);
        row.is_none_or(|row| !self.workspace.rows()[row].is_dir)
    }

    pub(super) fn reveal_in_system(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Desktop checks must not open windows of other programs.
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            self.explorer.shown.push(path);
            return;
        }
        cx.reveal_path(&path);
    }

    pub(super) fn external_shell(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(folder) = folder.or_else(std::env::home_dir) else {
            return self.message("info", "Open a folder first.", cx);
        };
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            self.explorer.shown.push(folder);
            return;
        }
        let shell = self.outside();
        let command = shell.command(&folder);
        self.open_outside(&shell, command, cx);
    }

    /// The terminal program of the user. A workspace cannot name one.
    pub(super) fn outside(&self) -> Shell {
        let named = self.settings.user.get(Shell::SETTING);
        Shell::new(named.and_then(Value::as_str))
    }

    /// Says so if the program does not start.
    pub(super) fn open_outside(
        &mut self,
        shell: &Shell,
        command: std::process::Command,
        cx: &mut Context<Self>,
    ) -> bool {
        let started = start_outside(shell, command, cx);
        if let Err(text) = &started {
            self.message("error", text.clone(), cx);
        }
        started.is_ok()
    }

    /// Limit the search to the folders. It starts once there is text to find.
    fn find_in_folders(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let mut patterns: Vec<String> = vec![];
        for folder in paths.iter().filter_map(|path| holder(path)) {
            if project.is_root(folder) && !project.multi() {
                // The whole workspace needs no pattern.
                patterns.clear();
                break;
            }
            let pattern = project.search_pattern(folder);
            if !patterns.contains(&pattern) {
                patterns.push(pattern);
            }
        }
        self.search_from_explorer(patterns.join(", "), w, cx);
    }

    fn open_file_with(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.host.is_none() {
            return self.message("info", "Load a custom editor extension first.", cx);
        }
        self.send(json!({"type":"openEditor", "path":path, "pick":true}));
    }
}

/// The folder itself, or the one that a file is in.
fn holder(path: &Path) -> Option<&Path> {
    if crate::disk::is_dir(path) {
        Some(path)
    } else {
        path.parent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_paths_use_the_separator_of_the_setting() {
        let paths = || ["a/b.txt", "c"].map(PathBuf::from).into_iter();
        let end = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(lines(paths(), &Value::Null), format!("a/b.txt{end}c"));
        assert_eq!(lines(paths(), &json!("auto")), format!("a/b.txt{end}c"));
        assert_eq!(lines(paths(), &json!("\\")), format!("a\\b.txt{end}c"));
        if cfg!(windows) {
            let drive = [PathBuf::from("c:\\a")].into_iter();
            assert_eq!(lines(drive, &json!("/")), "C:/a");
        }
        let native: PathBuf = ["a", "b.txt"].iter().collect();
        assert_eq!(lines([native].into_iter(), &json!("/")), "a/b.txt");
    }

    #[test]
    fn extensions_name_files_that_exist() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "").unwrap();
        let uri = |scheme: &str, path: &Path| json!({"scheme": scheme, "fsPath": path});
        assert_eq!(
            named(&uri("file", &file)),
            workspace::canonicalize(&file).ok()
        );
        assert_eq!(named(&uri("git", &file)), None);
        assert_eq!(named(&uri("file", &dir.path().join("b"))), None);
        assert_eq!(named(&Value::Null), None);
    }
}
