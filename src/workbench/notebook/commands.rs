//! Commands for cells. Buttons, keys, the palette and extensions all come
//! through here.
use super::*;
use arrange::{Draft, Entry, Origin};
use gpui_kit::component::input::{Position, RopeExt};
use options::Reveal;
use std::{collections::BTreeSet, ops::Range};

const NUMBERS: &str = "notebook.lineNumbers";
const TOOLS: &str = "notebook.cellToolbarLocation";
/// Deletes without a question.
const DELETE_NOW: &str = "deleteCell.confirmed";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    let is = [
        interactive::handles,
        repls::handles,
        variables::handles,
        layout::handles,
        cursors::handles,
    ];
    (id.starts_with("notebook.") || is.iter().any(|is| is(id)))
        && !compare::handles(id)
        && COMMANDS.iter().any(|row| row.0 == id)
}

/// Cells as they were copied. The host keeps their outputs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Copied(Vec<Draft>);

/// The names from before the commands had those of VS Code.
fn renamed(command: &str) -> &str {
    match command {
        "addCode" => "notebook.cell.insertCodeCellBelow",
        "addMarkdown" => "notebook.cell.insertMarkdownCellBelow",
        "deleteCell" => "notebook.cell.delete",
        "selectAllCells" => keys::ALL,
        command => command,
    }
}

/// Whether a button means its own cell, also when others are selected.
fn is_for_one(command: &str) -> bool {
    command.starts_with("notebook.cell.insert")
        || matches!(
            command,
            "notebook.cell.edit"
                | "notebook.cell.quitEdit"
                | "notebook.fold"
                | "notebook.unfold"
                | "notebook.cell.toggleOutputScrolling"
                | detection::DETECT_CELL
        )
        || matches!(command, "notebook.cell.copyUp" | "notebook.cell.copyDown")
        || changes_place(command)
}

/// Whether the button of one cell leaves the others as they are selected.
fn leaves_selection(command: &str) -> bool {
    matches!(
        command,
        "notebook.cell.copy"
            | "notebook.cell.cut"
            | "notebook.cell.copyUp"
            | "notebook.cell.copyDown"
            | "notebook.cell.delete"
            | DELETE_NOW
    )
}

/// Whether the button of a cell makes it another one, or gives it another
/// place. The user still types in its text then.
fn changes_place(command: &str) -> bool {
    matches!(
        command,
        "notebook.cell.split"
            | "notebook.cell.moveUp"
            | "notebook.cell.moveDown"
            | "notebook.cell.joinAbove"
            | "notebook.cell.joinBelow"
            | "notebook.cell.changeToCode"
            | "notebook.cell.changeToMarkdown"
    )
}

/// What to do after the list of cells has its new form.
pub(super) struct Then {
    run: Vec<u64>,
    cancel: Vec<u64>,
    clear: Vec<u64>,
    reveal: Reveal,
}

impl Default for Then {
    fn default() -> Self {
        Self {
            run: vec![],
            cancel: vec![],
            clear: vec![],
            reveal: Reveal::Whole,
        }
    }
}

/// Where the cursor goes in a cell.
#[derive(Clone, Copy, PartialEq)]
enum Caret {
    Stay,
    First,
    Last,
}

/// Neighbors as ranges.
fn runs(cells: &BTreeSet<usize>) -> Vec<Range<usize>> {
    let mut found = Vec::<Range<usize>>::new();
    for &index in cells {
        match found.last_mut() {
            Some(last) if last.end == index => last.end += 1,
            _ => found.push(index..index + 1),
        }
    }
    found
}

/// The side of the cell toolbar after a change, with the other kinds of
/// notebooks as they were.
fn other_side(value: &Value, view_type: &str) -> Value {
    let mut places = value.as_object().cloned().unwrap_or_default();
    if let Some(place) = value.as_str() {
        places.insert("default".into(), json!(place));
    }
    let place = places.get(view_type).or_else(|| places.get("default"));
    let right = place.is_none_or(|place| place == "right");
    places.insert(
        view_type.into(),
        json!(if right { "left" } else { "right" }),
    );
    json!(places)
}

impl Notebook {
    pub(super) fn choose(&mut self, index: usize) {
        self.selection = Selection::single(index, self.cells.len());
    }

    /// Select a cell in the list. A Markdown cell shows its text formatted.
    pub(super) fn show_in_list(&mut self, index: usize) {
        self.choose(index);
        self.in_text = false;
        if let Some(cell) = self.cells.get_mut(index) {
            cell.look.editing = false;
        }
    }

    /// Edit the text of a cell.
    fn enter_text(&mut self, index: usize, caret: Caret, w: &mut Window, cx: &mut App) {
        self.choose(index);
        self.ask(false);
        let Some(cell) = self.cells.get_mut(index) else {
            return;
        };
        cell.look.editing = cell.markup;
        cell.look.by_find = false;
        cell.look.input = false;
        if caret != Caret::Stay {
            cell.editor.update(cx, |state, cx| {
                let line = match caret {
                    Caret::Last => state.text().lines_len().saturating_sub(1) as u32,
                    _ => 0,
                };
                state.set_cursor_position(Position::new(line, 0), w, cx);
            });
        }
    }

    pub(super) fn entries(&self) -> Vec<Entry> {
        let cells = self.cells.iter();
        cells.map(|cell| Entry::Old(cell.handle)).collect()
    }

    /// The language of a new code cell: that of the nearest one.
    fn code_language(&self, index: usize) -> String {
        let code = self.cells.iter().enumerate().filter(|(_, c)| !c.markup);
        let near = code.min_by_key(|(ix, _)| (ix.abs_diff(index), *ix));
        near.map_or(&self.language, |(_, cell)| &cell.language)
            .clone()
    }

    pub(super) fn code_of(&self, cells: impl IntoIterator<Item = usize>) -> Vec<u64> {
        let cells = cells.into_iter().map(|index| &self.cells[index]);
        let idle = cells.filter(|cell| !cell.markup && !cell.running);
        idle.map(|cell| cell.handle).collect()
    }

    pub(super) fn drafts(&self, cells: impl IntoIterator<Item = usize>) -> Vec<Draft> {
        let cells = cells.into_iter().map(|index| &self.cells[index]);
        cells
            .map(|cell| Draft {
                markup: cell.markup,
                language: cell.language.clone(),
                text: cell.sent.to_string(),
                origin: Origin::Twin(cell.handle),
            })
            .collect()
    }
}

impl Workbench {
    pub(super) fn book(&mut self) -> Option<&mut Notebook> {
        match self.tabs.get_mut(self.active) {
            Some(Tab::Notebook(book)) => Some(book),
            _ => None,
        }
    }

    /// Run a command for the selected cells, or for the one with a button.
    pub(super) fn cell_action(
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
        if book.is_interactive() && !interactive::allows(command) {
            return;
        }
        if command == "saveNotebookAs" {
            self.prompt_notebook_as(self.active, false, window, cx);
            return;
        }
        let operation = match command {
            "notebook.selectKernel" => Some("selectKernel"),
            variables::OPEN => Some("variables"),
            "notebook.clearAllInlineValues" => Some("clearValues"),
            "notebook.interruptExecution" => Some("interrupt"),
            _ => None,
        };
        if let Some(op) = operation {
            let event = json!({"type":"notebook","id":book.id,"op":op});
            self.send(event);
            return;
        }
        let length = book.cells.len();
        let mut targets = book.selection.indices();
        // A row action outside the selection targets that row alone. An
        // empty selection from an extension must never run the nearby cell.
        if let Some(index) = index {
            if index >= length {
                return;
            }
            if !targets.contains(&index) {
                targets = BTreeSet::from([index]);
            }
        }
        let command = match renamed(command) {
            // This button stops what it started.
            "runCell" if targets.iter().any(|&ix| book.cells[ix].running) => {
                "notebook.cell.cancelExecution"
            }
            "runCell" => {
                let has_code = targets.iter().any(|&ix| !book.cells[ix].markup);
                if !has_code {
                    self.message("info", "Select a code cell first.", cx);
                    return;
                }
                "notebook.cell.execute"
            }
            command => command,
        };
        if command == "notebook.cell.delete" && self.asks_to_delete(&targets, index, window, cx) {
            return;
        }
        let Some(book) = self.book() else { return };
        // Input methods still write into a cell.
        if book.faces().any(|cell| cell.editor.read(cx).is_composing()) {
            return;
        }
        let before = (book.revision, book.selection.ranges.clone());
        let old = (book.selection.clone(), book.in_text);
        let moves = index.is_some() && changes_place(command);
        if let Some(index) = index {
            let stays = leaves_selection(command);
            let alone = !book.selection.indices().contains(&index) || is_for_one(command);
            let other = index != old.0.focus;
            if alone && !stays && (other || targets.len() > 1) {
                if moves || command.starts_with("notebook.cell.insert") {
                    book.choose(index);
                } else {
                    book.show_in_list(index);
                }
            }
            if alone {
                targets = BTreeSet::from([index]);
            }
            book.in_text &= stays || moves && !other;
        }
        let then = self.change_cells(command, targets, index.is_some(), window, cx);
        if let Some(book) = self.book().filter(|_| moves)
            && book.revision == before.0
        {
            // There was nothing to do.
            (book.selection, book.in_text) = old;
        }
        self.settle_cells(before, then, window, cx);
    }

    fn change_cells(
        &mut self,
        command: &str,
        targets: BTreeSet<usize>,
        by_button: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Then {
        let mut then = Then::default();
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return then;
        };
        let options = self
            .settings
            .notebook(book.path.as_deref(), &book.view_type);
        let len = book.cells.len();
        let focus = book.selection.focus;
        let handles: Vec<_> = targets.iter().map(|&ix| book.cells[ix].handle).collect();
        let first = targets.first().copied();
        match command {
            keys::DOWN | keys::UP | keys::EXTEND_DOWN | keys::EXTEND_UP => {
                let down = matches!(command, keys::DOWN | keys::EXTEND_DOWN);
                let extend = matches!(command, keys::EXTEND_DOWN | keys::EXTEND_UP);
                if let Some(index) = book.neighbor(focus, down) {
                    book.selection = book.selection.click(index, extend, false, len);
                }
            }
            keys::ALL if len > 0 => {
                let all = std::iter::once(0..len).collect();
                book.selection = Selection::new(all, Some(focus), len);
            }
            keys::ONE => book.choose(focus),
            paging::PAGE_DOWN | paging::PAGE_UP => {
                book.turn_page(command == paging::PAGE_DOWN);
                then.reveal = Reveal::No;
            }
            paging::OUT_OF_OUTPUT if len > 0 => {
                if book.cells[focus].is_formatted() {
                    book.show_in_list(focus);
                } else {
                    book.enter_text(focus, Caret::Stay, w, cx);
                }
            }
            "cursorTop" | "cursorBottom" => {
                if let Some(cell) = book.cells.get(focus) {
                    cell.editor.update(cx, |state, cx| {
                        let end = match command {
                            "cursorTop" => 0,
                            _ => state.text().len(),
                        };
                        state.set_selections(vec![(end..end, false)], cx);
                    });
                }
                then.reveal = Reveal::No;
            }
            "undo" | "redo" => {
                let (ix, undo) = (self.active, command == "undo");
                if self.shares_steps(ix) {
                    self.replay_shared(undo, w, cx);
                    then.reveal = Reveal::No;
                } else if !self.replays_linked(ix, undo, w, cx) {
                    self.replay_cells(ix, undo, w, cx);
                }
            }
            "notebook.cell.edit" if len > 0 => book.enter_text(focus, Caret::Stay, w, cx),
            "notebook.cell.quitEdit" => book.show_in_list(focus),
            "notebook.quitEditAllCells" => {
                for cell in &mut book.cells {
                    cell.look.editing = false;
                }
                book.show_in_list(focus);
            }
            "notebook.focusNextEditor" | "notebook.focusPreviousEditor" => {
                let down = command == "notebook.focusNextEditor";
                if let Some(index) = book.neighbor(focus, down) {
                    if book.cells[index].is_formatted() {
                        book.show_in_list(index);
                    } else {
                        let caret = if down { Caret::First } else { Caret::Last };
                        book.enter_text(index, caret, w, cx);
                    }
                    book.selection.walked = true;
                }
            }
            "notebook.focusTop" => book.show_in_list(0),
            "notebook.focusBottom" if len > 0 => {
                let last = book.neighbor(len, false).unwrap_or(0);
                book.show_in_list(last);
            }
            "notebook.centerActiveCell" => {
                book.scroll.scroll_to_middle(focus);
                then.reveal = Reveal::No;
            }
            "notebook.fold" | "notebook.unfold" => {
                let fold = command == "notebook.fold";
                let is_code = book.cells.get(focus).is_none_or(|cell| !cell.markup);
                if !fold || !is_code {
                    match book.fold(focus, fold) {
                        Some(heading) if fold && heading != focus => book.show_in_list(heading),
                        _ if fold => book.choose(focus),
                        _ => {}
                    }
                }
            }
            "notebook.cell.execute" | "notebook.cell.executeAndFocusContainer" => {
                then.run = book.code_of(targets.iter().copied());
                for &index in &targets {
                    let cell = &mut book.cells[index];
                    if cell.look.editing {
                        cell.look.editing = false;
                        book.in_text &= index != focus;
                    }
                }
                if command == "notebook.cell.executeAndFocusContainer" {
                    book.in_text = false;
                }
                then.reveal = Reveal::No;
            }
            "notebook.cell.executeAndSelectBelow" if len > 0 => {
                let markup = book.cells[focus].markup;
                if !markup {
                    then.run = book.code_of(targets.iter().copied());
                }
                book.cells[focus].look.editing = false;
                then.reveal = options.reveal;
                if let Some(next) = book.neighbor(focus, true) {
                    book.show_in_list(next);
                } else {
                    let at = book.end_of(focus);
                    self.insert_cell(at, focus, markup, true, w, cx);
                }
            }
            "notebook.cell.executeAndInsertBelow" if len > 0 => {
                let markup = book.cells[focus].markup;
                if !markup {
                    then.run = book.code_of(targets.iter().copied());
                }
                book.cells[focus].look.editing = false;
                let (at, text) = (book.end_of(focus), book.in_text);
                self.insert_cell(at, focus, markup, text, w, cx);
            }
            "notebook.cell.executeCellsAbove" => {
                then.run = book.code_of(0..first.unwrap_or(0));
                then.reveal = Reveal::No;
            }
            "notebook.cell.executeCellAndBelow" => {
                then.run = book.code_of(first.unwrap_or(len)..len);
                then.reveal = Reveal::No;
            }
            "notebook.section.runCells" => {
                if let Some((section, _)) = book.section(focus) {
                    then.run = book.code_of(section);
                }
                then.reveal = Reveal::No;
            }
            "notebook.execute" | "notebook.renderAllMarkdownCells" => {
                for (index, cell) in book.cells.iter_mut().enumerate() {
                    if std::mem::take(&mut cell.look.editing) && index == focus {
                        book.in_text = false;
                    }
                }
                if command == "notebook.execute" {
                    then.run = book.code_of(0..len);
                }
                then.reveal = Reveal::No;
            }
            "notebook.cell.cancelExecution" => {
                let running = targets.iter().map(|&ix| &book.cells[ix]);
                let running = running.filter(|cell| cell.running);
                then.cancel = running.map(|cell| cell.handle).collect();
                then.reveal = Reveal::No;
            }
            "notebook.cancelExecution" => {
                let running = book.cells.iter().filter(|cell| cell.running);
                then.cancel = running.map(|cell| cell.handle).collect();
                then.reveal = Reveal::No;
            }
            "notebook.revealRunningCell" | "notebook.revealLastFailedCell" => {
                let failed = command == "notebook.revealLastFailedCell";
                let found = book.cells.iter().position(|cell| {
                    if failed {
                        book.last_failed == Some(cell.handle)
                    } else {
                        cell.running
                    }
                });
                if let Some(index) = found {
                    book.unfold_to(index);
                    book.show_in_list(index);
                }
            }
            "notebook.cell.insertCodeCellAbove"
            | "notebook.cell.insertCodeCellAboveAndFocusContainer"
            | "notebook.cell.insertMarkdownCellAbove" => {
                let markup = command == "notebook.cell.insertMarkdownCellAbove";
                let text = !command.ends_with("AndFocusContainer");
                self.insert_cell(focus.min(len), focus, markup, text, w, cx);
            }
            "notebook.cell.insertCodeCellBelow"
            | "notebook.cell.insertCodeCellBelowAndFocusContainer"
            | "notebook.cell.insertMarkdownCellBelow" => {
                let markup = command == "notebook.cell.insertMarkdownCellBelow";
                let text = !command.ends_with("AndFocusContainer");
                let at = book.end_of(focus).min(len);
                self.insert_cell(at, focus, markup, text, w, cx);
            }
            "notebook.cell.insertCodeCellAtTop" | "notebook.cell.insertMarkdownCellAtTop" => {
                let markup = command == "notebook.cell.insertMarkdownCellAtTop";
                self.insert_cell(0, 0, markup, true, w, cx);
            }
            "notebook.cell.delete" | DELETE_NOW if !targets.is_empty() => {
                self.remove_cells(targets, w, cx);
            }
            "notebook.cell.copy" | "notebook.cell.cut" if !targets.is_empty() => {
                let cells = book.with_folded(targets);
                self.copy_cells(&cells, cx);
                if command == "notebook.cell.cut" {
                    self.remove_cells(cells, w, cx);
                }
            }
            "notebook.cell.paste" => {
                let at = book.end_of(focus).min(len);
                self.paste_cells(at, w, cx);
            }
            "notebook.cell.pasteAbove" => self.paste_cells(focus.min(len), w, cx),
            "notebook.cell.copyUp" | "notebook.cell.copyDown" if !targets.is_empty() => {
                let cells = book.with_folded(targets);
                let range = runs(&cells)[0].clone();
                let new = book.drafts(range.clone()).into_iter().map(Entry::New);
                let mut entries = book.entries();
                entries.splice(range.end..range.end, new);
                let down = command == "notebook.cell.copyDown" && !by_button;
                let selection = if down {
                    let moved = (range.end..range.end + range.len()).collect();
                    Selection::from_indices(moved, focus + range.len(), focus + range.len())
                } else {
                    let handle = |entry: &Entry| match entry {
                        Entry::Old(handle) => *handle,
                        Entry::New(_) => u64::MAX,
                    };
                    let after = entries.iter().map(handle);
                    book.selection.remap(&book.order(), after)
                };
                book.in_text &= !down;
                self.arrange(entries, vec![], |_| selection, w, cx);
            }
            "notebook.cell.moveUp" | "notebook.cell.moveDown" if len > 0 => {
                let range = focus..book.end_of(focus);
                let up = command == "notebook.cell.moveUp";
                let other = if up {
                    let above = book.neighbor(focus, false);
                    above.map(|index| index..focus)
                } else {
                    let below = book.neighbor(focus, true);
                    below.map(|index| index..book.end_of(index))
                };
                if let Some(other) = other {
                    let mut entries = book.entries();
                    let start = range.start.min(other.start);
                    let all = start..range.end.max(other.end);
                    entries[all].rotate_left(if up { other.len() } else { range.len() });
                    let place = if up { other.start } else { focus + other.len() };
                    self.arrange(entries, vec![], |len| Selection::single(place, len), w, cx);
                }
            }
            "notebook.cell.split" if len > 0 => self.split_cell(focus, w, cx),
            "notebook.cell.joinAbove" | "notebook.cell.joinBelow" => {
                let above = command == "notebook.cell.joinAbove";
                let groups = runs(&targets).into_iter().filter_map(|range| {
                    if above {
                        (range.start > 0).then(|| range.start - 1..range.end)
                    } else {
                        (range.end < len).then(|| range.start..range.end + 1)
                    }
                });
                let groups = groups.collect();
                self.join_cells(groups, w, cx);
            }
            "notebook.cell.joinSelected" if targets.len() > 1 => {
                let mut kinds = targets.iter().map(|&ix| book.cells[ix].markup);
                let kind = kinds.next();
                if kinds.any(|other| Some(other) != kind) {
                    self.message("warn", "Cannot join cells of different kinds", cx);
                } else {
                    self.join_all(targets, w, cx);
                }
            }
            "notebook.cell.changeToCode" | "notebook.cell.changeToMarkdown" => {
                let markup = command == "notebook.cell.changeToMarkdown";
                let language = if markup {
                    "markdown".to_owned()
                } else {
                    book.language.clone()
                };
                self.change_kind(targets, markup, &language, w, cx);
            }
            "notebook.cell.changeLanguage" => {
                self.choose_mode(w, cx);
                then.reveal = Reveal::No;
            }
            detection::DETECT_CELL => {
                self.detect_cell_language(focus, w, cx);
                then.reveal = Reveal::No;
            }
            "notebook.cell.clearOutputs" => {
                then.clear = handles;
                then.reveal = Reveal::No;
            }
            "notebook.clearAllCellsOutputs" => {
                then.clear = book.cells.iter().map(|cell| cell.handle).collect();
                then.reveal = Reveal::No;
            }
            "notebook.cell.collapseCellInput" | "notebook.cell.collapseAllCellInputs" => {
                let all = command == "notebook.cell.collapseAllCellInputs";
                for (index, cell) in book.cells.iter_mut().enumerate() {
                    if all || targets.contains(&index) {
                        cell.look.input = true;
                        cell.look.editing = false;
                        book.in_text &= index != focus;
                    }
                }
            }
            "notebook.cell.expandCellInput"
            | "notebook.cell.expandAllCellInputs"
            | "notebook.cell.collapseCellOutput"
            | "notebook.cell.collapseAllCellOutputs"
            | "notebook.cell.expandCellOutput"
            | "notebook.cell.expandAllCellOutputs"
            | "notebook.cell.toggleOutputs"
            | "notebook.cell.toggleOutputScrolling"
            | "notebook.cell.toggleLineNumbers" => {
                let all = command.contains("AllCell");
                for (index, cell) in book.cells.iter_mut().enumerate() {
                    if all || targets.contains(&index) {
                        cell.look.change(command, &options);
                    }
                }
            }
            "notebook.toggleLineNumbers" => {
                let value = if options.lines { "off" } else { "on" };
                self.set_preference(false, NUMBERS, json!(value), cx);
            }
            "notebook.toggleCellToolbarPosition" => {
                let path = book.path.as_deref();
                let value = other_side(self.settings.at(path, TOOLS, ""), &book.view_type);
                self.set_preference(false, TOOLS, value, cx);
            }
            _ => {}
        }
        then
    }

    /// Tell the host about the new state and put the keyboard where it goes.
    pub(super) fn settle_cells(
        &mut self,
        (revision, ranges): (u64, Vec<Range<usize>>),
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.check_cursors(cx);
        let Some(book) = self.book() else { return };
        book.reveal(then.reveal);
        let mut events = Vec::new();
        if book.revision != revision || book.selection.ranges != ranges {
            events.push(book.selection_event());
        }
        events.extend(book.look_events());
        for (op, handles) in [("cancel", &then.cancel), ("clearOutputs", &then.clear)] {
            if !handles.is_empty() {
                events.push(json!({"type":"notebook","op":op,"id":book.id,"handles":handles}));
            }
        }
        for event in events {
            self.send(event);
        }
        // A list of languages has the keyboard now, or a button of the cell,
        // which can be pressed again.
        if self.picker.is_none()
            && let Some(Tab::Notebook(book)) = self.tabs.get(self.active)
            && (book.in_text || !self.on_cell_button(book, window))
        {
            book.focus(&self.focus, window, cx);
        }
        self.run_cells(self.active, then.run, cx);
        self.title(window);
        cx.notify();
    }

    pub(super) fn run_cells(&mut self, ix: usize, handles: Vec<u64>, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return;
        };
        if handles.is_empty() {
            return;
        }
        if book.kernel.busy {
            self.message("info", "The notebook is already running.", cx);
        } else if book.saving_as.is_some() {
            self.message(
                "info",
                "Wait for Save As to finish before starting a cell.",
                cx,
            );
        } else {
            let event = json!({"type":"notebook","op":"run","id":book.id,"handles":handles});
            self.send(event);
        }
    }

    fn insert_cell(
        &mut self,
        at: usize,
        near: usize,
        markup: bool,
        text: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book() else { return };
        let language = if markup {
            "markdown".into()
        } else {
            book.code_language(near)
        };
        let mut entries = book.entries();
        entries.insert(
            at,
            Entry::New(Draft {
                markup,
                language,
                text: String::new(),
                origin: Origin::Nothing,
            }),
        );
        self.arrange(entries, vec![], |len| Selection::single(at, len), w, cx);
        if let Some(book) = self.book() {
            if text {
                book.enter_text(at, Caret::Stay, w, cx);
            } else {
                book.show_in_list(at);
            }
        }
    }

    fn asks_to_delete(
        &mut self,
        targets: &BTreeSet<usize>,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return false;
        };
        let options = self
            .settings
            .notebook(book.path.as_deref(), &book.view_type);
        let running = targets.iter().any(|&ix| book.cells[ix].running);
        if !running || !options.asks_to_delete {
            return false;
        }
        let handles: Vec<_> = targets.iter().map(|&ix| book.cells[ix].handle).collect();
        let id = book.id.clone();
        let prompt = w.ask(
            gpui::PromptLevel::Warning,
            "This cell is running, are you sure you want to delete it?",
            None,
            &["Delete", "Delete and Don’t Ask Again", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if !matches!(answer, Ok(0 | 1)) {
                    return;
                }
                if matches!(answer, Ok(1)) {
                    app.remember_answer("notebook.confirmDeleteRunningCell", cx);
                }
                // The notebook may have changed or closed meanwhile.
                let same = app.book().is_some_and(|book| {
                    let now = match index {
                        Some(index) if !book.selection.indices().contains(&index) => {
                            BTreeSet::from([index])
                        }
                        _ => book.selection.indices(),
                    };
                    let now = now.into_iter().map(|ix| book.cell_handle(ix));
                    book.id == id && now.eq(handles.into_iter().map(Some))
                });
                if same {
                    app.cell_action(DELETE_NOW, index, w, cx);
                }
            });
        })
        .detach();
        true
    }

    fn remove_cells(&mut self, cells: BTreeSet<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let focus = book.selection.focus;
        let groups = runs(&cells);
        let near = groups.iter().find(|group| group.contains(&focus));
        let end = near.or(groups.last()).map_or(0, |group| group.end);
        let place = end - cells.range(..end).count();
        let before = book.cells.iter().map(|cell| cell.handle);
        let before: Vec<_> = before.collect();
        let left = before.iter().enumerate();
        let left = left.filter(|(index, _)| !cells.contains(index));
        let left: Vec<_> = left.map(|(_, &handle)| handle).collect();
        // Cells that aren't selected can go without a change of the selection.
        let selection = if cells.contains(&focus) {
            Selection::single(place, left.len())
        } else {
            book.selection.remap(&before, left.iter().copied())
        };
        let entries = left.into_iter().map(Entry::Old).collect();
        let select = |_| selection;
        self.arrange(entries, vec![], select, w, cx);
        if let Some(book) = self.book().filter(|_| cells.contains(&focus)) {
            book.in_text = false;
        }
    }

    fn copy_cells(&mut self, cells: &BTreeSet<usize>, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let mut drafts = book.drafts(cells.iter().copied());
        for (index, draft) in drafts.iter_mut().enumerate() {
            draft.origin = Origin::Copied(index);
        }
        let handles: Vec<_> = cells.iter().map(|&ix| book.cells[ix].handle).collect();
        let event = json!({"type":"notebook","op":"copy","id":book.id,"handles":handles});
        let texts: Vec<_> = drafts.iter().map(|draft| draft.text.as_str()).collect();
        clipboard::put(gpui::ClipboardItem::new_string(texts.join("\n")), cx);
        self.copied_cells = Copied(drafts);
        self.send(event);
    }

    fn paste_cells(&mut self, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        let new = self.copied_cells.0.clone();
        let count = new.len();
        let Some(book) = self.book() else { return };
        if count == 0 {
            return;
        }
        book.in_text = false;
        let mut entries = book.entries();
        entries.splice(at..at, new.into_iter().map(Entry::New));
        let select = |len| Selection::new(std::iter::once(at..at + count).collect(), Some(at), len);
        self.arrange(entries, vec![], select, w, cx);
    }

    fn split_cell(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let in_text = book.in_text;
        let cell = &book.cells[index];
        let points = if in_text {
            let selections = cell.editor.read(cx).selections();
            selections
                .into_iter()
                .map(|(range, _)| range.start)
                .collect()
        } else {
            vec![0]
        };
        let mut pieces = text::split(&cell.sent, points).into_iter();
        let (handle, editing) = (cell.handle, cell.look.editing);
        let first = pieces.next().unwrap_or_default();
        let new: Vec<_> = pieces
            .map(|text| {
                Entry::New(Draft {
                    markup: cell.markup,
                    language: cell.language.clone(),
                    text,
                    origin: Origin::Nothing,
                })
            })
            .collect();
        let count = new.len();
        if count == 0 {
            return;
        }
        let mut entries = book.entries();
        entries.splice(index + 1..index + 1, new);
        let end = first.len();
        let select = |len| Selection::single(index, len);
        self.arrange(entries, vec![(handle, first)], select, w, cx);
        let Some(book) = self.book() else { return };
        for cell in &mut book.cells[index + 1..index + 1 + count] {
            cell.look.editing = editing;
        }
        let editor = book.cells[index].editor.clone();
        editor.update(cx, |state, cx| {
            state.set_selections(vec![(end..end, false)], cx);
        });
    }

    /// Put the cells of each range into its first one.
    fn join_cells(&mut self, groups: Vec<Range<usize>>, w: &mut Window, cx: &mut Context<Self>) {
        if groups.is_empty() {
            return;
        }
        let joined = groups.into_iter().map(|range| range.collect()).collect();
        self.join(joined, w, cx);
    }

    fn join_all(&mut self, cells: BTreeSet<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.join(vec![cells], w, cx);
    }

    fn join(&mut self, groups: Vec<BTreeSet<usize>>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let focus = book.selection.focus;
        let mut gone = BTreeSet::new();
        let mut texts = Vec::new();
        let mut heads = Vec::new();
        let mut carets = Vec::new();
        for group in groups {
            let parts: Vec<_> = group
                .iter()
                .map(|&ix| book.cells[ix].sent.as_ref())
                .collect();
            let Some(&head) = group.first() else { continue };
            let handle = book.cells[head].handle;
            texts.push((handle, parts.join("\n")));
            carets.push(book.cells[head].editor.read(cx).selections());
            heads.push((handle, group.contains(&focus)));
            gone.extend(group.into_iter().skip(1));
        }
        let entries = book.entries().into_iter().enumerate();
        let entries: Vec<_> = entries
            .filter(|(index, _)| !gone.contains(index))
            .map(|(_, entry)| entry)
            .collect();
        let place = |handle: u64| {
            let same = |entry: &Entry| matches!(entry, Entry::Old(old) if *old == handle);
            entries.iter().position(same).unwrap_or(0)
        };
        let places: BTreeSet<_> = heads.iter().map(|(handle, _)| place(*handle)).collect();
        let main = heads
            .iter()
            .find(|(_, has_focus)| *has_focus)
            .or(heads.first());
        let main = main.map_or(0, |(handle, _)| place(*handle));
        let selection = Selection::from_indices(places, main, main);
        self.arrange(entries, texts, |_| selection, w, cx);
        let Some(book) = self.book() else { return };
        for ((handle, _), caret) in heads.into_iter().zip(carets) {
            if let Some(cell) = book.cells.iter_mut().find(|cell| cell.handle == handle) {
                cell.look.editing = cell.markup;
                cell.look.input = false;
                let editor = cell.editor.clone();
                editor.update(cx, |state, cx| state.set_selections(caret, cx));
            }
        }
    }

    /// Make cells of the other kind from cells, which keep the rest.
    fn change_kind(
        &mut self,
        cells: BTreeSet<usize>,
        markup: bool,
        language: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book() else { return };
        let (focus, in_text) = (book.selection.focus, book.in_text);
        let selection = book.selection.clone();
        let other: Vec<_> = cells
            .into_iter()
            .filter(|&ix| book.cells[ix].markup != markup)
            .collect();
        if other.is_empty() {
            return;
        }
        let caret = book.cells[focus].editor.read(cx).selections();
        let mut entries = book.entries();
        for &index in &other {
            let cell = &book.cells[index];
            entries[index] = Entry::New(Draft {
                markup,
                language: language.to_owned(),
                text: cell.sent.to_string(),
                origin: Origin::Heir(cell.handle),
            });
        }
        self.arrange(entries, vec![], |_| selection, w, cx);
        if let Some(book) = self.book()
            && other.contains(&focus)
            && in_text
        {
            let cell = &mut book.cells[focus];
            cell.look.editing = markup;
            cell.editor
                .update(cx, |state, cx| state.set_selections(caret, cx));
        }
    }

    pub(super) fn has_copied_cells(&self) -> bool {
        !self.copied_cells.0.is_empty()
    }

    /// Undo in a text that the last change to the cells wrote takes back that
    /// change.
    pub(in crate::workbench) fn undoes_cells(
        &mut self,
        editor: &Entity<EditorState>,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if (self.book()).is_some_and(|book| book.replaying > 0)
            || self.replays_cursors(editor, undo, cx)
        {
            return false;
        }
        let is_cell = |book: &mut Notebook| book.cells.iter().any(|cell| cell.editor == *editor);
        let found = self.shares_steps(self.active) && self.book().is_some_and(is_cell)
            || (self.book()).is_some_and(|book| book.is_rewritten(editor, undo));
        if found {
            self.cell_action(if undo { "undo" } else { "redo" }, None, w, cx);
        }
        found
    }

    /// Give a cell of a notebook the language that its text looks like.
    fn detect_cell_language(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let Some(cell) = book.cells.get(index) else {
            return;
        };
        let text = cell.editor.read(cx).value().to_string();
        let found = self.guess_language(&text);
        let Some(book) = self.book() else { return };
        match found.filter(|id| book.runs_language(id)) {
            Some(id) => self.set_cell_language(id.to_owned(), w, cx),
            None => self.message("warn", "Unable to detect cell language", cx),
        }
    }

    /// Another language for the selected cell. Markdown is a kind of cell.
    pub(in crate::workbench) fn set_cell_language(
        &mut self,
        language: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book() else { return };
        let asks = book.asks();
        let index = if asks {
            book.cells.len()
        } else {
            book.selection.focus
        };
        if book.disconnected || book.is_interactive() && !asks {
            return;
        }
        let before = (book.revision, book.selection.ranges.clone());
        let id = book.id.clone();
        let Some(cell) = book.face_mut(index) else {
            return;
        };
        let markup = language == "markdown" && !asks;
        if cell.markup != markup {
            self.change_kind(BTreeSet::from([index]), markup, &language, w, cx);
        } else if cell.language != language {
            cell.editor.update(cx, |state, cx| {
                state.set_highlighter(document::highlighter(&language).to_owned(), cx);
                state.refresh(cx);
            });
            let event = json!({"type":"notebook","op":"language","id":id,
                "handle":cell.handle,"language":language});
            cell.doc.mode = Some(language.clone());
            cell.language = language;
            if !asks {
                book.changed();
            }
            if let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) {
                book.configure_cells(&self.settings, self.host.as_ref(), cx);
            }
            self.send(event);
            self.settle_notebook(self.active);
            self.refresh_highlights(true, cx);
        }
        self.settle_cells(before, Then::default(), w, cx);
    }

    fn untitled_notebook(&self, uri: &Value) -> Option<usize> {
        let uri = format!("untitled:{}", uri["path"].as_str()?);
        let is = |book: &Notebook| {
            let own = book.untitled_uri.as_deref();
            own.is_some_and(|own| own.split('?').next() == Some(&uri))
        };
        (self.tabs.iter()).position(|tab| matches!(tab, Tab::Notebook(book) if is(book)))
    }

    /// The notebook with an address, or the one in front.
    pub(super) fn named_notebook(&self, document: &Value) -> Option<usize> {
        match file_commands::named(document) {
            Some(path) => self.notebook_index(&path),
            None if document["scheme"] == "untitled" => self.untitled_notebook(document),
            None => Some(self.active),
        }
    }

    /// A command from an extension, which can name the notebook and cells.
    pub(in crate::workbench) fn cell_call(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if layout::handles(id) {
            self.notebook_layout_command(id, arg, w, cx);
            return true;
        }
        let ranges = ranges(arg);
        // Interactive windows are named directly, and have no file.
        let document = match arg["document"].is_object() {
            true => &arg["document"],
            false => arg,
        };
        let Some(ix) = self.named_notebook(document) else {
            return false;
        };
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return false;
        };
        let Some(ranges) = ranges else {
            if ix != self.active {
                self.activate(ix, w, cx);
            }
            self.notebook_command(menus::native_id(id).unwrap_or_default(), w, cx);
            return true;
        };
        let cells = if ranges.is_empty() {
            BTreeSet::new()
        } else {
            Selection::new(ranges, None, book.cells.len()).indices()
        };
        match id {
            "notebook.cell.execute" | "notebook.cell.executeAndFocusContainer" => {
                let handles = book.code_of(cells);
                self.run_cells(ix, handles, cx);
            }
            "notebook.cell.cancelExecution" => {
                let cells = cells.into_iter().map(|index| &book.cells[index]);
                let handles: Vec<_> = cells
                    .filter(|cell| cell.running)
                    .map(|cell| cell.handle)
                    .collect();
                if !handles.is_empty() {
                    let event = json!({"type":"notebook","op":"cancel","id":book.id,
                        "handles":handles});
                    self.send(event);
                }
            }
            _ => {
                if ix != self.active {
                    self.activate(ix, w, cx);
                }
                if let Some(book) = self.book() {
                    let before = (book.revision, book.selection.ranges.clone());
                    let then = self.change_cells(id, cells, false, w, cx);
                    self.settle_cells(before, then, w, cx);
                }
            }
        }
        true
    }
}

/// Cells that an argument of a command names, in one of two forms.
fn ranges(arg: &Value) -> Option<Vec<Range<usize>>> {
    let range = |value: &Value| {
        let get = |key| value[key].as_u64().map(|at| at as usize);
        Some(get("start")?..get("end")?)
    };
    match arg["ranges"].as_array() {
        Some(list) => Some(list.iter().filter_map(range).collect()),
        None => range(arg).map(|range| vec![range]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_are_one_range() {
        assert_eq!(runs(&BTreeSet::from([0, 1, 3, 5, 6])), [0..2, 3..4, 5..7]);
        assert_eq!(runs(&BTreeSet::new()).len(), 0);
    }

    #[test]
    fn extensions_name_cells_by_one_range_or_several() {
        let one = ranges(&json!({"start": 1, "end": 3})).unwrap();
        assert_eq!((one.len(), &one[0]), (1, &(1..3)));
        let several = json!({"ranges": [{"start": 0, "end": 1}, {"start": 4, "end": 5}]});
        assert_eq!(ranges(&several), Some(vec![0..1, 4..5]));
        // No range is not the same as no argument.
        assert_eq!(ranges(&json!({"ranges": []})), Some(vec![]));
        assert_eq!(ranges(&json!(null)), None);
    }

    #[test]
    fn the_cell_toolbar_changes_sides_for_one_kind_of_notebook() {
        let side = |value| other_side(&value, "jupyter-notebook");
        assert_eq!(side(json!(null)), json!({"jupyter-notebook": "left"}));
        assert_eq!(
            side(json!({"default": "left", "other": "hidden"})),
            json!({"default": "left", "other": "hidden", "jupyter-notebook": "right"})
        );
        assert_eq!(
            side(json!("hidden")),
            json!({"default": "hidden", "jupyter-notebook": "right"})
        );
    }

    #[test]
    fn old_names_are_commands_too() {
        for name in ["addCode", "addMarkdown", "deleteCell"] {
            assert!(handles(renamed(name)), "{name}");
            assert_eq!(menus::native_id(name), Some(renamed(name)));
        }
        assert!(!handles("notebook.unknown") && !handles("runCell"));
    }
}
