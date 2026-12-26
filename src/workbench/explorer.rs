//! Inline Explorer operations. Keep open text editors and their undo history
//! when a filesystem rename changes one or more document URIs.
use super::*;
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use workspace::{operations, transfer};
pub(super) mod by_extension;
mod deletion;
mod download;
mod find;
pub(super) mod naming;
mod outside;
mod pages;
pub(super) mod sections;
mod selection;
mod settings;
mod there;
mod transfers;
mod transfers_there;
mod undo;
mod watch;
#[cfg(feature = "smoke")]
pub(super) use transfers::HELD;
pub(super) use transfers::Review;
use undo::Origin;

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
    /// Files of another program that were on the clipboard at that time.
    passed: Vec<PathBuf>,
    copying: Option<transfers::CopyWork>,
    pub edit: Option<Edit>,
    /// On its way to the bin, or a change that another computer makes.
    trashing: Option<PathBuf>,
    pub typed: type_ahead::TypeAhead,
    /// The name was accepted because the keyboard went elsewhere. Stay there.
    left: bool,
    /// What desktop checks would show in other programs.
    #[cfg(feature = "smoke")]
    pub shown: Vec<PathBuf>,
    sequence: u64,
    pending: Option<Pending>,
    history: undo::History,
    pub find: find::Find,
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
    origin: Origin,
}

enum Kind {
    Create,
    Rename {
        to: PathBuf,
        stamp: document::Stamp,
    },
    Delete(deletion::Deletion),
    /// The flag opens a file that was copied on its own.
    Transfer(Box<transfer::Plan>, bool),
    /// Deleted items come back.
    Restore(std::sync::Arc<Vec<workspace::kept::Kept>>),
}

impl Operation {
    fn event(&self) -> Value {
        let mut event = json!({"type":"fileOperation", "path":self.path,"folder":self.folder});
        event["operation"] = match &self.kind {
            Kind::Transfer(plan, _) => return transfers::event(plan),
            Kind::Delete(plan) => return deletion::deleted_event(&plan.items),
            Kind::Restore(kept) => return undo::restored_event(kept),
            Kind::Create => json!("create"),
            Kind::Rename { to, .. } => {
                event["newPath"] = json!(to);
                json!("rename")
            }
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
        if let Some(pending) = self.pending.take() {
            self.history.put_back(pending.operation.origin);
        }
        if let Some(mut work) = self.copying.take() {
            self.history.put_back(std::mem::take(&mut work.origin));
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn steps(&self) -> [Vec<&str>; 2] {
        self.history.titles()
    }

    /// What tells that files are copied, also for a move to another disk: the
    /// row, its name, and the message after Cancel.
    pub(super) fn copying(&self) -> Option<[&'static str; 3]> {
        let work = self.copying.as_ref()?;
        Some(match work.moves {
            true => ["Moving files…", "Moving files, Cancel", "Move canceled."],
            false => ["Copying files…", "Copying files, Cancel", "Copy canceled."],
        })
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
        // The name stays open while another program is in front.
        cx.on_blur(&input.focus_handle(cx), window, |app, w, cx| {
            if w.is_window_active() && !view::popup_menu::is_open(w, cx) {
                app.leave_entry(w, cx);
            }
        })
        .detach();
        // The click that brings the window back can also move the keyboard,
        // and then no blur is reported.
        cx.observe_window_activation(window, |_, w, cx| {
            if !w.is_window_active() {
                return;
            }
            cx.spawn_in(w, async move |this, cx| {
                let settled = Duration::from_millis(150);
                cx.background_executor().timer(settled).await;
                let _ = this.update_here(cx, |app, w, cx| {
                    let focus = app.explorer.input.focus_handle(cx);
                    if w.is_window_active() && !focus.is_focused(w) {
                        app.leave_entry(w, cx);
                    }
                });
            })
            .detach();
        })
        .detach();
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            focus: cx.focus_handle().tab_stop(true),
            selection: Default::default(),
            clipboard: None,
            passed: vec![],
            copying: None,
            edit: None,
            trashing: None,
            typed: Default::default(),
            left: false,
            #[cfg(feature = "smoke")]
            shown: vec![],
            sequence: 0,
            pending: None,
            history: Default::default(),
            find: find::Find::new(window, cx),
        }
    }
}

/// The key that goes to the same folder of a joined row.
pub(super) fn compact(command: &str) -> Option<&'static str> {
    Some(match command {
        "previousCompressedFolder" => "left",
        "nextCompressedFolder" => "right",
        "firstCompressedFolder" => "home",
        "lastCompressedFolder" => "end",
        _ => return None,
    })
}

/// Keys that work only while Explorer has the keyboard.
pub(crate) fn keys(
    os: gpui::OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    use gpui::OperatingSystem::{Mac, Windows};
    let (mac, windows) = (os == Mac, os == Windows);
    [
        ("explorer.rename", "f2", true),
        ("explorer.trash", "delete", true),
        ("explorer.trash", "cmd-backspace", mac),
        ("explorer.delete", "shift-delete", !mac),
        ("explorer.delete", "cmd-alt-backspace", mac),
        (file_commands::FIND, "shift-alt-f", true),
        (file_commands::COPY_PATH, "cmd-alt-c", !windows),
        (file_commands::COPY_RELATIVE, "cmd-shift-alt-c", !windows),
        (file_commands::REVEAL, "cmd-alt-r", !windows),
    ]
    .into_iter()
    .filter_map(|(id, keys, wanted)| wanted.then_some((id, keys)))
}

impl Workbench {
    pub(super) fn explorer_command(
        &mut self,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(edit) = &self.explorer.edit
            && command == "explorer.rename"
            && self.explorer.input.focus_handle(cx).is_focused(w)
        {
            return self.cycle_name_part(edit.folder, cx);
        }
        if !self.side_visible(Sidebar::Explorer) {
            self.show_side(Sidebar::Explorer, w, cx);
        }
        // The root is only a starting point for dialogs then.
        if self.workspace.project.is_empty() {
            return self.message("info", "Open a folder first.", cx);
        }
        let root = &self.workspace.root;
        let cursor = self
            .explorer
            .selection
            .cursor
            .as_ref()
            .filter(|path| self.workspace.position(path).is_some());
        let path = cursor.unwrap_or(root).clone();
        match command {
            "explorer.cut" | "explorer.copy" => {
                self.capture_transfer(command == "explorer.cut", w, cx)
            }
            "explorer.paste" => self.paste_at(&path, w, cx),
            "explorer.selectAll" => {
                self.expanded = true;
                self.explorer.selection.all(&self.workspace);
                w.focus(&self.explorer.focus, cx);
                cx.notify();
            }
            "explorer.cancelCut" => {
                self.forget_copied(cx);
            }
            id if compact(id).is_some() => {
                let key = compact(id).unwrap();
                if let Some(part) = self.explorer.selection.beside(&self.workspace, key) {
                    self.explorer.selection.single(Some(part));
                    cx.notify();
                }
            }
            "explorer.download" => self.download_selected(w, cx),
            "explorer.trash" => self.delete_selected(true, w, cx),
            "explorer.delete" => self.delete_selected(false, w, cx),
            "explorer.collapse" => {
                self.end_edit();
                self.workspace.collapse_all();
                self.explorer.selection.single(None);
                w.focus(&self.explorer.focus, cx);
                cx.notify();
            }
            "explorer.file" | "explorer.folder" => {
                let parent = if self.is_folder(&path) {
                    &path
                } else {
                    path.parent().unwrap_or(root)
                };
                if let Err(error) = self.may_change(parent) {
                    return self.message("warn", format!("{error:#}"), cx);
                }
                self.edit_entry(
                    parent.to_owned(),
                    command == "explorer.folder",
                    false,
                    w,
                    cx,
                );
            }
            "explorer.rename" if !self.workspace.project.is_root(&path) => {
                if let Err(error) = self.may_change(&path) {
                    return self.message("warn", format!("{error:#}"), cx);
                }
                self.edit_entry(path.clone(), self.is_folder(&path), true, w, cx)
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
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        self.expanded = true;
        // The new row has no place between matches.
        if !rename && self.workspace.filtered() {
            self.close_file_search();
        }
        // A joined folder gets a row of its own for its name or first child.
        self.workspace.keep_apart(folder_of(&path, folder, rename));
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
            self.workspace.keep_apart(None);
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
        self.explorer.left = false;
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
                    self.end_edit();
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
        if self.explorer.find.input.focus_handle(cx).is_focused(w) {
            match key {
                "escape" => self.find_in_files_tree(tree_find::CLOSE, w, cx),
                "down" => w.focus(&self.explorer.focus, cx),
                _ => return false,
            }
            return true;
        }
        if !self.explorer.focus.is_focused(w) {
            return false;
        }
        let mods = event.keystroke.modifiers;
        let toggle = mods.secondary(cx);
        let redo = match key {
            "z" => Some(mods.shift),
            "y" if !mods.shift => Some(true),
            _ => None,
        };
        if let Some(redo) = redo.filter(|_| toggle && !mods.alt) {
            self.undo_files(redo, w, cx);
            return true;
        }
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
        let cursor = self.explorer.selection.cursor.clone();
        if !mods.modified()
            && let Some(part) = self.explorer.selection.beside(&self.workspace, key)
        {
            self.explorer.selection.single(Some(part));
            return true;
        }
        let mac = cfg!(target_os = "macos");
        if mac && key == "enter" && !mods.modified() {
            self.explorer_command("explorer.rename", w, cx);
            return true;
        }
        let key = match key {
            "down" if mac && mods.platform => "enter",
            key => key,
        };
        let rows = self.workspace.rows();
        let current = cursor.and_then(|path| self.workspace.position(&path));
        match key {
            "enter" if mods.control => {
                if let Some(row) = current.map(|ix| &rows[ix])
                    && !row.is_dir
                {
                    let path = row.path.clone();
                    self.open_to_side(&path, w, cx);
                }
            }
            "escape" if self.explorer.copying.is_some() || self.explorer.pending.is_some() => {
                self.explorer.cancel_pending();
                self.message("info", "File operation canceled.", cx);
            }
            "escape" if self.explorer.find.open => {
                self.find_in_files_tree(tree_find::CLOSE, w, cx);
            }
            "escape" if self.explorer.clipboard.is_some() => {
                self.forget_copied(cx);
            }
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
            "up" | "down" | "right" | "left" | "enter" | "space" | "home" | "end" | "pageup"
            | "pagedown" => {
                let mut next = current;
                if !self.expanded {
                    if matches!(key, "right" | "enter" | "down") {
                        self.expanded = true;
                    }
                    return true;
                }
                if !matches!(key, "right" | "left" | "enter" | "space") {
                    next = tree_find::step(self.found_rows(), rows.len(), current, key);
                } else if let Some(i) = current {
                    let row = &rows[i];
                    let path = row.path.clone();
                    match key {
                        "right" | "left" if row.branch() && (key == "right") != row.expanded => {
                            self.workspace.toggle(&path)
                        }
                        "right"
                            if row.expanded
                                && rows.get(i + 1).is_some_and(|e| e.depth > row.depth) =>
                        {
                            next = Some(i + 1)
                        }
                        "left" => next = self.workspace.parent(i),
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
            _ => return self.type_to_row(event, cx),
        }
        true
    }

    /// Close the name field. Joined folders come together again.
    fn end_edit(&mut self) -> bool {
        let open = self.explorer.edit.take().is_some();
        if open {
            self.workspace.keep_apart(None);
        }
        open
    }

    fn finish_entry(
        &mut self,
        edit: Edit,
        value: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let (names, folder) = naming::parts(value, edit.folder)?;
        let relative: PathBuf = names.iter().collect();
        ensure!(
            self.explorer.trashing.is_none(),
            "Another move is in progress"
        );
        let operation = if edit.rename {
            if edit.path.file_name() == Some(relative.as_ref()) {
                if self.end_edit() {
                    w.focus(&self.explorer.focus, cx);
                }
                return Ok(());
            }
            let to = edit.path.with_file_name(relative);
            if crate::remote::is(&to) {
                return self.rename_there(edit.path, to, w, cx);
            }
            let stamp = document::Stamp::read(&edit.path).context("Source no longer exists")?;
            Operation {
                path: edit.path,
                folder: edit.folder,
                kind: Kind::Rename { to, stamp },
                origin: Origin::User,
            }
        } else if crate::remote::is(&edit.path) {
            return self.create_there(edit.path.join(relative), folder, w, cx);
        } else {
            Operation {
                path: edit.path.join(relative),
                folder,
                kind: Kind::Create,
                origin: Origin::User,
            }
        };
        self.begin_file_operation(operation, w, cx)
    }

    /// Make an empty file of the workspace, which then opens.
    pub(super) fn create_file(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if crate::remote::is(path) {
            return self.create_there(path.to_owned(), false, w, cx);
        }
        let operation = Operation {
            path: path.to_owned(),
            folder: false,
            kind: Kind::Create,
            origin: Origin::User,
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

    fn is_folder(&self, path: &Path) -> bool {
        self.workspace.project.is_root(path) || crate::disk::is_dir(path)
    }

    fn validate_operation(&self, op: &Operation) -> Result<()> {
        ensure!(
            self.explorer.trashing.is_none(),
            "Another move is in progress"
        );
        let path = &op.path;
        let destination = match &op.kind {
            Kind::Transfer(plan, _) => return self.validate_transfer(plan),
            Kind::Delete(plan) => return self.validate_deletion(plan),
            Kind::Restore(kept) => return self.validate_restore(kept),
            Kind::Create => path,
            Kind::Rename { to, stamp } => {
                self.check_entry(path, false)?;
                ensure!(
                    document::Stamp::read(path) == Some(*stamp),
                    "Source changed during rename"
                );
                to
            }
        };
        ensure!(
            self.workspace.project.folder(destination).is_some()
                && !self.workspace.project.is_root(destination),
            "Outside workspace"
        );
        self.check_move_destination(destination)?;
        ensure!(
            operations::only_case(path, destination)
                || matches!(destination.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "“{}” is unavailable or already exists",
            name(destination)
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
        if self.host.is_none() || operation.origin.is_quiet() {
            return self.commit_file_operation(operation, Vec::new(), w, cx);
        }
        if self.end_edit() {
            w.focus(&self.explorer.focus, cx);
        }
        self.explorer.sequence += 1;
        let session = self.explorer.sequence;
        let mut event = operation.event();
        event["type"] = json!("prepareFileOperation");
        event["session"] = json!(session);
        // The host keeps the time that the setting gives. This is only for a
        // host that does not answer at all.
        let limit = self.settings.get("files.participants.timeout", "");
        let limit = Duration::from_millis(limit.as_u64().unwrap_or(60_000));
        let timeout = cx.spawn_in(w, async move |this, cx| {
            let limit = limit.saturating_add(Duration::from_secs(5));
            cx.background_executor().timer(limit).await;
            let _ = this.update_here(cx, |app, w, cx| {
                let done = app.finish_file_operation(session, Some(Vec::new()), None, w, cx);
                if let Err(error) = done {
                    app.message("error", format!("{error:#}"), cx);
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
        let operation = self.explorer.pending.take().unwrap().operation;
        let (failure, retry) = (operation.origin.failure(), operation.origin.retry());
        let result = match (error, changes) {
            (Some(error), _) => Err(anyhow!("{error}")),
            (None, Some(changes)) => self
                .validate_operation(&operation)
                .and_then(|()| self.commit_file_operation(operation, changes, w, cx)),
            // The user looked at the edits of an extension and said no.
            (None, None) => {
                self.explorer.history.put_back(operation.origin);
                Ok(())
            }
        };
        if result.is_err() {
            self.explorer.history.put_back(retry);
        }
        match failure {
            Some(failure) => result.context(failure),
            None => result,
        }
    }

    fn commit_file_operation(
        &mut self,
        op: Operation,
        changes: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Kind::Transfer(plan, open) = op.kind {
            return self.start_transfer(plan, open, changes, op.origin, w, cx);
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
        if let Kind::Delete(_) | Kind::Restore(_) = &op.kind {
            let edits = staged.into_iter().map(|(change, _)| change).collect();
            match op.kind {
                Kind::Delete(plan) => self.run_deletion(plan, edits, op.origin, w, cx)?,
                Kind::Restore(kept) => self.run_restore(kept, edits, op.origin, w, cx),
                _ => unreachable!(),
            }
            return Ok(());
        }
        let new = match &op.kind {
            Kind::Transfer(..) | Kind::Delete(_) | Kind::Restore(_) => unreachable!(),
            Kind::Create => {
                operations::create_path(root, path, op.folder)?;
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
                let new = operations::rename_path(root, path, to)?;
                self.finish_history_moves(history);
                self.remap_entry(path, Some(&new), w, cx);
                for (change, _) in &mut staged {
                    if change.path.starts_with(path) {
                        change.path = remap(&change.path, path, &new);
                    }
                }
                new
            }
        };
        self.along(|app| app.apply_changes(staged, w, cx));
        self.send(op.event());
        let step = match &op.kind {
            Kind::Rename { .. } => undo::moved(&[(path, &new)]),
            _ => undo::created(&new),
        };
        self.did(op.origin, step, w, cx);
        self.end_edit();
        let left = std::mem::take(&mut self.explorer.left);
        self.explorer.selection.single(Some(new.clone()));
        if matches!(op.kind, Kind::Create) && !op.folder {
            self.open_file(&new, None, w, cx);
        } else {
            if !left {
                w.focus(&self.explorer.focus, cx);
            }
            self.workspace.reveal(&new);
            if let Some(ix) = self.workspace.position(&new) {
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
                .filter(|t| !matches!(t, Tab::Unopened(_) | Tab::Image(_)))
                .any(|t| entry_path(t).is_some_and(|p| p.starts_with(destination))),
            "An editor at the destination is already open."
        );
        Ok(())
    }

    pub(super) fn check_entry(&self, path: &Path, delete: bool) -> Result<()> {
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
            !delete || !path.is_symlink(),
            "Use {} to delete symbolic links.",
            if cfg!(windows) {
                "File Explorer"
            } else if cfg!(target_os = "macos") {
                "Finder"
            } else {
                "a terminal"
            }
        );
        self.check_tabs(path, delete)
    }

    /// Whether everything that is open can go along with a file, or close.
    fn check_tabs(&self, path: &Path, delete: bool) -> Result<()> {
        for (ix, tab) in self.tabs.iter().enumerate() {
            if entry_path(tab).is_none_or(|p| !p.starts_with(path)) {
                continue;
            }
            if delete {
                ensure!(
                    matches!(tab, Tab::Doc(_)) || !tab.dirty(),
                    "Save or close {} before deleting it.",
                    tab.title()
                );
            } else {
                self.check_move(ix)?;
            }
        }
        Ok(())
    }
}

fn folder_of(path: &Path, folder: bool, rename: bool) -> Option<PathBuf> {
    (folder || !rename).then(|| path.to_owned())
}

fn entry_path(tab: &Tab) -> Option<&Path> {
    match tab {
        // Validate each file once against its writable document, including
        // when a linked view comes first in the tab list.
        Tab::Linked(_) | Tab::Twin(_) => None,
        Tab::Notebook(book) => book.path.as_deref(),
        Tab::Search(page) => page.path(),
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
        self.close_compared(old, w, cx);
        if let Some(new) = new {
            let pages = self.move_pages(old, new, w, cx);
            let mut moved = Vec::new();
            for (ix, tab) in self.tabs.iter_mut().enumerate() {
                let Tab::Doc(doc) = tab else { continue };
                let Some(path) = doc.path.as_ref().filter(|p| p.starts_with(old)) else {
                    continue;
                };
                moved.push((ix, path.clone()));
                let target = remap(path, old, new);
                if let Some(host) = &self.host {
                    host.send(json!({"type":"close","path":path}));
                }
                self.version += 1;
                doc.version = self.version;
                doc.title = name(&target);
                doc.path = Some(target);
                if doc.detect() {
                    doc.mode = None;
                    let grammar = doc.highlighter().to_owned();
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
            for (ix, old_path) in &moved {
                self.moved_save(old_path, *ix, w, cx);
            }
            self.move_notebooks(old, new);
            self.start_script_host(w, cx);
            self.reopen_moved(pages, &moved, w, cx);
        } else {
            // Closing an owner promotes a sibling and shifts indices. Capture
            // all view IDs first, excluding whole models edited during Trash.
            self.sync_linked(w, cx);
            let ids = self
                .tabs
                .iter()
                .enumerate()
                .filter_map(|(ix, tab)| {
                    let Some(doc) = self.model_index(ix).and_then(|ix| self.tabs[ix].doc()) else {
                        // Images, custom editors and notebooks close as well.
                        let gone = entry_path(tab).is_some_and(|path| path.starts_with(old));
                        return (gone && !tab.dirty()).then(|| tab.tab_id());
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
        if let Some(new) = new {
            self.move_kept_undo(old, new);
        }
        self.closed_editors.remap(old, new);
        self.view_states.closed.remap(old, new);
        self.view_states.books.remap(old, new);
        self.quick.opened.remap(old, new);
        self.navigation.remap(old, new);
        for problems in [&mut self.problems, &mut self.quiet_problems] {
            problems.retain(|problem| !problem.path.starts_with(old));
        }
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
