//! The native tab owns text input and unsaved state. The extension host owns
//! serializer data, binary outputs, and the association with the controller.
mod anchors;
mod ansi;
mod arrange;
mod behind;
mod cell_menu;
mod cell_text;
mod commands;
pub(super) mod compare;
mod context;
mod cursors;
mod drafts;
mod drag;
pub(super) mod extent;
mod failures;
mod find;
mod folding;
mod interactive;
mod kept;
mod keys;
pub(super) mod languages;
mod layout;
mod links;
mod look;
mod moves;
mod opening;
mod options;
mod outline;
pub(super) mod output_preview;
mod outputs;
mod paging;
mod parts;
mod pictures;
mod places;
mod plain;
mod preferences;
mod preview;
mod renderer;
mod replays;
mod repls;
mod runs;
pub use repls::handles as is_repl_command;
mod selection;
mod spoken;
#[cfg(feature = "smoke")]
pub(super) mod staged;
mod status;
mod sticky;
mod stops;
mod stroke;
mod text;
mod texts;
mod timing;
mod twins;
pub(super) mod variables;
use selection::Selection;
mod view;
mod whole_output;
pub(super) use commands::{Copied, handles};
pub(super) use context::State;
pub(super) use drafts::Drafts;
#[cfg(feature = "smoke")]
pub(super) use find::Filter;
pub(super) use find::{Reading, is_local};
pub use keys::bind;
pub(super) use keys::{Pressed, key_of, listed};
#[cfg(feature = "smoke")]
pub(super) use layout::PROFILE;
pub(super) use layout::{GUIDED, Labels};
pub(super) use outline::{Before, SectionAction, Shown};
pub(super) use places::Place;
pub(super) use preferences::{has_tag, preferences};
pub(super) use sticky::TOGGLE as STICKY;
pub(super) use texts::INDENTATION;
#[cfg(feature = "smoke")]
pub(super) use variables::COPY as COPY_VALUE;
pub(super) use variables::{RowCommand, Variables};

use super::*;
use crate::host::notebook::{
    Action, Address, Cell as CellData, Edit, Kernel, LastRun, NotebookEvent,
};
use cell_text::Home;
use gpui::{App, ScrollHandle, Subscription};
use gpui_kit::component::text::TextViewState;
use std::collections::BTreeSet;

struct Cell {
    handle: u64,
    markup: bool,
    language: String,
    editor: Entity<EditorState>,
    /// The same text as languages know it.
    doc: Document,
    sent: SharedString,
    output: SharedString,
    rendered: Vec<preview::Part>,
    rendering: Option<Task<()>>,
    running: bool,
    success: Option<bool>,
    last: LastRun,
    /// A debugger has stopped in it, so the time of this run says nothing.
    paused: bool,
    status: Option<Box<status::Bar>>,
    look: look::Look,
    extent: extent::Extent,
    /// What the host knows of the look.
    told: look::Told,
    told_choices: cell_text::Choices,
    /// What `editor.lineNumbers` says for its language.
    numbers: document::LineNumbers,
    /// The highest heading in a Markdown cell.
    level: Option<u8>,
    /// The parsed text of a Markdown cell, from when it was first shown.
    formatted: std::cell::OnceCell<Entity<TextViewState>>,
    pictures: pictures::Pictures,
    formulas: formulas::Formulas,
    /// Only in a twin.
    source: Option<twins::Source>,
    _focus: Subscription,
}

pub(super) struct Notebook {
    pub(super) id: String,
    /// The name of this editor. The first one has that of the notebook.
    pub(super) view: String,
    /// Whether the last step that moved cells tells every editor which of them
    /// are selected.
    aims: bool,
    pub(super) title: String,
    pub(super) dirty: bool,
    /// What is in the file, as long as undo can bring that back.
    kept: Option<kept::Kept>,
    pub(super) path: Option<PathBuf>,
    /// The address if it is no file on the disk.
    pub(super) untitled_uri: Option<String>,
    /// An extension keeps it, in a file system of its own.
    provided: bool,
    pub(super) view_type: String,
    pub(super) kernel: Kernel,
    language: String,
    address: Option<Address>,
    cells: Vec<Cell>,
    /// The box of an interactive window or a REPL.
    prompt: Option<Box<interactive::Prompt>>,
    /// The cell that the notebook stands for instead of the one in use.
    turn: Option<u64>,
    budget: preview::Budget,
    next_handle: u64,
    pub(super) selection: Selection,
    /// The keyboard is in the list of cells or in the text of one.
    list: Option<FocusHandle>,
    in_text: bool,
    /// The outputs of the selected cell have the keyboard.
    outputs: Option<FocusHandle>,
    folded: BTreeSet<u64>,
    history: arrange::History,
    find: Option<Box<find::Find>>,
    marked: find::Marked,
    /// What the Search view has found here.
    searched: find::Searched,
    /// The cursors in several cells.
    session: Option<Box<cursors::Session>>,
    /// How many groups of editors undo or redo steps on their own now.
    replaying: usize,
    /// Whether the last step of all cells was one back.
    undoing: bool,
    /// Cells that undo can bring back.
    retired: BTreeMap<u64, Cell>,
    last_failed: Option<u64>,
    /// The output that a command is for, and its cell.
    picked: Option<(u64, String)>,
    /// The cell whose outputs are all selected.
    all_outputs: Option<u64>,
    /// The output that the tab for one shows.
    preview: Option<Box<preview::Part>>,
    scroll: ScrollHandle,
    going: Option<places::Going>,
    last_place: Option<Place>,
    outline: outline::Outline,
    sticky: sticky::Sticky,
    follow: extent::Follow,
    viewport: Option<std::ops::Range<usize>>,
    /// Draws running times again after a moment.
    clock: Option<Task<()>>,
    pub(super) revision: u64,
    saving_as: Option<PathBuf>,
    saving: Option<bool>, // whether to close after a successful save
    disconnected: bool,
    draft: drafts::Draft,
    behind: behind::Behind,
}

/// Commands that the palette leaves out, as in VS Code. Their lists and menus
/// offer them.
pub(super) fn is_listed_elsewhere(id: &str) -> bool {
    texts::is_listed_elsewhere(id) || outline::is_in_menus(id) || compare::handles(id)
}

impl Notebook {
    /// Whether the cells have the keyboard, and not the text of one.
    pub(super) fn has_list_keys(&self, w: &Window) -> bool {
        self.list.as_ref().is_some_and(|list| list.is_focused(w))
    }

    /// Whether it has no place yet, so that saving asks for one.
    pub(super) fn is_draft(&self) -> bool {
        self.path.is_none() && !self.provided
    }

    pub(super) fn cell_handle(&self, index: usize) -> Option<u64> {
        self.cells.get(index).map(|cell| cell.handle)
    }

    /// The text of each cell and its language.
    #[cfg(feature = "smoke")]
    pub(super) fn code(&self) -> impl Iterator<Item = (&Entity<EditorState>, &str)> {
        self.faces()
            .map(|cell| (&cell.editor, cell.language.as_str()))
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
        if let Some(cell) = self
            .chosen()
            .filter(|cell| self.in_text && cell.shows_text())
        {
            window.focus(&cell.editor.focus_handle(cx), cx);
        } else {
            window.focus(self.list.as_ref().unwrap_or(fallback), cx);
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
            || self
                .cells
                .iter()
                .any(|c| c.editor.read(cx).is_composing() || c.editor.read(cx).value() != c.sent)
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
        json!({"type":"notebook","op":"select","id":self.id,"view":self.view,
               "selections":self.selection.ranges})
    }

    fn changed(&mut self) {
        self.soil(true);
        self.revision += 1;
        if self.saving() {
            // The file gets something else than it had.
            self.kept = None;
        }
    }

    /// Whether there is something new to save.
    fn soil(&mut self, dirty: bool) {
        self.dirty |= dirty && !self.is_scratch();
        if dirty {
            self.draft.changed();
        }
    }

    fn saved(&mut self, revision: u64, clean: bool) -> bool {
        let close = self.saving.take().unwrap_or(false);
        if !clean || self.revision != revision {
            self.changed_for_good();
            return false;
        }
        self.keep();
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
            if let Some(book) = tab.book_mut() {
                book.disconnected = true;
                book.kernel = Kernel::default();
                book.saving_as = None;
                book.saving = None;
                for cell in &mut book.cells {
                    cell.running = false;
                    cell.fail_pages();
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
            self.activate(ix, window, cx);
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

    /// An editor for the text of a cell, with what follows its changes.
    fn make_face(
        &mut self,
        (handle, language): (u64, &str),
        text: String,
        home: &Home,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> arrange::Face {
        let kept = home.kept.borrow_mut().remove(&handle);
        let place = settings::cells::place(home.path.as_deref());
        let (editor, history) = kept.unwrap_or_else(|| {
            let editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language(document::highlighter(language).to_owned())
                    .auto_close(false)
                    // The notebook has one find box for all cells.
                    .searchable(false)
                    .indent_guides(false)
                    .line_number(false)
                    // A cell is as tall as its text.
                    .scroll_beyond_last_line(Some(0))
                    .default_value(text)
            });
            bound::born(&editor, window, cx);
            ruler::silence(&editor, cx);
            (editor, Default::default())
        });
        let sent = editor.read(cx).value();
        let saved = document::FileContents {
            text: sent.clone(),
            ..Default::default()
        };
        let title = home.title.clone();
        let mut doc = self.new_text(None, title, language, saved, editor.clone(), window, cx);
        doc.address = home.key(handle);
        doc.place = Some(place);
        doc.eol_history = history;
        doc.mode = Some(language.to_owned());
        // Settings of the folder that the notebook is in count.
        let path = home.path.as_deref();
        doc.indent_defaults = self.settings.cell_indentation(path, language);
        doc.indent = doc.indent_defaults.resolve(&sent);
        doc.default_cursor_style = self.settings.cursor_style(doc.place(), language);
        doc.cursor_style = doc.default_cursor_style;
        let numbers = self.settings.line_numbers(doc.place(), language);
        let size = doc.indent.editor();
        editor.update(cx, |state, cx| state.set_tab_size(size, cx));
        let notebook = home.id.clone();
        // The notebook can be in another window later.
        let focus = cx.subscribe(&editor, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Focus) {
                this.enter_cell(&notebook, handle, cx);
            }
        });
        arrange::Face {
            sent,
            editor,
            doc,
            numbers,
            focus,
        }
    }

    fn make_cell(
        &mut self,
        data: CellData,
        home: &Home,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Cell {
        let about = (data.handle, data.language.as_str());
        let mut face = self.make_face(about, data.text, home, window, cx);
        face.doc.version = data.version;
        let mut cell = Cell {
            handle: data.handle,
            markup: data.markup,
            language: data.language,
            level: None,
            formatted: Default::default(),
            pictures: pictures::Pictures::new(data.attachments),
            formulas: Default::default(),
            sent: SharedString::default(),
            editor: face.editor,
            doc: face.doc,
            output: data.output.into(),
            rendered: Vec::new(),
            rendering: None,
            running: false,
            success: None,
            last: data.last,
            paused: false,
            status: None,
            look: look::Look::default(),
            extent: Default::default(),
            told: look::Told::default(),
            told_choices: cell_text::USUAL,
            numbers: face.numbers,
            source: None,
            _focus: face.focus,
        };
        cell.set_text(face.sent);
        if home.ran {
            cell.editor
                .update(cx, |state, cx| state.set_readonly(true, cx));
        }
        cell.update_previews(data.previews, &home.id, &home.budget, cx);
        cell
    }

    /// The text of a cell got the keyboard, by a click or from a command.
    pub(super) fn enter_cell(&mut self, id: &str, handle: u64, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(index) = book.faces().position(|cell| cell.handle == handle) else {
            return;
        };
        if book.id != id {
            return;
        }
        let from_list = !book.in_text || book.asks();
        let in_box = index == book.cells.len();
        book.ask(in_box);
        if in_box {
            self.tell_cell();
            return cx.notify();
        }
        let old = book.selection.ranges.clone();
        if from_list || book.selection.focus != index {
            book.selection = Selection::single(index, book.cells.len());
        }
        let cell = &mut book.cells[index];
        cell.look.editing = cell.markup;
        cell.look.by_find = false;
        cell.look.input = false;
        let mut events = book.look_events();
        if book.selection.ranges != old {
            events.push(book.selection_event());
        }
        for event in events {
            self.send(event);
        }
        self.tell_cell();
        self.refresh_highlights(true, cx);
        self.relink_names(cx);
        cx.notify();
    }

    pub(super) fn notebook_command(
        &mut self,
        command: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if interactive::handles(command) {
            return self.window_command(command, window, cx);
        }
        if repls::handles(command) {
            return self.repl_command(command, window, cx);
        }
        if variables::handles(command) {
            return self.variables_command(command, window, cx);
        }
        if layout::handles(command) {
            return self.notebook_layout_command(command, &Value::Null, window, cx);
        }
        if cursors::handles(command) {
            return self.cursors_command(command, window, cx);
        }
        if find::handles(command) {
            self.find_in_notebook(command, window, cx);
            return;
        }
        match command {
            "newNotebook" if self.host.is_none() && self.builtin_languages().notebooks => {
                self.start_notebooks_with(json!({"type":"notebook","op":"new"}), window, cx);
            }
            "openNotebook" | "newNotebook" if self.host.is_none() => {
                self.message("info", "Load a notebook extension first.", cx)
            }
            "newNotebook" => {
                if self.require_trust_in_folder(cx) {
                    self.send(json!({"type":"notebook","op":"new"}));
                }
            }
            "openNotebook" => self.prompt(command, window, cx),
            "asNotebook" => {
                if let Some(path) = self.active_path().map(Path::to_owned) {
                    if let Some(kind) = self.is_notebook_file(&path) {
                        return self.show_as_notebook(&path, Some(kind), window, cx);
                    }
                    self.open_notebook(&path, window, cx);
                } else {
                    self.message("info", "Select a saved file first.", cx);
                }
            }
            command if self.cell_output_command(command) => {}
            command if whole_output::handles(command) => {
                self.whole_output_command(command, window, cx);
            }
            failures::ACTIONS => self.show_failure_actions(window, cx),
            command if texts::handles(command) => self.text_command(command, window, cx),
            command if outline::handles(command) => {
                self.outline_book_command(command, window, cx);
            }
            command if self.page_command(command, window, cx) => {}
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
        book.in_text = false;
        book.focus(&self.focus, window, cx);
        if changed {
            let event = book.selection_event();
            self.send(event);
        }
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
        // The host looks at files that aren't here.
        anyhow::ensure!(
            crate::remote::is(&path) || !path.try_exists()?,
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
        let reason = match close {
            true => saving::Reason::Close,
            false => saving::Reason::Manual,
        };
        self.write_notebook(ix, reason, false)
    }

    /// `over` is whether the file may have something new, which gets lost.
    pub(super) fn write_notebook(
        &mut self,
        ix: usize,
        reason: saving::Reason,
        over: bool,
    ) -> anyhow::Result<()> {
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
        book.saving = Some(reason == saving::Reason::Close);
        let event = json!({"type":"notebook","op":"save","id":book.id,"overwrite":over,
            "reason":reason.name(),"raw":reason == saving::Reason::Raw});
        self.send(event);
        Ok(())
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
        if !self.is_trusted() || edits.is_empty() {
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
        let mut arranged = Vec::new();
        for (ix, mut edit) in checked {
            let Tab::Notebook(book) = &self.tabs[ix] else {
                unreachable!()
            };
            let home = book.home();
            // Cells need the workbench, so make them before the notebook changes.
            let mut added = VecDeque::new();
            for splice in edit.splices.iter_mut().rev() {
                let cells = std::mem::take(&mut splice.cells).into_iter();
                let cells = cells.map(|data| self.make_cell(data, &home, window, cx));
                added.push_back(cells.collect::<Vec<_>>());
            }
            let Tab::Notebook(book) = &mut self.tabs[ix] else {
                unreachable!()
            };
            let selected = book.cells.get(book.selection.focus).map(|cell| cell.handle);
            let structural = !edit.splices.is_empty();
            let old = book.selection.clone();
            let anchor = if edit.still { book.anchor() } else { None };
            for splice in edit.splices.into_iter().rev() {
                let added = added.pop_front().unwrap_or_default();
                book.next_handle += added.len() as u64;
                let gone = book
                    .cells
                    .splice(splice.index..splice.index + splice.count, added)
                    .collect::<Vec<_>>();
                for cell in gone {
                    book.retire(cell);
                }
            }
            book.revision += 1;
            book.soil(edit.dirty);
            if structural {
                book.clear_moved_status();
                book.selection = book
                    .selection
                    .remap(&edit.before, book.cells.iter().map(|c| c.handle));
                book.record(edit.before.clone(), old);
                book.aims = false;
                if edit.still {
                    book.stay_at(anchor);
                } else {
                    book.unfold_to(book.selection.focus);
                    if !book.cells.is_empty() && !book.is_interactive() {
                        book.scroll.scroll_to_item(book.selection.focus);
                    }
                }
                let now = book.cells.get(book.selection.focus).map(|c| c.handle);
                if now != selected && !book.asks() {
                    book.in_text = false;
                    if ix == self.active {
                        book.focus(&self.focus, window, cx);
                    }
                }
            }
            if let Some(step) = edit.metadata {
                book.record_metadata(step, structural);
            }
            selections.push(book.selection.ranges.clone());
            if structural || edit.metadata.is_some() {
                arranged.push(ix);
            }
            if structural {
                self.cells_added(ix, &edit.before, window, cx);
            }
        }
        self.link_books(&arranged);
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
            provided,
            title,
            dirty,
            revision,
            next_handle,
            source,
            reopen,
            page,
            draft,
            cell,
            selections,
            view_type,
            kernel,
            address,
            language,
            cells,
            mut input,
        } = action
        {
            if let Some(input) = &mut input
                && let Some(path) = &mut input.backup
                && let Ok(real) = workspace::canonicalize(path.as_path())
            {
                *path = real;
            }
            let kept =
                (input.as_ref().and_then(|input| input.backup.as_ref())).or(draft.as_deref());
            if page
                && (path.as_ref().or(kept)).is_none_or(|path| self.unopened_index(path).is_none())
            {
                // The user closed the page or chose the text editor.
                self.send(json!({"type":"notebook","op":"close","id":id}));
                return self.tell_drafts();
            }
            let mut replace = None;
            let mut close = false;
            let mut others = vec![];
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
                    self.message("warn", format!("Saved a copy at {}. The original editor was kept because the notebook or destination changed.",workspace::full_label(path)),cx);
                    return;
                }
                others = self.leave_source(&source.id, window, cx);
            }
            if let Some(ix) = path.as_deref().and_then(|path| self.index(path)) {
                if reopen.is_some() {
                    self.send(json!({"type":"notebook","op":"close","id":id}));
                    return;
                }
                // Deserialization is asynchronous. The user may have started editing meanwhile.
                if self.tabs[ix].dirty() {
                    self.send(json!({"type":"notebook","op":"close","id":id}));
                    self.tell_drafts();
                    self.message("warn", "Save your changes before opening the notebook.", cx);
                    return;
                }
                // Switching editor types does not close the file.
                self.active = self.discard_tab(ix, window, cx);
            }
            let next_handle = next_handle.unwrap_or(cells.len() as u64);
            let selection = Selection::new(selections, cell, cells.len());
            // A REPL of a file has a name of its own.
            let title = title
                .or_else(|| path.as_deref().map(name))
                .unwrap_or_else(|| "Untitled".into());
            let home = Home {
                id: id.clone(),
                title: title.clone(),
                path: path.clone(),
                address: address.map(|address| *address),
                budget: Default::default(),
                ran: input.is_some(),
                kept: Default::default(),
            };
            if let Some(path) = path.as_deref().filter(|_| input.is_none()) {
                let texts = cells.iter().enumerate().map(|(number, cell)| {
                    let key = kept::place(path, number, cell.markup, &cell.language);
                    (cell.handle, key, cell.text.replace("\r\n", "\n"))
                });
                *home.kept.borrow_mut() = self.take_cell_steps(path, texts, cx);
            }
            let cells = cells
                .into_iter()
                .map(|data| self.make_cell(data, &home, window, cx))
                .collect::<Vec<_>>();
            if let Some(path) = &path {
                self.workspace.reveal(path);
            }
            let scroll = ScrollHandle::default();
            if !cells.is_empty() {
                scroll.scroll_to_item(selection.focus);
            }
            let prompt = input.map(|input| Box::new(self.make_prompt(*input, &home, window, cx)));
            let mut book = Notebook {
                view: id.clone(),
                id,
                aims: false,
                title,
                path,
                untitled_uri,
                provided,
                view_type,
                kernel: *kernel,
                language,
                address: home.address,
                cells,
                in_text: prompt.is_some(),
                prompt,
                turn: None,
                budget: home.budget,
                next_handle,
                selection,
                list: Some(cx.focus_handle().tab_stop(true)),
                outputs: Some(cx.focus_handle()),
                folded: BTreeSet::new(),
                history: Default::default(),
                find: None,
                marked: Default::default(),
                searched: Default::default(),
                session: None,
                replaying: 0,
                undoing: false,
                retired: BTreeMap::new(),
                last_failed: None,
                picked: None,
                all_outputs: None,
                preview: None,
                scroll,
                going: None,
                last_place: None,
                outline: Default::default(),
                sticky: Default::default(),
                follow: Default::default(),
                viewport: None,
                clock: None,
                revision,
                dirty,
                kept: None,
                saving: None,
                saving_as: None,
                disconnected: false,
                draft: drafts::Draft::new(draft.map(|path| *path), dirty),
                behind: Default::default(),
            };
            if let Some(file) = book.draft_file() {
                self.draft_opened(file);
            }
            if !dirty {
                book.keep();
            }
            if let Some(ix) = replace {
                self.drop_draft(ix);
                self.tabs[ix] = Tab::Notebook(Box::new(book));
                self.renew_twins(ix, others, window, cx);
                if close {
                    self.remove(ix, window, cx);
                } else if self.active == ix {
                    self.activate(ix, window, cx);
                } else {
                    self.sync_tabs();
                }
                return;
            }
            let stays = cell.is_some() && reopen.is_none();
            let index = self.place_notebook(book, placement, stays, window, cx);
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
            Action::Reveal { .. } => unreachable!("an editor is chosen first"),
            Action::Position {
                view,
                cell,
                select,
                place,
                selections,
            } => {
                let ix = view
                    .and_then(|view| self.notebook_view(&view))
                    .unwrap_or(ix);
                let Some(book) = self.tabs[ix].book_mut() else {
                    return;
                };
                let index = cell.min(book.cells.len().saturating_sub(1));
                book.unfold_to(index);
                if !book.cells.is_empty() {
                    book.reveal_at(index, place);
                }
                if select {
                    let in_list = book.list.as_ref().is_some_and(|f| f.is_focused(window));
                    let focused = ix == self.active
                        && (in_list
                            || (book.cells.get(book.selection.focus)).is_some_and(|cell| {
                                cell.editor.focus_handle(cx).is_focused(window)
                            }));
                    book.in_text &= book.selection.focus == index;
                    book.selection = Selection::new(selections, Some(index), book.cells.len());
                    if focused {
                        book.focus(&self.focus, window, cx);
                    }
                }
                cx.notify();
                return;
            }
            Action::Symbols { cells } => return self.receive_cell_symbols(&id, cells, cx),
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
                view,
            } => {
                let books = self.tabs.iter_mut().filter_map(Tab::book_mut);
                let wanted = |book: &&mut Notebook| match &view {
                    Some(view) => book.view == *view,
                    None => book.id == id,
                };
                for book in books.filter(wanted) {
                    book.post_renderer_message(&token, renderer_id.as_deref(), &message);
                }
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
                last,
            } => {
                if let Some(cell) = book.cells.iter_mut().find(|c| c.handle == handle) {
                    if !preserve_preview {
                        cell.output = output.into();
                        cell.update_previews(previews, &id, &book.budget, cx);
                    }
                    let ended = cell.running && !running;
                    let has_news = ended || cell.success != success;
                    cell.running = running;
                    cell.paused &= running;
                    cell.success = success;
                    cell.last = last;
                    // Any cell that ran well ends the search for a failed one.
                    if let Some(success) = success.filter(|_| has_news) {
                        book.last_failed = (!success).then_some(handle);
                    }
                    let is_last = book.cells.last().is_some_and(|cell| cell.handle == handle);
                    if dirty {
                        book.changed_for_good();
                    }
                    let read = (ended && book.is_interactive()).then(|| book.output_of(handle));
                    let busy = book.cells.iter().any(|cell| cell.running);
                    match success.filter(|_| ended) {
                        Some(true) if !busy => self.signal(signals::Signal::CellCompleted, cx),
                        Some(false) => self.signal(signals::Signal::CellFailed, cx),
                        _ => {}
                    }
                    if let Some(text) = read {
                        self.read_output(text, cx);
                    }
                    if is_last && !preserve_preview {
                        self.window_grew(&id);
                    }
                }
            }
            Action::Presented { view, handle, part } => {
                let budget = book.budget.clone();
                let book = self.view_mut(&view);
                let mut cells = book.into_iter().flat_map(|book| &mut book.cells);
                if let Some(cell) = cells.find(|cell| cell.handle == handle) {
                    cell.present(*part, view, budget, cx);
                }
            }
            Action::OutputData {
                action,
                text,
                mime,
                data,
                name,
                part,
            } => {
                if let Some(part) = part {
                    return self.preview_output(ix, *part, window, cx);
                }
                let data = outputs::Data {
                    text,
                    mime,
                    data,
                    name,
                };
                self.take_output(ix, &action, data, window, cx);
                return;
            }
            Action::Attachments {
                handle,
                attachments,
            } => {
                let books = self.tabs.iter_mut().filter_map(Tab::book_mut);
                for book in books.filter(|book| book.id == id) {
                    let mut cells = book.cells.iter_mut();
                    if let Some(cell) = cells.find(|cell| cell.handle == handle) {
                        cell.pictures.set(attachments.clone());
                    }
                }
                cx.notify();
                return;
            }
            Action::Dirty => book.changed_for_good(),
            Action::Metadata { step: None } => book.soil(true),
            Action::Metadata { step: Some(step) } => {
                book.record_metadata(step, false);
                self.link_books(&[ix]);
            }
            Action::Saved { clean, revision } => {
                let id = book.id.clone();
                if book.saved(revision, clean) {
                    self.remove(ix, window, cx);
                }
                let asked = self.page_saved(&id, true);
                self.signal_asked(signals::Signal::Save, asked, cx);
                self.refresh_git(cx);
            }
            Action::Failed { message, newer } => {
                let copied = book.saving_as.take().is_some();
                // Other work of a notebook fails too.
                let failed = book.saving.take().is_some() && !copied;
                let id = book.id.clone();
                if failed {
                    self.page_saved(&id, false);
                }
                match newer.filter(|_| !copied) {
                    Some(newer) => self.notebook_save_failed(ix, &message, newer, cx),
                    None => self.message("error", message, cx),
                }
            }
            Action::Drafted { file, count, error } => {
                return self.drafted(ix, &file, count, error);
            }
            Action::Moved {
                address,
                uri,
                title,
                path,
            } => {
                if let Tab::Notebook(book) = &mut self.tabs[ix]
                    && let Some((uri, title)) = uri.zip(title)
                {
                    if path.is_some() {
                        book.path = path;
                    } else {
                        book.untitled_uri = Some(uri);
                    }
                    book.title = title;
                    // The file with what is not saved tells where it belongs.
                    book.draft.changed();
                }
                return self.notebook_moved(ix, address, cx);
            }
            Action::Behind => {
                book.behind.stale = true;
                return;
            }
            Action::Contents { text, other } => {
                return self.compare_contents(ix, text, other, window, cx);
            }
            Action::Reverted { revision } => {
                if book.revision == revision {
                    book.keep();
                }
            }
        }
        self.title(window);
        cx.notify();
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// How many steps Undo and Redo have, apart from those in single cells.
    pub(super) fn steps(&self) -> [usize; 2] {
        [self.history.done.len(), self.history.undone.len()]
    }

    pub(super) fn has_renderer(&self) -> bool {
        let mut parts = self.cells.iter().flat_map(|cell| &cell.rendered);
        parts.any(|part| matches!(part.output, preview::Output::Page(_)))
    }

    pub(super) fn has_rich_output(&self) -> bool {
        self.cells.iter().any(|cell| {
            let outputs: Vec<_> = cell.rendered.iter().map(|part| &part.output).collect();
            matches!(
                outputs.as_slice(),
                [preview::Output::Markdown(_), preview::Output::Raster(_)]
            )
        })
    }

    /// The kind and the first line of each cell, with marks for what is
    /// selected and shown.
    pub(super) fn sketch(&self) -> Vec<String> {
        let (selected, hidden) = (self.selection.indices(), self.hidden());
        let cells = self.cells.iter().enumerate();
        cells
            .map(|(index, cell)| {
                let mut line = match () {
                    () if index == self.selection.focus => "> ".to_owned(),
                    () if selected.contains(&index) => "* ".to_owned(),
                    () => "  ".to_owned(),
                };
                for (is, name) in [
                    (hidden.contains(&index), "hidden "),
                    (cell.markup, "md "),
                    (!cell.markup, "code "),
                    (cell.look.editing, "edit "),
                    (cell.look.input, "-in "),
                    (cell.look.output, "-out "),
                ] {
                    line.push_str(if is { name } else { "" });
                }
                line.push_str(cell.sent.lines().next().unwrap_or(""));
                if let Some(output) = cell.output.lines().next() {
                    line = format!("{line} ={output}");
                }
                line
            })
            .collect()
    }

    pub(super) fn place_of(&self, index: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
        let bounds = self.scroll.bounds_for_item(index)?;
        Some(bounds + self.scroll.offset())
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

    pub(super) fn empty() -> Notebook {
        Notebook {
            id: "book".into(),
            view: "book".into(),
            aims: false,
            title: "notes".into(),
            path: Some("notes.gpnb".into()),
            untitled_uri: None,
            provided: false,
            view_type: "test".into(),
            kernel: Kernel::default(),
            language: "plaintext".into(),
            address: None,
            cells: vec![],
            prompt: None,
            turn: None,
            budget: Default::default(),
            next_handle: 0,
            selection: Selection::single(0, 0),
            list: None,
            in_text: false,
            outputs: None,
            folded: BTreeSet::new(),
            history: Default::default(),
            find: None,
            marked: Default::default(),
            searched: Default::default(),
            session: None,
            replaying: 0,
            undoing: false,
            retired: BTreeMap::new(),
            last_failed: None,
            picked: None,
            all_outputs: None,
            preview: None,
            scroll: ScrollHandle::default(),
            going: None,
            last_place: None,
            viewport: None,
            clock: None,
            revision: 1,
            dirty: true,
            kept: None,
            saving: Some(true),
            saving_as: None,
            disconnected: false,
            behind: Default::default(),
            draft: Default::default(),
            outline: Default::default(),
            sticky: Default::default(),
            follow: Default::default(),
        }
    }

    #[test]
    fn a_late_save_reply_never_clears_new_changes_or_closes_the_tab() {
        let mut book = empty();
        book.changed();
        assert!(!book.saved(1, true));
        assert!(book.dirty);
        book.saving = Some(true);
        assert!(!book.saved(2, false));
        assert!(book.dirty);
        book.saving = Some(true);
        assert!(book.saved(2, true));
        assert!(!book.dirty && book.kept.is_some());
        // The file does not get what was there before a change that came while
        // it was written.
        book.changed();
        assert!(book.dirty && book.kept.is_some());
        book.saving = Some(false);
        book.changed();
        assert!(book.kept.is_none());
        // An output stays when the text is back.
        book.keep();
        book.changed_for_good();
        assert!(book.dirty && book.kept.is_none());
    }
}
