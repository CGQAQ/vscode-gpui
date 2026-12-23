//! Inline Explorer operations. Keep open text editors and their undo history
//! when a filesystem rename changes one or more document URIs.
use super::*;
use anyhow::{Context as _, Result, anyhow, ensure};
use workspace::{operations, transfer};
mod selection;
mod transfers;
pub(super) use transfers::Review;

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
    pub selection: selection::Selection,
    pub clipboard: Option<transfer::Selection>,
    copying: Option<transfers::CopyWork>,
    pub edit: Option<Edit>,
    trashing: Option<PathBuf>,
    sequence: u64,
    pending: Option<Pending>,
}

struct Pending {
    session: u64,
    operation: Operation,
    timeout: Option<Task<()>>,
}

// Paths are held by GPUI throughout review. A host reply can only approve or
// cancel the original operation and propose versioned text edits alongside it.
struct Operation {
    path: PathBuf,
    folder: bool,
    kind: Kind,
}

enum Kind {
    Create,
    Rename { to: PathBuf, stamp: document::Stamp },
    Delete(document::Stamp),
    Transfer(Box<transfer::Plan>),
}

impl Operation {
    fn event(&self) -> Value {
        let mut event = json!({"type":"fileOperation", "path":self.path,"folder":self.folder});
        event["operation"] = match &self.kind {
            Kind::Transfer(plan) => return transfers::event(plan),
            Kind::Create => json!("create"),
            Kind::Rename { to, .. } => {
                event["newPath"] = json!(to);
                json!("rename")
            }
            Kind::Delete(_) => json!("delete"),
        };
        event
    }
}

impl Explorer {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
            || self.copying.is_some()
            || self.trashing.is_some()
            || self.edit.is_some()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn cancel_pending(&mut self) {
        self.pending = None;
        self.copying = None;
    }

    pub(super) fn copying(&self) -> bool {
        self.copying.is_some()
    }

    pub(super) fn review(&mut self, session: u64) {
        if let Some(op) = &mut self.pending
            && op.session == session
        {
            // File listeners have returned. User review has no deadline.
            op.timeout = None;
        }
    }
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
            selection: Default::default(),
            clipboard: None,
            copying: None,
            edit: None,
            trashing: None,
            sequence: 0,
            pending: None,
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
        if !self.side_visible(Sidebar::Explorer) {
            self.show_side(Sidebar::Explorer, w, cx);
        }
        let root = &self.workspace.root;
        let selected = self
            .explorer
            .selection
            .cursor
            .as_ref()
            .filter(|path| self.workspace.rows().iter().any(|e| e.path == **path))
            .unwrap_or(root);
        let path = selected.clone();
        match command {
            "explorer.cut" | "explorer.copy" => {
                self.capture_transfer(command == "explorer.cut", w, cx)
            }
            "explorer.paste" => {
                let destination = self.explorer.selection.cursor.as_ref();
                let row = self
                    .workspace
                    .rows()
                    .iter()
                    .find(|entry| Some(&entry.path) == destination);
                let parent = match row {
                    Some(entry) if entry.is_dir => &entry.path,
                    Some(entry) => entry.path.parent().unwrap_or(root),
                    None if !self.workspace.project.multi()
                        && destination.is_none_or(|p| p == root) =>
                    {
                        root
                    }
                    None => {
                        return self.message("info", "Select a destination in Explorer first.", cx);
                    }
                };
                self.paste_into(parent.to_owned(), w, cx);
            }
            "explorer.selectAll" => {
                self.expanded = true;
                self.explorer.selection.all(&self.workspace);
                w.focus(&self.explorer.focus, cx);
                cx.notify();
            }
            "explorer.rename" | "explorer.trash"
                if self.explorer.selection.multiple()
                    || !self.explorer.selection.contains(selected) =>
            {
                self.message("info", "Select a single file or folder first.", cx)
            }
            "explorer.collapse" => {
                self.explorer.edit = None;
                self.workspace.collapse_all();
                self.explorer.selection.single(None);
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
        if self.explorer.pending.is_some() || self.explorer.copying.is_some() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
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
        if !self.side_visible(Sidebar::Explorer) || self.picker.is_some() {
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
        let mods = event.keystroke.modifiers;
        let toggle = mods.secondary(cx);
        if toggle && !mods.shift && !mods.alt {
            let command = match key {
                "x" => Some("explorer.cut"),
                "c" => Some("explorer.copy"),
                "v" => Some("explorer.paste"),
                "a" => Some("explorer.selectAll"),
                _ => None,
            };
            if let Some(command) = command {
                self.explorer_command(command, w, cx);
                return true;
            }
        }
        let rows = self.workspace.rows();
        let current = rows
            .iter()
            .position(|row| Some(&row.path) == self.explorer.selection.cursor.as_ref());
        match key {
            "escape" if self.explorer.copying.is_some() || self.explorer.pending.is_some() => {
                self.explorer.cancel_pending();
                self.message("info", "File operation canceled.", cx);
            }
            "escape" if self.explorer.clipboard.take().is_some() => {}
            "escape" if self.explorer.selection.multiple() => {
                self.explorer
                    .selection
                    .single(self.explorer.selection.cursor.clone());
            }
            "escape" => self.focus_editor(w, cx),
            "space" if toggle || mods.control => {
                if let Some(ix) = current {
                    self.explorer
                        .selection
                        .select(&self.workspace, ix, true, mods.shift);
                }
            }
            "up" | "down" | "right" | "left" | "enter" | "space" | "home" | "end" => {
                let mut next = current;
                if !self.expanded {
                    if matches!(key, "right" | "enter" | "down") {
                        self.expanded = true;
                    }
                    return true;
                }
                if key == "home" || key == "end" {
                    next = if key == "home" {
                        Some(0)
                    } else {
                        rows.len().checked_sub(1)
                    };
                } else if let Some(i) = current {
                    let row = &rows[i];
                    let path = row.path.clone();
                    match key {
                        "up" => next = Some(i.saturating_sub(1)),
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
                if let Some(ix) = next {
                    if toggle && !mods.shift {
                        self.explorer.selection.cursor =
                            self.workspace.rows().get(ix).map(|r| r.path.clone());
                    } else {
                        self.explorer
                            .selection
                            .select(&self.workspace, ix, toggle, mods.shift);
                    }
                    self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
                } else {
                    self.explorer.selection.single(None);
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
        let operation = if edit.rename {
            if edit.path.file_name() == Some(value.as_ref()) {
                self.explorer.edit = None;
                w.focus(&self.explorer.focus, cx);
                return Ok(());
            }
            let stamp = document::Stamp::read(&edit.path).context("Source no longer exists")?;
            let to = edit.path.with_file_name(value);
            Operation {
                path: edit.path,
                folder: edit.folder,
                kind: Kind::Rename { to, stamp },
            }
        } else {
            Operation {
                path: edit.path.join(value),
                folder: edit.folder,
                kind: Kind::Create,
            }
        };
        self.begin_file_operation(operation, w, cx)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn exercise_rename(
        &mut self,
        path: PathBuf,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_entry(
            Edit {
                path,
                folder: false,
                rename: true,
            },
            name,
            w,
            cx,
        )
        .unwrap();
    }

    fn validate_operation(&self, op: &Operation) -> Result<()> {
        ensure!(
            self.explorer.trashing.is_none(),
            "Another move is in progress"
        );
        let path = &op.path;
        let destination = match &op.kind {
            Kind::Transfer(plan) => return self.validate_transfer(plan),
            Kind::Create => path,
            Kind::Rename { to, stamp } => {
                self.check_entry(path, false)?;
                ensure!(
                    document::Stamp::read(path) == Some(*stamp),
                    "Source changed during rename"
                );
                to
            }
            Kind::Delete(stamp) => {
                self.check_entry(path, true)?;
                ensure!(
                    document::Stamp::read(path) == Some(*stamp),
                    "Selected item changed"
                );
                return Ok(());
            }
        };
        ensure!(
            self.workspace.project.folder(destination).is_some()
                && !self.workspace.project.is_root(destination),
            "Outside workspace"
        );
        self.check_move_destination(destination)?;
        ensure!(
            matches!(destination.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "Destination is unavailable or already exists"
        );
        Ok(())
    }

    fn begin_file_operation(
        &mut self,
        operation: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            self.explorer.pending.is_none() && self.explorer.copying.is_none(),
            "Another file operation is in progress"
        );
        self.validate_operation(&operation)?;
        if self.host.is_none() {
            return self.commit_file_operation(operation, Vec::new(), w, cx);
        }
        if self.explorer.edit.take().is_some() {
            w.focus(&self.explorer.focus, cx);
        }
        self.explorer.sequence += 1;
        let session = self.explorer.sequence;
        let mut event = operation.event();
        event["type"] = json!("prepareFileOperation");
        event["session"] = json!(session);
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app
                    .explorer
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.session == session)
                {
                    app.explorer.cancel_pending();
                    app.message(
                        "warn",
                        "The extension host did not respond. File operation canceled.",
                        cx,
                    );
                }
            });
        });
        self.explorer.pending = Some(Pending {
            session,
            operation,
            timeout: Some(timeout),
        });
        self.send(event);
        cx.notify();
        Ok(())
    }

    pub(super) fn finish_file_operation(
        &mut self,
        session: u64,
        changes: Option<Vec<host::Change>>,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self
            .explorer
            .pending
            .as_ref()
            .is_none_or(|p| p.session != session)
        {
            return Ok(());
        }
        let pending = self.explorer.pending.take().unwrap();
        if let Some(error) = error {
            anyhow::bail!("{error}");
        }
        if let Some(changes) = changes {
            self.validate_operation(&pending.operation)?;
            self.commit_file_operation(pending.operation, changes, w, cx)?;
        }
        Ok(())
    }

    fn commit_file_operation(
        &mut self,
        op: Operation,
        changes: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Kind::Transfer(plan) = op.kind {
            return self.start_transfer(plan, changes, w, cx);
        }
        let path = &op.path;
        let root = &self
            .workspace
            .project
            .folder(path)
            .context("Outside workspace")?
            .path;
        ensure!(
            changes
                .iter()
                .all(|c| self.workspace.project.folder(&c.path).is_some()),
            "Edit outside workspace"
        );
        let mut staged = self
            .stage_changes(changes, None, cx)
            .map_err(|error| anyhow!("{error}. File operation canceled."))?;
        let new = match &op.kind {
            Kind::Transfer(_) => unreachable!(),
            Kind::Create => {
                operations::create(
                    root,
                    path.parent().context("Missing parent")?,
                    &name(path),
                    op.folder,
                )?;
                self.workspace.refresh();
                self.workspace.reveal(path);
                path.clone()
            }
            Kind::Rename { to, stamp } => {
                let history = self.plan_history_moves(&[(path, to)]);
                ensure!(
                    document::Stamp::read(path) == Some(*stamp),
                    "Source changed during rename"
                );
                let new = operations::rename(root, path, &name(to))?;
                self.finish_history_moves(history);
                self.remap_entry(path, Some(&new), w, cx);
                for (change, _) in &mut staged {
                    if change.path.starts_with(path) {
                        change.path = remap(&change.path, path, &new);
                    }
                }
                new
            }
            Kind::Delete(stamp) => {
                ensure!(
                    !staged.iter().any(|(c, _)| c.path.starts_with(path)),
                    "Cannot edit a deleted file"
                );
                let stamp = *stamp;
                let root = root.clone();
                let snapshot = self.deleted_snapshot(path, stamp);
                self.explorer.trashing = Some(path.clone());
                let target = path.clone();
                cx.spawn_in(w, async move |this, cx| {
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
                        app.history_deleted(&op.path, snapshot);
                        app.remap_entry(&op.path, None, w, cx);
                        // The system Trash operation was asynchronous. Never
                        // overwrite typing that landed while it was running.
                        let changes = staged.into_iter().map(|(c, _)| c).collect();
                        if app.trust.trusted && !app.workspace_edit(changes, w, cx) {
                            app.message(
                                "warn",
                                "Files changed during deletion. Additional edits were skipped.",
                                cx,
                            );
                        }
                        app.send(op.event());
                        app.explorer.selection.single(None);
                        app.refresh_git(cx);
                        cx.notify();
                    });
                })
                .detach();
                return Ok(());
            }
        };
        self.apply_changes(staged, w, cx);
        self.send(op.event());
        self.explorer.edit = None;
        self.explorer.selection.single(Some(new.clone()));
        if matches!(op.kind, Kind::Create) && !op.folder {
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

    pub(super) fn check_move_destination(&self, destination: &Path) -> Result<()> {
        ensure!(
            !self
                .tabs
                .iter()
                .any(|t| entry_path(t).is_some_and(|p| p.starts_with(destination))),
            "An editor at the destination is already open."
        );
        Ok(())
    }

    pub(super) fn check_entry(&self, path: &Path, trash: bool) -> Result<()> {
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
        if self.explorer.busy() {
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
            let _ = this.update_in(cx, |app, w, cx| {
                let op = Operation {
                    path,
                    folder,
                    kind: Kind::Delete(stamp),
                };
                if let Err(error) = app.begin_file_operation(op, w, cx) {
                    app.message("warn", error.to_string(), cx);
                }
            });
        })
        .detach();
    }
}

fn entry_path(tab: &Tab) -> Option<&Path> {
    match tab {
        // Validate each file once against its writable document, including
        // when a linked view comes first in the tab list.
        Tab::Linked(_) => None,
        Tab::Notebook(book) => book.path.as_deref(),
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
        self.remap_entry_state(old, new, w, cx);
        self.finish_remap(w, cx);
    }

    fn remap_entry_state(
        &mut self,
        old: &Path,
        new: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                doc.configure_editor(&self.settings, None, cx);
                if let Some(host) = &self.host {
                    host.send(doc.snapshot(ix == self.active));
                }
            }
            // Follow-up workspace edits can target a specific view before
            // the next frame, so publish the new path to every split now.
            if !moved.is_empty() {
                self.sync_linked(w, cx);
            }
            for (ix, old_path) in moved {
                self.moved_save(&old_path, ix, w, cx);
            }
            self.start_script_host(w, cx);
        } else {
            // Closing an owner promotes a sibling and shifts indices. Capture
            // all view IDs first, excluding whole models edited during Trash.
            self.sync_linked(w, cx);
            let ids = self
                .tabs
                .iter()
                .enumerate()
                .filter_map(|(ix, tab)| {
                    let Tab::Doc(doc) = &self.tabs[self.model_index(ix)?] else {
                        return None;
                    };
                    if !doc.path.as_ref()?.starts_with(old) || doc.dirty() {
                        return None;
                    }
                    let state = doc.editor.read(cx);
                    (!state.is_composing() && state.value() == doc.text).then(|| tab.tab_id())
                })
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                self.close_tabs(&ids, true, w, cx);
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
    }

    fn finish_remap(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_problems();
        self.sync_debug_markers(cx);
        self.sync_diagnostics(cx);
        self.title(w);
    }
}
