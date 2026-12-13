//! The native tab owns text input and unsaved state. The extension host owns
//! serializer data, binary outputs, and the association with the controller.
mod preview;
mod renderer;
mod selection;
mod status;
use selection::Selection;
mod view;

use super::*;
use crate::host::notebook::{Action, Cell as CellData, Edit, Kernel, NotebookEvent};
use gpui::{App, ScrollHandle, Subscription};

struct Cell {
    handle: u64,
    markup: bool,
    language: String,
    editor: Entity<EditorState>,
    sent: SharedString,
    output: String,
    browsers: BTreeMap<usize, renderer::Browser>,
    rendered: Vec<preview::Output>,
    rendering: Option<Task<()>>,
    running: bool,
    success: Option<bool>,
    status: Option<Box<status::Bar>>,
    _subscriptions: [Subscription; 2],
}

pub(super) struct Notebook {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) dirty: bool,
    pub(super) path: Option<PathBuf>,
    pub(super) untitled_uri: Option<String>,
    pub(super) view_type: String,
    pub(super) kernel: Kernel,
    language: String,
    cells: Vec<Cell>,
    budget: preview::Budget,
    next_handle: u64,
    pub(super) selection: Selection,
    scroll: ScrollHandle,
    viewport: Option<std::ops::Range<usize>>,
    pub(super) revision: u64,
    saving_as: Option<PathBuf>,
    saving: Option<bool>, // whether to close after a successful save
    disconnected: bool,
}

impl Notebook {
    pub(super) fn cell_handle(&self, index: usize) -> Option<u64> {
        self.cells.get(index).map(|cell| cell.handle)
    }

    pub(super) fn saving(&self) -> bool {
        self.saving.is_some()
    }

    pub(super) fn focus(
        &self,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        if let Some(cell) = self.cells.get(self.selection.focus) {
            window.focus(&cell.editor.focus_handle(cx), cx);
        } else {
            window.focus(fallback, cx);
        }
    }

    fn accepts(&self, edit: &Edit, cx: &App) -> bool {
        if self.revision != edit.revision
            || self.disconnected
            || self.saving()
            || !self
                .cells
                .iter()
                .map(|c| c.handle)
                .eq(edit.before.iter().copied())
            || self.cells.iter().any(|c| {
                c.running || c.editor.read(cx).is_composing() || c.editor.read(cx).value() != c.sent
            })
        {
            return false;
        }
        let mut end = 0;
        let mut handle = self.next_handle;
        for splice in &edit.splices {
            if splice.index < end
                || splice.index > self.cells.len()
                || splice.count > self.cells.len() - splice.index
            {
                return false;
            }
            end = splice.index + splice.count;
            for cell in &splice.cells {
                if cell.handle != handle
                    || cell.text.contains('\0')
                    || cell.text.len() > 16 * 1024 * 1024
                {
                    return false;
                }
                handle += 1;
            }
        }
        true
    }

    fn selection_event(&self) -> Value {
        json!({"type":"notebook","op":"select","id":self.id,
               "selections":self.selection.ranges})
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.revision += 1;
    }

    fn saved(&mut self, revision: u64, clean: bool) -> bool {
        let close = self.saving.take().unwrap_or(false);
        if !clean || self.revision != revision {
            return false;
        }
        self.dirty = false;
        close
    }
}

impl Workbench {
    pub(super) fn notebook_index(&self, path: &Path) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| matches!(t, Tab::Notebook(b) if b.path.as_deref() == Some(path)))
    }

    pub(super) fn notebook_by_id(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| matches!(t, Tab::Notebook(b) if b.id == id))
    }

    pub(super) fn disconnect_notebooks(&mut self) {
        for tab in &mut self.tabs {
            if let Tab::Notebook(book) = tab {
                book.disconnected = true;
                book.kernel = Kernel::default();
                book.saving_as = None;
                book.saving = None;
                for cell in &mut book.cells {
                    cell.running = false;
                    cell.browsers.clear();
                    cell.status = None;
                }
            }
        }
    }

    pub(super) fn open_notebook(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if let Some(ix) = self.notebook_index(&path) {
            self.activate(ix, false, window, cx);
        } else if self.host.is_none() {
            self.message("info", "Load a notebook extension first.", cx);
        } else if self.index(&path).is_some_and(|i| self.tabs[i].dirty()) {
            self.message(
                "warn",
                "Save the file before reopening it as a notebook.",
                cx,
            );
        } else {
            self.send(json!({"type":"notebook","op":"open","path":path}));
        }
    }

    fn make_cell(
        data: CellData,
        id: &str,
        budget: &preview::Budget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Cell {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(data.language.clone())
                .line_number(false)
                .soft_wrap(data.markup)
                .default_value(data.text)
        });
        let change = cx.subscribe_in(
            &editor,
            window,
            |this, editor, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                for tab in &mut this.tabs {
                    let Tab::Notebook(book) = tab else { continue };
                    let Some(cell) = book.cells.iter_mut().find(|c| c.editor == *editor) else {
                        continue;
                    };
                    let handle = cell.handle;
                    cell.sent = editor.read(cx).value();
                    book.changed();
                    let event = json!({"type":"notebook","op":"text","id":book.id,"handle":handle,
                                   "text":editor.read(cx).value().as_ref()});
                    this.send(event);
                    this.title(window);
                    cx.notify();
                    break;
                }
            },
        );
        let handle = data.handle;
        let notebook = id.to_owned();
        let focus = cx.on_focus(&editor.focus_handle(cx), window, move |this, _, cx| {
            if let Some(Tab::Notebook(book)) = this.tabs.get_mut(this.active)
                && book.id == notebook
                && let Some(index) = book.cells.iter().position(|cell| cell.handle == handle)
                && book.selection.focus != index
            {
                book.selection = Selection::single(index, book.cells.len());
                let event = book.selection_event();
                this.send(event);
                cx.notify();
            }
        });
        let mut cell = Cell {
            handle,
            markup: data.markup,
            language: data.language,
            sent: editor.read(cx).value(),
            editor,
            output: data.output,
            browsers: BTreeMap::new(),
            rendered: Vec::new(),
            rendering: None,
            running: false,
            success: None,
            status: None,
            _subscriptions: [change, focus],
        };
        cell.update_previews(data.previews, id, budget, window, cx);
        cell
    }

    pub(super) fn notebook_command(
        &mut self,
        command: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            "openNotebook" | "newNotebook" if self.host.is_none() => {
                self.message("info", "Load a notebook extension first.", cx)
            }
            "newNotebook" => {
                if self.require_trust(cx) {
                    self.send(json!({"type":"notebook","op":"new"}));
                }
            }
            "openNotebook" => self.prompt(command, window, cx),
            "asNotebook" => {
                if let Some(path) = self.active_path().map(Path::to_owned) {
                    self.open_notebook(&path, window, cx);
                } else {
                    self.message("info", "Select a saved file first.", cx);
                }
            }
            _ => self.cell_action(command, None, window, cx),
        }
    }

    pub(super) fn select_cell_header(
        &mut self,
        handle: u64,
        extend: bool,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(index) = book.cells.iter().position(|cell| cell.handle == handle) else {
            return;
        };
        let next = book
            .selection
            .click(index, extend, toggle, book.cells.len());
        let changed = book.selection.ranges != next.ranges;
        book.selection = next;
        book.focus(&self.focus, window, cx);
        if changed {
            let event = book.selection_event();
            self.send(event);
        }
        cx.notify();
    }

    fn cell_action(
        &mut self,
        command: &str,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            self.message("info", "Open a notebook first.", cx);
            return;
        };
        if book.disconnected {
            self.message("error", "The notebook extension host has stopped.", cx);
            return;
        }
        if command == "saveNotebookAs" {
            self.prompt_notebook_as(self.active, false, window, cx);
            return;
        }
        let operation = match command {
            "notebook.selectKernel" => Some("selectKernel"),
            "notebook.openVariablesView" => Some("variables"),
            "notebook.interruptExecution" => Some("interrupt"),
            _ => None,
        };
        if let Some(op) = operation {
            let event = json!({"type":"notebook","id":book.id,"op":op});
            self.send(event);
            return;
        }
        if command == "runCell" && book.kernel.busy {
            self.message("info", "The notebook is already running.", cx);
            return;
        }
        if command == "runCell" && book.saving_as.is_some() {
            self.message(
                "info",
                "Wait for Save As to finish before starting a cell.",
                cx,
            );
            return;
        }
        if command == "selectAllCells" && !book.cells.is_empty() {
            let ranges = std::iter::once(0..book.cells.len()).collect();
            book.selection = Selection::new(ranges, Some(book.selection.focus), book.cells.len());
            book.focus(&self.focus, window, cx);
            let event = book.selection_event();
            self.send(event);
            cx.notify();
            return;
        }
        let mut targets = book.selection.indices();
        // A row action outside the selection targets that row alone. An
        // empty selection from an extension must never run the nearby cell.
        let outside = index.is_some_and(|ix| !targets.contains(&ix));
        let index = index.unwrap_or(book.selection.focus);
        if outside {
            if index >= book.cells.len() {
                return;
            }
            targets = std::collections::BTreeSet::from([index]);
        }
        let event = match command {
            "addCode" | "addMarkdown" => {
                let index = (index + 1).min(book.cells.len());
                let markup = command == "addMarkdown";
                let language = if markup {
                    "markdown".into()
                } else {
                    book.language.clone()
                };
                let handle = book.next_handle;
                book.next_handle += 1;
                let event = json!({"type":"notebook","op":"insert","id":book.id,"index":index,
                                   "handle":handle,"markup":markup,"language":language});
                book.cells.insert(
                    index,
                    Self::make_cell(
                        CellData {
                            handle,
                            language,
                            markup,
                            text: String::new(),
                            output: String::new(),
                            previews: vec![],
                        },
                        &book.id,
                        &book.budget,
                        window,
                        cx,
                    ),
                );
                book.clear_moved_status();
                book.changed();
                book.selection = Selection::single(index, book.cells.len());
                event
            }
            "deleteCell" if !targets.is_empty() => {
                if targets
                    .iter()
                    .any(|&i| book.cells[i].running || book.cells[i].editor.read(cx).is_composing())
                {
                    self.message(
                        "warn",
                        "Finish editing or stop the selected cells before deleting them.",
                        cx,
                    );
                    return;
                }
                let first = *targets.first().unwrap();
                let handles: Vec<_> = targets.iter().map(|&i| book.cells[i].handle).collect();
                let mut i = 0;
                book.cells.retain(|_| {
                    let keep = !targets.contains(&i);
                    i += 1;
                    keep
                });
                book.clear_moved_status();
                book.changed();
                book.selection = Selection::single(first, book.cells.len());
                json!({"type":"notebook","op":"remove","id":book.id,"handles":handles})
            }
            "runCell" if !targets.is_empty() => {
                let cancel = targets.iter().any(|&i| book.cells[i].running);
                let handles: Vec<_> = targets
                    .iter()
                    .map(|&i| &book.cells[i])
                    .filter(|c| !c.markup && (!cancel || c.running))
                    .map(|c| c.handle)
                    .collect();
                if handles.is_empty() {
                    self.message("info", "Select a code cell first.", cx);
                    return;
                }
                if outside {
                    book.selection = Selection::single(index, book.cells.len());
                }
                let op = if cancel { "cancel" } else { "run" };
                json!({"type":"notebook","op":op,"id":book.id,"handles":handles})
            }
            _ => {
                self.message("info", "Select a code cell first.", cx);
                return;
            }
        };
        book.focus(&self.focus, window, cx);
        if !book.cells.is_empty() {
            book.scroll.scroll_to_item(book.selection.focus);
        }
        let selection = book.selection_event();
        // Controllers inspect the current selections when execution starts.
        if command == "runCell" {
            self.send(selection);
            self.send(event);
        } else {
            self.send(event);
            self.send(selection);
        }
        self.title(window);
        cx.notify();
    }

    pub(super) fn prompt_notebook_as(
        &mut self,
        ix: usize,
        close: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return;
        };
        if book.disconnected || self.host.is_none() {
            self.message("error", "Notebook extension host disconnected", cx);
            return;
        }
        let target = host::SaveTarget::Notebook {
            path: book.path.clone(),
            id: book.id.clone(),
            revision: book.revision,
        };
        let reason = if close {
            saving::Reason::Close
        } else {
            saving::Reason::Manual
        };
        self.prompt_workspace_save(target, reason, window, cx);
    }

    pub(super) fn save_notebook_as(
        &mut self,
        ix: usize,
        path: PathBuf,
        close: bool,
    ) -> anyhow::Result<()> {
        let (_, action) = self.notebook_save_as_action(ix, path)?;
        if let Tab::Notebook(book) = &mut self.tabs[ix] {
            book.saving = Some(close);
        }
        self.send(action);
        Ok(())
    }

    pub(super) fn notebook_save_as_action(
        &mut self,
        ix: usize,
        path: PathBuf,
    ) -> anyhow::Result<(PathBuf, Value)> {
        let parent = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Missing destination folder"))?;
        let name = path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Missing notebook name"))?;
        let path = workspace::canonicalize(parent)?.join(name);
        anyhow::ensure!(
            self.index(&path).is_none() && self.notebook_index(&path).is_none(),
            "The destination is open in another tab"
        );
        anyhow::ensure!(
            !path.try_exists()?,
            "Destination already exists. Choose a new notebook name."
        );
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            anyhow::bail!("Notebook closed")
        };
        anyhow::ensure!(
            !book.disconnected && self.host.is_some(),
            "Notebook extension host disconnected"
        );
        anyhow::ensure!(
            !book.saving() && !book.kernel.busy && !book.cells.iter().any(|cell| cell.running),
            "Wait for the notebook save or execution to finish."
        );
        book.saving = Some(false);
        book.saving_as = Some(path.clone());
        let event = json!({"type":"notebook","op":"saveAs","path":path,"id":book.id,"cell":book.selection.focus,"selections":book.selection.ranges});
        Ok((path, event))
    }

    pub(super) fn save_notebook(&mut self, ix: usize, close: bool) -> anyhow::Result<()> {
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            unreachable!()
        };
        anyhow::ensure!(
            !book.disconnected,
            "The notebook extension host has stopped. Copy the changed cells before closing."
        );
        if book.saving.is_some() {
            anyhow::bail!("This notebook is already being saved.");
        }
        book.saving = Some(close);
        let event = json!({"type":"notebook","op":"save","id":book.id});
        self.send(event);
        Ok(())
    }

    pub(super) fn close_notebook(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Notebook(book) = &self.tabs[ix] else {
            return;
        };
        if book.saving.is_some() {
            self.message("info", "Wait for the notebook save to finish.", cx);
            return;
        }
        if !book.dirty {
            self.remove(ix, window, cx);
            return;
        }
        let id = book.id.clone();
        let ask = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", book.title),
            Some("Unsaved cells and results will be lost."),
            &["Save", "Cancel", "Don't Save"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = ask.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(ix) = this.notebook_by_id(&id) else {
                    return;
                };
                match answer {
                    Ok(0) => {
                        if matches!(&this.tabs[ix], Tab::Notebook(book) if book.path.is_none()) {
                            this.prompt_notebook_as(ix, true, window, cx);
                        } else if let Err(e) = this.save_notebook(ix, true) {
                            this.message("error", e.to_string(), cx);
                        }
                    }
                    Ok(2) => this.remove(ix, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    // Preflight every notebook before touching the first. Ranges refer to
    // the original ordering. Retained cells keep their editor, undo history,
    // previews and focus handles when other cells move around them.
    pub(super) fn apply_notebook_edits(
        &mut self,
        edits: Vec<Edit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Vec<std::ops::Range<usize>>>> {
        if !self.trust.trusted || edits.is_empty() {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let mut checked = Vec::new();
        for edit in edits {
            let ix = self.notebook_by_id(&edit.id)?;
            let Tab::Notebook(book) = &self.tabs[ix] else {
                return None;
            };
            if !seen.insert(ix) || !book.accepts(&edit, cx) {
                return None;
            }
            checked.push((ix, edit));
        }
        let mut selections = Vec::new();
        for (ix, edit) in checked {
            let Tab::Notebook(book) = &mut self.tabs[ix] else {
                unreachable!()
            };
            let selected = book.cells.get(book.selection.focus).map(|cell| cell.handle);
            let structural = !edit.splices.is_empty();
            for splice in edit.splices.into_iter().rev() {
                book.next_handle += splice.cells.len() as u64;
                let added = splice
                    .cells
                    .into_iter()
                    .map(|data| Self::make_cell(data, &book.id, &book.budget, window, cx));
                book.cells
                    .splice(splice.index..splice.index + splice.count, added);
            }
            book.revision += 1;
            book.dirty |= edit.dirty;
            if structural {
                book.clear_moved_status();
                book.selection = book
                    .selection
                    .remap(&edit.before, book.cells.iter().map(|c| c.handle));
                if !book.cells.is_empty() {
                    book.scroll.scroll_to_item(book.selection.focus);
                }
                if ix == self.active
                    && book.cells.get(book.selection.focus).map(|c| c.handle) != selected
                {
                    book.focus(&self.focus, window, cx);
                }
            }
            selections.push(book.selection.ranges.clone());
        }
        self.sync_tabs();
        self.title(window);
        cx.notify();
        Some(selections)
    }

    pub(super) fn notebook_event(
        &mut self,
        event: NotebookEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NotebookEvent { id, action } = event;
        if let Action::Opened {
            placement,
            path,
            untitled_uri,
            title,
            dirty,
            revision,
            next_handle,
            source,
            reopen,
            cell,
            selections,
            view_type,
            kernel,
            language,
            cells,
        } = action
        {
            let mut replace = None;
            let mut close = false;
            if let Some(source) = source {
                let Some(path) = path.as_ref() else { return };
                let index = self.notebook_by_id(&source.id);
                let collision = self.index(path).is_some() || self.notebook_index(path).is_some();
                if let Some(ix) = index
                    && let Tab::Notebook(book) = &mut self.tabs[ix]
                    && book.saving_as.as_ref() == Some(path)
                {
                    close = book.saving == Some(true);
                    book.saving = None;
                    book.saving_as = None;
                    if source.unchanged
                        && book.revision == source.revision
                        && !collision
                        && !book.kernel.busy
                        && !book
                            .cells
                            .iter()
                            .any(|cell| cell.running || cell.editor.read(cx).is_composing())
                    {
                        replace = Some(ix);
                    }
                }
                self.workspace.refresh();
                self.refresh_git(cx);
                self.record_recent(recent::Entry::File(path.clone()), cx);
                if replace.is_none() {
                    self.send(json!({"type":"notebook","op":"close","id":id}));
                    self.message("warn", format!("Saved a copy at {}. The original editor was kept because the notebook or destination changed.",path.display()),cx);
                    return;
                }
                self.send(json!({"type":"notebook","op":"close","id":source.id}));
            }
            if let Some(ix) = path.as_deref().and_then(|path| self.index(path)) {
                if reopen.is_some() {
                    self.send(json!({"type":"notebook","op":"close","id":id}));
                    return;
                }
                // Deserialization is asynchronous. The user may have started editing meanwhile.
                if self.tabs[ix].dirty() || self.detached_unsynced(ix, cx) {
                    self.send(json!({"type":"notebook","op":"close","id":id}));
                    self.message("warn", "Save your changes before opening the notebook.", cx);
                    return;
                }
                // Switching editor types does not close the file.
                self.active = self.discard_tab(ix, window, cx);
            }
            let next_handle = next_handle.unwrap_or(cells.len() as u64);
            let selection = Selection::new(selections, cell, cells.len());
            let budget = Default::default();
            let cells = cells
                .into_iter()
                .map(|data| Self::make_cell(data, &id, &budget, window, cx))
                .collect::<Vec<_>>();
            if let Some(path) = &path {
                self.workspace.reveal(path);
            }
            let scroll = ScrollHandle::default();
            if !cells.is_empty() {
                scroll.scroll_to_item(selection.focus);
            }
            let tab = Tab::Notebook(Box::new(Notebook {
                id,
                title: path
                    .as_deref()
                    .map(name)
                    .or(title)
                    .unwrap_or_else(|| "Untitled".into()),
                path,
                untitled_uri,
                view_type,
                kernel,
                language,
                cells,
                budget,
                next_handle,
                selection,
                scroll,
                viewport: None,
                revision,
                dirty,
                saving: None,
                saving_as: None,
                disconnected: false,
            }));
            if let Some(ix) = replace {
                self.tabs[ix] = tab;
                if close {
                    self.remove(ix, window, cx);
                } else if self.active == ix {
                    self.activate(ix, false, window, cx);
                } else {
                    self.sync_tabs();
                }
                return;
            }
            self.tabs.push(tab);
            let index = self.place_tab(self.tabs.len() - 1, placement, false, window, cx);
            if let Some(slot) = reopen {
                self.place_reopened(index, *slot);
            }
            return;
        }
        let Some(ix) = self.notebook_by_id(&id) else {
            return;
        };
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        match action {
            Action::Opened { .. } => unreachable!(),
            Action::Reveal {
                placement,
                cell,
                selections,
            } => {
                if cell.is_some() || !selections.is_empty() {
                    book.selection = Selection::new(selections, cell, book.cells.len());
                    if !book.cells.is_empty() {
                        book.scroll.scroll_to_item(book.selection.focus);
                    }
                }
                self.place_tab(ix, placement, false, window, cx);
                return;
            }
            Action::Position {
                cell,
                select,
                selections,
            } => {
                let index = cell.min(book.cells.len().saturating_sub(1));
                if !book.cells.is_empty() {
                    book.scroll.scroll_to_item(index);
                }
                if select {
                    let focused = ix == self.active
                        && book
                            .cells
                            .get(book.selection.focus)
                            .is_some_and(|cell| cell.editor.focus_handle(cx).is_focused(window));
                    book.selection = Selection::new(selections, Some(index), book.cells.len());
                    if focused {
                        book.focus(&self.focus, window, cx);
                    }
                }
                cx.notify();
                return;
            }
            Action::Status {
                index,
                handle,
                revision,
                left,
                right,
            } => {
                if let Some(cell) = book
                    .cells
                    .get_mut(index)
                    .filter(|cell| cell.handle == handle)
                {
                    cell.status =
                        status::Bar::from_update(id, index, handle, revision, left, right);
                    cx.notify();
                }
                return;
            }
            Action::RendererMessage {
                token,
                renderer_id,
                message,
            } => {
                book.post_renderer_message(&token, renderer_id.as_deref(), &message);
                return;
            }
            Action::Output {
                preserve_preview,
                handle,
                output,
                previews,
                running,
                success,
                dirty,
            } => {
                if let Some(cell) = book.cells.iter_mut().find(|c| c.handle == handle) {
                    if !preserve_preview {
                        cell.output = output;
                        cell.update_previews(previews, &id, &book.budget, window, cx);
                    }
                    cell.running = running;
                    cell.success = success;
                    book.dirty |= dirty;
                }
            }
            Action::Saved { clean, revision } => {
                if book.saved(revision, clean) {
                    self.remove(ix, window, cx);
                }
                self.refresh_git(cx);
            }
            Action::Failed { message } => {
                book.saving_as = None;
                book.saving = None;
                self.message("error", message, cx);
            }
        }
        self.title(window);
        cx.notify();
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    pub(super) fn has_renderer(&self) -> bool {
        self.cells.iter().any(|cell| !cell.browsers.is_empty())
    }

    pub(super) fn has_rich_output(&self) -> bool {
        self.cells.iter().any(|cell| {
            matches!(
                cell.rendered.as_slice(),
                [preview::Output::Markdown(_), preview::Output::Raster(_)]
            )
        })
    }

    pub(super) fn has_output(&self, text: &str) -> bool {
        self.cells
            .iter()
            .any(|cell| cell.success == Some(true) && cell.output == text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_save_reply_never_clears_new_changes_or_closes_the_tab() {
        let mut book = Notebook {
            id: "book".into(),
            title: "notes".into(),
            path: Some("notes.gpnb".into()),
            untitled_uri: None,
            view_type: "test".into(),
            kernel: Kernel::default(),
            language: "plaintext".into(),
            cells: vec![],
            budget: Default::default(),
            next_handle: 0,
            selection: Selection::single(0, 0),
            scroll: ScrollHandle::default(),
            viewport: None,
            revision: 1,
            dirty: true,
            saving: Some(true),
            saving_as: None,
            disconnected: false,
        };
        book.changed();
        assert!(!book.saved(1, true));
        assert!(book.dirty);
        book.saving = Some(true);
        assert!(!book.saved(2, false));
        assert!(book.dirty);
        book.saving = Some(true);
        assert!(book.saved(2, true));
        assert!(!book.dirty);
    }
}
