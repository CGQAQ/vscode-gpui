//! Inline Explorer operations. Keep open text editors and their undo history
//! when a filesystem rename changes one or more document URIs.
use super::*;
use anyhow::{Result, ensure};
use workspace::operations;

const BIN: &str = if cfg!(windows) {
    "Recycle Bin"
} else {
    "Trash"
};
pub(super) const MOVE_TO_TRASH: &str = if cfg!(windows) {
    "Move to Recycle Bin"
} else {
    "Move to Trash"
};

pub(super) struct Explorer {
    pub focus: FocusHandle,
    pub input: Entity<InputState>,
    pub selected: Option<PathBuf>,
    pub edit: Option<Edit>,
    trashing: Option<PathBuf>,
}

#[derive(Clone)]
pub(super) struct Edit {
    pub path: PathBuf,
    pub folder: bool,
    pub rename: bool,
}

impl Edit {
    /// A new entry is inserted before the parent's first child. A rename
    /// replaces its original row, preserving the scroll position.
    pub fn row(&self, workspace: &Workspace) -> Option<(usize, usize)> {
        if !self.rename && !workspace.project.multi() && self.path == workspace.root {
            return Some((0, 0));
        }
        let (ix, entry) = workspace
            .rows()
            .iter()
            .enumerate()
            .find(|(_, e)| e.path == self.path)?;
        let offset = usize::from(!self.rename);
        Some((ix + offset, entry.depth + offset))
    }
}

impl Explorer {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.on_blur(&input.focus_handle(cx), window, |app, _, cx| {
            if app.explorer.edit.take().is_some() {
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            focus: cx.focus_handle(),
            selected: None,
            edit: None,
            trashing: None,
        }
    }
}

impl Workbench {
    pub(super) fn explorer_command(
        &mut self,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar != Sidebar::Explorer || !self.sidebar_visible {
            self.show_side(Sidebar::Explorer, w, cx);
        }
        let root = &self.workspace.root;
        let selected = self
            .explorer
            .selected
            .as_ref()
            .filter(|path| self.workspace.rows().iter().any(|e| e.path == **path))
            .unwrap_or(root);
        let path = selected.clone();
        match command {
            "explorer.collapse" => {
                self.explorer.edit = None;
                self.workspace.collapse_all();
                self.explorer.selected = None;
                w.focus(&self.explorer.focus, cx);
                cx.notify();
            }
            "explorer.file" | "explorer.folder" => {
                let parent = if path.is_dir() {
                    &path
                } else {
                    path.parent().unwrap_or(root)
                };
                self.edit_entry(
                    parent.to_owned(),
                    command == "explorer.folder",
                    false,
                    w,
                    cx,
                );
            }
            "explorer.rename" if !self.workspace.project.is_root(selected) => {
                self.edit_entry(path.clone(), path.is_dir(), true, w, cx)
            }
            "explorer.trash" if !self.workspace.project.is_root(selected) => {
                self.ask_trash(path, w, cx)
            }
            _ => self.message("info", "Select a file or folder in Explorer first.", cx),
        }
    }

    pub(super) fn edit_entry(
        &mut self,
        path: PathBuf,
        folder: bool,
        rename: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer.trashing.is_some() {
            return self.message(
                "info",
                format!("Wait for the move to the {BIN} to finish."),
                cx,
            );
        }
        self.expanded = true;
        if rename {
            self.workspace.reveal(&path);
        } else {
            self.workspace.expand(&path);
        }
        let edit = Edit {
            path,
            folder,
            rename,
        };
        let Some((ix, _)) = edit.row(&self.workspace) else {
            return self.message("error", "The selected item is no longer in Explorer.", cx);
        };
        let value = if rename {
            name(&edit.path)
        } else {
            String::new()
        };
        let end = if folder {
            value.len()
        } else {
            Path::new(&value)
                .file_stem()
                .map_or(value.len(), |stem| stem.len())
        };
        self.explorer.edit = Some(edit);
        self.explorer.input.update(cx, |input, cx| {
            input.set_value(value, w, cx);
            input.focus(w, cx);
            input.set_selected_range(0..end, cx);
        });
        self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn explorer_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.sidebar_visible || self.sidebar != Sidebar::Explorer || self.picker.is_some() {
            return false;
        }
        let key = event.keystroke.key.as_str();
        if let Some(edit) = self.explorer.edit.clone()
            && self.explorer.input.focus_handle(cx).is_focused(w)
        {
            match key {
                "escape" => {
                    self.explorer.edit = None;
                    w.focus(&self.explorer.focus, cx);
                }
                "enter" => {
                    let value = self.explorer.input.read(cx).value();
                    if let Err(err) = self.finish_entry(edit, &value, w, cx) {
                        self.message("error", err.to_string(), cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if !self.explorer.focus.is_focused(w) {
            return false;
        }
        let rows = self.workspace.rows();
        let current = rows
            .iter()
            .position(|row| Some(&row.path) == self.explorer.selected.as_ref());
        match key {
            "escape" => self.focus_editor(w, cx),
            "up" | "down" | "right" | "left" | "enter" | "space" => {
                let mut next = current;
                if !self.expanded {
                    if matches!(key, "right" | "enter" | "down") {
                        self.expanded = true;
                    }
                    return true;
                }
                if let Some(i) = current {
                    let row = &rows[i];
                    let path = row.path.clone();
                    match key {
                        "up" => next = i.checked_sub(1),
                        "down" if i + 1 < rows.len() => next = Some(i + 1),
                        "right" | "left" if row.is_dir && (key == "right") != row.expanded => {
                            self.workspace.toggle(&path)
                        }
                        "right"
                            if row.expanded
                                && rows.get(i + 1).is_some_and(|e| e.depth > row.depth) =>
                        {
                            next = Some(i + 1)
                        }
                        "left" => {
                            next = rows
                                .iter()
                                .position(|e| Some(e.path.as_path()) == path.parent())
                        }
                        "enter" | "space" if row.is_dir => self.workspace.toggle(&path),
                        "space" => {
                            self.preview_file(&path, None, w, cx);
                            return true;
                        }
                        "enter" => {
                            self.open_file(&path, None, w, cx);
                            return true;
                        }
                        _ => {}
                    }
                } else if key == "left" {
                    self.expanded = false;
                } else if !rows.is_empty() {
                    next = Some(0);
                }
                self.explorer.selected = next
                    .and_then(|ix| self.workspace.rows().get(ix))
                    .map(|row| row.path.clone());
                if let Some(ix) = next {
                    self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
                }
            }
            _ => return false,
        }
        true
    }

    fn finish_entry(
        &mut self,
        edit: Edit,
        value: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        operations::validate_name(value)?;
        let path = &edit.path;
        let root = &self
            .workspace
            .project
            .folder(path)
            .ok_or_else(|| anyhow::anyhow!("Outside workspace"))?
            .path;
        let folder = edit.folder;
        let new = if edit.rename {
            if path.file_name() == Some(value.as_ref()) {
                self.explorer.edit = None;
                w.focus(&self.explorer.focus, cx);
                return Ok(());
            }
            self.check_entry(path, false)?;
            let destination = path.with_file_name(value);
            ensure!(
                !self
                    .tabs
                    .iter()
                    .any(|t| entry_path(t).is_some_and(|p| p.starts_with(&destination))),
                "An editor at the destination is already open."
            );
            let new = operations::rename(root, path, value)?;
            self.remap_entry(path, Some(&new), w, cx);
            self.send(json!({"type":"fileOperation","operation":"rename","path":path,"newPath":new,"folder":folder}));
            new
        } else {
            let new = operations::create(root, path, value, folder)?;
            self.workspace.refresh();
            self.workspace.reveal(&new);
            self.send(
                json!({"type":"fileOperation","operation":"create","path":new,"folder":folder}),
            );
            new
        };
        self.explorer.edit = None;
        self.explorer.selected = Some(new.clone());
        if !edit.rename && !folder {
            self.open_file(&new, None, w, cx);
        } else {
            w.focus(&self.explorer.focus, cx);
            if let Some(ix) = self.workspace.rows().iter().position(|e| e.path == new) {
                self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        }
        self.refresh_git(cx);
        cx.notify();
        Ok(())
    }

    fn check_entry(&self, path: &Path, trash: bool) -> Result<()> {
        ensure!(
            self.workspace.project.folder(path).is_some()
                && !self
                    .workspace
                    .project
                    .folders
                    .iter()
                    .any(|f| f.path.starts_with(path)),
            "Select an item inside this workspace."
        );
        ensure!(
            !trash || !path.is_symlink(),
            "Use {} to move symbolic links to the {BIN}.",
            if cfg!(windows) {
                "File Explorer"
            } else {
                "Finder"
            }
        );
        for tab in &self.tabs {
            if entry_path(tab).is_some_and(|p| p.starts_with(path)) {
                ensure!(
                    !trash || !tab.dirty(),
                    "Save or close {} before moving it to the {BIN}.",
                    tab.title()
                );
                ensure!(
                    matches!(tab, Tab::Doc(_)),
                    "Close {} before changing its path.",
                    tab.title()
                );
            }
        }
        Ok(())
    }

    pub(super) fn ask_trash(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.trashing.is_some() {
            return;
        }
        if let Err(err) = self.check_entry(&path, true) {
            return self.message("warn", err.to_string(), cx);
        }
        let Some(stamp) = document::Stamp::read(&path) else {
            return self.message("error", "The selected item is no longer available.", cx);
        };
        let folder = path.is_dir();
        let detail = if folder {
            "This includes all files and folders inside it.".to_owned()
        } else {
            format!("You can restore this file from the {BIN}.")
        };
        let prompt = w.prompt(
            PromptLevel::Warning,
            &format!("Move “{}” to the {BIN}?", name(&path)),
            Some(&detail),
            &[MOVE_TO_TRASH, "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(0)) {
                return;
            }
            let Ok(Some(root)) = this.update(cx, |app, cx| {
                if app.explorer.trashing.is_some() {
                    return None;
                }
                if let Err(err) = app.check_entry(&path, true) {
                    app.message("warn", err.to_string(), cx);
                    return None;
                }
                app.explorer.trashing = Some(path.clone());
                app.workspace.project.folder(&path).map(|f| f.path.clone())
            }) else {
                return;
            };
            let target = path.clone();
            let result = cx
                .background_spawn(async move {
                    ensure!(
                        document::Stamp::read(&target) == Some(stamp),
                        "The selected item changed. Check it and try again."
                    );
                    operations::trash(&root, &target)
                })
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.explorer.trashing = None;
                if let Err(err) = result {
                    return app.message("error", err.to_string(), cx);
                }
                app.remap_entry(&path, None, w, cx);
                app.send(json!({
                    "type":"fileOperation","operation":"delete","path":path,"folder":folder
                }));
                app.explorer.selected = None;
                app.refresh_git(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

fn entry_path(tab: &Tab) -> Option<&Path> {
    match tab {
        Tab::Notebook(book) => Some(&book.path),
        _ => tab.path(),
    }
}

fn remap(path: &Path, old: &Path, new: &Path) -> PathBuf {
    let suffix = path.strip_prefix(old).expect("path under moved entry");
    if suffix.as_os_str().is_empty() {
        new.to_owned()
    } else {
        new.join(suffix)
    }
}

impl Workbench {
    pub(super) fn remap_entry(
        &mut self,
        old: &Path,
        new: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace.remap(old, new);
        if let Some(new) = new {
            let mut moved = Vec::new();
            for (ix, tab) in self.tabs.iter_mut().enumerate() {
                let Tab::Doc(doc) = tab else { continue };
                let Some(path) = doc.path.as_ref().filter(|p| p.starts_with(old)) else {
                    continue;
                };
                let changed_extension = path == old && old.extension() != new.extension();
                moved.push((ix, path.clone()));
                let target = remap(path, old, new);
                if let Some(host) = &self.host {
                    host.send(json!({"type":"close","path":path}));
                }
                self.version += 1;
                doc.version = self.version;
                doc.title = name(&target);
                doc.path = Some(target);
                if changed_extension {
                    doc.mode = None;
                    let grammar = document::grammar(doc.language()).to_owned();
                    doc.editor
                        .update(cx, |state, cx| state.set_highlighter(grammar, cx));
                }
                if let Some(host) = &self.host {
                    host.send(doc.snapshot(ix == self.active));
                }
            }
            for (ix, old_path) in moved {
                self.moved_save(&old_path, ix, w, cx);
            }
            self.start_script_host(w, cx);
        } else {
            // Preserve any edits made while the system Trash request was running.
            for ix in (0..self.tabs.len()).rev() {
                if let Tab::Doc(doc) = &self.tabs[ix]
                    && !doc.dirty()
                    && doc.path.as_ref().is_some_and(|p| p.starts_with(old))
                {
                    self.remove(ix, w, cx);
                }
            }
        }
        self.closed_editors.remap(old, new);
        self.history.retain_mut(|path| {
            if !path.starts_with(old) {
                return true;
            }
            if let Some(new) = new {
                *path = remap(path, old, new);
                true
            } else {
                false
            }
        });
        self.history_index = self.history_index.min(self.history.len().saturating_sub(1));
        self.problems.retain(|p| !p.path.starts_with(old));
        if self
            .debug
            .points
            .iter()
            .any(|point| point.path.starts_with(old))
        {
            self.debug.points.retain_mut(|point| {
                if !point.path.starts_with(old) {
                    return true;
                }
                if let Some(new) = new {
                    point.path = remap(&point.path, old, new);
                    true
                } else {
                    false
                }
            });
            self.send(json!({"type":"debug","action":"sync","points":self.debug.points}));
        }
        self.sync_debug_markers(cx);
        self.sync_diagnostics(cx);
        self.title(w);
    }
}
