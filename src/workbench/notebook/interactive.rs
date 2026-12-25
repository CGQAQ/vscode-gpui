//! Interactive windows and REPLs. Their cells are what ran, and only grow in
//! number. The box below them holds the code that runs next, with a history of
//! its own. The box of a REPL is the last cell of its notebook.
use super::*;
use crate::{host::notebook::Input, workbench::view::tool_button};
use arrange::{Draft, Entry, Origin};
use gpui::{Div, Pixels, div, prelude::*, px, rgb};
use gpui_kit::component::input::RopeExt;
use std::collections::VecDeque;

pub(super) const RUN: &str = "interactive.execute";
pub(super) const OLDER: &str = "interactive.history.previous";
pub(super) const NEWER: &str = "interactive.history.next";
pub(super) const TOP: &str = "interactive.scrollToTop";
pub(super) const BOTTOM: &str = "interactive.scrollToBottom";
pub(super) const CELLS: &str = "interactive.history.focus";
/// The cursor goes to the first or the last place in the box.
pub(super) const START: &str = "interactive.cursorTop";
pub(super) const END: &str = "interactive.cursorBottom";
const BOX: &str = "interactive.input.focus";
const CLEAR: &str = "interactive.input.clear";

pub(super) const ALWAYS_SCROLL: &str = "interactiveWindow.alwaysScrollOnNewCell";
pub(super) const WITH_SHIFT: &str = "interactiveWindow.executeWithShiftEnter";
pub(super) const ASKS: &str = "interactiveWindow.promptToSaveOnClose";
pub(super) const HINT: &str = "interactiveWindow.showExecutionHint";
/// Borders of the box with the keyboard and without it.
const ACTIVE: &str = "interactive.activeCodeBorder";
const INACTIVE: &str = "interactive.inactiveCodeBorder";
pub(super) const COLLAPSE: &str = "interactiveWindow.collapseCellInputCode";

/// How many texts the box remembers.
const PAST: usize = 50;
const PLAY: char = '\u{eb2c}';

pub(super) fn handles(id: &str) -> bool {
    id.starts_with("interactive.")
}

/// Whether a command makes sense for cells that already ran. The others would
/// change what the kernel has seen.
pub(super) fn allows(command: &str) -> bool {
    match command {
        keys::DOWN | keys::UP | keys::EXTEND_DOWN | keys::EXTEND_UP | keys::ALL | keys::ONE => true,
        "undo"
        | "redo"
        | "cursorTop"
        | "cursorBottom"
        | "runCell"
        | "deleteCell"
        | "deleteCell.confirmed"
        | "selectAllCells"
        | "saveNotebookAs" => true,
        "notebook.cell.cancelExecution"
        | "notebook.cell.clearOutputs"
        | "notebook.cell.copy"
        | "notebook.cell.delete"
        | "notebook.cell.edit"
        | "notebook.cell.quitEdit" => true,
        command => [
            "notebook.cancelExecution",
            "notebook.cell.collapse",
            "notebook.cell.openFailure",
            "notebook.cell.output.",
            "notebook.cell.expand",
            "notebook.cell.toggle",
            "notebook.cellOutput.",
            "notebook.centerActiveCell",
            "notebook.clearAllCellsOutputs",
            "notebook.clearAllInlineValues",
            "notebook.find",
            "notebook.focus",
            "notebook.fold",
            "notebook.hideFind",
            "notebook.interruptExecution",
            "notebook.openVariablesView",
            "notebook.output.",
            "notebook.quitEditAllCells",
            "notebook.reveal",
            "notebook.saveMimeTypeOrder",
            "notebook.selectKernel",
            "notebook.toggle",
            "notebook.unfold",
        ]
        .iter()
        .any(|start| command.starts_with(start)),
    }
}

/// Leave the commands in a menu that work here, and no lines side by side.
pub(super) fn keep_allowed(list: &mut Vec<&'static str>) {
    list.retain(|id| id.is_empty() || allows(id));
    list.dedup();
    if list.first() == Some(&"") {
        list.remove(0);
    }
}

/// The texts that ran from the box, the newest at the end. The last one is
/// what the user writes now, so that Down comes back to it.
#[derive(Debug, PartialEq)]
struct Past {
    texts: VecDeque<String>,
    at: usize,
}

impl Past {
    fn new(text: &str) -> Self {
        Self {
            texts: [text.to_owned()].into(),
            at: 0,
        }
    }

    /// The box has another text.
    fn write(&mut self, text: &str) {
        if self.texts[self.at] != text {
            self.replace(text);
        }
    }

    fn replace(&mut self, text: &str) {
        self.texts.pop_back();
        self.push(text);
    }

    /// Every text is in the list once, at its latest place.
    fn push(&mut self, text: &str) {
        self.texts.retain(|other| other != text);
        self.texts.push_back(text.to_owned());
        if self.texts.len() > PAST {
            self.texts.pop_front();
        }
        self.at = self.texts.len() - 1;
    }

    /// What ran is kept, and the box starts again.
    fn ran(&mut self, text: &str) {
        self.replace(text);
        self.push("");
    }

    fn step(&mut self, older: bool) -> &str {
        self.at = if older {
            self.at.saturating_sub(1)
        } else {
            (self.at + 1).min(self.texts.len() - 1)
        };
        &self.texts[self.at]
    }
}

/// The box below the cells.
pub(super) struct Prompt {
    /// Its text is like that of a cell, but it isn't one of the notebook.
    pub cell: Cell,
    /// Whether the keyboard goes to the box when a text has it.
    asks: bool,
    /// Whether nothing is lost when the window closes.
    pub scratch: bool,
    repl: bool,
    /// When a cell came last.
    grew: Option<std::time::Instant>,
    past: Past,
    /// The file that brings the window back after a restart.
    backup: Option<PathBuf>,
    /// Whether the end of the cells stays on the screen while they grow.
    follows: bool,
    /// How far the cells could scroll when they were last drawn.
    extent: Pixels,
}

impl Prompt {
    /// The box of another editor, which starts like the one that is shown.
    /// What ran belongs to the leader.
    pub(super) fn twin(&self, shown: &Self, cell: Cell) -> Self {
        Self {
            cell,
            asks: shown.asks,
            scratch: self.scratch,
            repl: self.repl,
            grew: None,
            past: Past::new(""),
            backup: self.backup.clone(),
            follows: shown.follows,
            extent: shown.extent,
        }
    }

    /// Swap what belongs to the editor.
    pub(super) fn exchange(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(&mut self.asks, &mut other.asks);
        swap(&mut self.follows, &mut other.follows);
        swap(&mut self.extent, &mut other.extent);
    }
}

impl Notebook {
    pub(in crate::workbench) fn is_interactive(&self) -> bool {
        self.prompt.is_some()
    }

    pub(in crate::workbench) fn is_repl(&self) -> bool {
        self.prompt.as_ref().is_some_and(|prompt| prompt.repl)
    }

    /// When a cell came last, if this is a REPL.
    pub(super) fn repl_grew(&self) -> Option<std::time::Instant> {
        self.prompt.as_ref().filter(|prompt| prompt.repl)?.grew
    }

    /// A cell came. Tells whether this is a REPL.
    pub(super) fn note_growth(&mut self) -> bool {
        let Some(prompt) = &mut self.prompt else {
            return false;
        };
        prompt.grew = Some(std::time::Instant::now());
        prompt.repl
    }

    /// Whether the cell ran in an interactive window, where it stays as it is.
    pub(super) fn is_past(&self, cell: &Cell) -> bool {
        (self.prompt.as_ref()).is_some_and(|prompt| prompt.cell.handle != cell.handle)
    }

    /// Whether the lines of a cell can fold. Those of the box can't.
    pub(super) fn can_fold(&self, cell: &Cell) -> bool {
        (self.prompt.as_ref()).is_none_or(|prompt| prompt.cell.handle != cell.handle)
    }

    /// The texts with lines to fold: those on the page, and the one with the
    /// cursor.
    pub(in crate::workbench) fn folding_texts(&self) -> impl Iterator<Item = &Document> {
        let prompt = self.prompt.as_ref().map(|prompt| &prompt.cell.editor);
        let texts = self.shown_texts().chain(self.text());
        texts.filter(move |doc| Some(&doc.editor) != prompt)
    }

    /// Whether the user writes in the box and not in a cell.
    pub(in crate::workbench) fn asks(&self) -> bool {
        self.in_text && self.prompt.as_ref().is_some_and(|prompt| prompt.asks)
    }

    fn has_keys(&self, w: &Window, cx: &App) -> bool {
        let list = self.list.as_ref().is_some_and(|list| list.is_focused(w));
        list || (self.texts()).any(|doc| doc.editor.focus_handle(cx).is_focused(w))
    }

    /// No extension host is there to delete what it has kept.
    pub(in crate::workbench) fn forget(&self) {
        if let Some(path) = self.backup().filter(|_| self.disconnected) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The next text that gets the keyboard is the box, or that of a cell.
    pub(super) fn ask(&mut self, asks: bool) {
        self.in_text = true;
        if let Some(prompt) = &mut self.prompt {
            prompt.asks = asks;
        }
    }

    /// The address of the box.
    pub(in crate::workbench) fn input_key(&self) -> Option<&Path> {
        self.prompt.as_ref()?.cell.doc.key()
    }

    /// The box counts as one more text after those of the cells.
    pub(super) fn faces(&self) -> impl Iterator<Item = &Cell> {
        let prompt = self.prompt.iter();
        self.cells.iter().chain(prompt.map(|prompt| &prompt.cell))
    }

    pub(super) fn faces_mut(&mut self) -> impl Iterator<Item = &mut Cell> {
        let prompt = self.prompt.iter_mut();
        let prompt = prompt.map(|prompt| &mut prompt.cell);
        self.cells.iter_mut().chain(prompt)
    }

    pub(super) fn face(&self, index: usize) -> Option<&Cell> {
        self.cells.get(index).or_else(|| {
            let prompt = self.prompt.as_ref()?;
            (index == self.cells.len()).then_some(&prompt.cell)
        })
    }

    pub(super) fn face_mut(&mut self, index: usize) -> Option<&mut Cell> {
        let len = self.cells.len();
        if index < len {
            return self.cells.get_mut(index);
        }
        let prompt = self.prompt.as_mut()?;
        (index == len).then_some(&mut prompt.cell)
    }

    /// The text that the user works in, or that of the selected cell.
    pub(super) fn chosen(&self) -> Option<&Cell> {
        self.face(if self.asks() {
            self.cells.len()
        } else {
            self.selection.focus
        })
    }

    pub(super) fn backup(&self) -> Option<&Path> {
        self.prompt.as_ref()?.backup.as_deref()
    }

    pub(super) fn is_scratch(&self) -> bool {
        self.prompt.as_ref().is_some_and(|prompt| prompt.scratch)
    }

    /// The box has another text. Only a REPL has it in the notebook.
    pub(super) fn asked(&mut self) {
        if let Some(prompt) = &mut self.prompt {
            prompt.past.write(&prompt.cell.sent);
        }
        if self.is_repl() {
            self.changed_for_good();
        }
    }

    fn sees_last(&self) -> bool {
        let seen = self.viewport.as_ref();
        seen.is_none_or(|range| range.end >= self.cells.len())
    }

    /// Show the end of the cells and stay there.
    pub(super) fn follow(&mut self) {
        if let Some(prompt) = &mut self.prompt {
            prompt.follows = true;
            self.scroll.scroll_to_bottom();
        }
    }

    /// The last cell has more to show.
    pub(super) fn grew(&mut self, settings: &settings::Settings) {
        if self.sees_last() || settings.get(ALWAYS_SCROLL, "") != false {
            self.follow();
        }
    }

    /// The cells were drawn. Tells whether they have to scroll further.
    fn settle(&mut self) -> bool {
        let (at, extent) = (self.scroll.offset().y, self.scroll.max_offset().y);
        let Some(prompt) = &mut self.prompt else {
            return false;
        };
        let grown = std::mem::replace(&mut prompt.extent, extent) != extent;
        if !grown {
            prompt.follows &= at <= px(1.) - extent;
            return false;
        }
        if prompt.follows {
            self.scroll.scroll_to_bottom();
        }
        prompt.follows
    }

    /// Whether the code of a cell is hidden from the start.
    pub(super) fn collapse_new(&mut self, handles: &[u64], ran: bool, value: Option<&str>) {
        let hides = match value {
            Some("always") => true,
            Some("never") => false,
            // Extensions tell nothing about it, which means the same there.
            _ => !ran,
        };
        if self.prompt.is_none() || !hides {
            return;
        }
        let new = self.cells.iter_mut().filter(|cell| !cell.markup);
        for cell in new.filter(|cell| handles.contains(&cell.handle)) {
            cell.look.input = true;
        }
    }

    /// The box below the cells, with a button that runs what is in it.
    pub(super) fn prompt_box(
        &self,
        app: &Workbench,
        options: &options::Options,
        cx: &mut Context<Workbench>,
    ) -> Option<Div> {
        let colors = crate::theme::palette(cx);
        let cell = &self.prompt.as_ref()?.cell;
        let settings = &app.settings;
        let front = app.tabs.get(app.active).and_then(Tab::book);
        let border = if self.asks() && front.is_some_and(|book| book.view == self.view) {
            crate::theme::tint(cx, ACTIVE, colors.accent, colors.accent)
        } else {
            crate::theme::tint(cx, INACTIVE, colors.border, colors.border)
        };
        let run = if self.is_repl() { repls::RUN } else { RUN };
        let play = tool_button("interactive-run", parts::title(run), cx)
            .child(
                gpui::svg()
                    .data(icons::drawn(PLAY))
                    .size(px(16.))
                    .text_color(rgb(colors.text)),
            )
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.notebook_command(run, w, cx);
            }));
        let metrics = app.metrics(None, &cell.language);
        let is_empty = cell.editor.read(cx).text().len() == 0;
        let hint = (is_empty && settings.get(HINT, "") != false).then(|| {
            let with_shift = settings.get(WITH_SHIFT, "") == true;
            let key = if with_shift { "shift-enter" } else { "enter" };
            let key = app.palette_shortcut(run, key, cx);
            let faint = "input.placeholderForeground";
            let faint = crate::theme::named_color(cx, faint, colors.panel);
            let words = div()
                .pl(px(4.))
                .italic()
                .whitespace_nowrap()
                .text_size(px(metrics.font))
                .line_height(px(metrics.height))
                .text_color(rgb(faint.unwrap_or(colors.dim)))
                .child(format!("Press {key} to execute."));
            hint(&cell.editor, words)
        });
        let lines = cell.editor.read(cx).text().lines_len() + app.spacer_rows(&cell.editor);
        let rows = cell.extent.rows(lines, 1);
        let field = self.text_box(app, cell, options, border, cx);
        let row = div()
            .flex()
            .min_h_0()
            .h(px((metrics.height * rows as f32).ceil() + 14.))
            .gap(px(6.))
            .child(play.self_start())
            .child(field.relative().h_full().flex_1().min_w_0().children(hint));
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .max_h(gpui::relative(0.5))
                .px(px(12.))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(colors.border))
                .child(row),
        )
    }
}

/// Words where the text of an editor would start.
fn hint(editor: &Entity<EditorState>, words: Div) -> impl IntoElement + use<> {
    let editor = editor.clone();
    gpui::canvas(
        move |_, w, cx| {
            let editor = editor.read(cx);
            let left = editor.input_bounds().left() + editor.text_origin_offset()?;
            let at = gpui::point(left, editor.row_bounds(0)?.top());
            let mut words = words.into_any_element();
            words.layout_as_root(gpui::AvailableSpace::min_size(), w, cx);
            words.prepaint_at(at, w, cx);
            Some(words)
        },
        |_, words, w, cx| {
            if let Some(mut words) = words {
                words.paint(w, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// Whether the start and the end of the cells are on the screen.
    pub(in crate::workbench) fn ends(&self) -> (bool, bool) {
        let (at, extent) = (self.scroll.offset().y, self.scroll.max_offset().y);
        (at >= px(-1.), at <= px(1.) - extent)
    }
}

impl Tab {
    /// Whether it is an interactive window or a REPL.
    pub(in crate::workbench) fn has_box(&self) -> bool {
        self.book().is_some_and(Notebook::is_interactive)
    }

    /// Whether the host keeps all of this window for the next start.
    pub(in crate::workbench) fn is_kept(&self) -> bool {
        self.book().is_some_and(|book| book.backup().is_some())
    }

    /// Whether this window is lost when the user discards all changes.
    pub(in crate::workbench) fn is_dirty_window(&self) -> bool {
        self.is_kept() && self.dirty()
    }
}

impl Workbench {
    /// The box of a window that opens.
    pub(super) fn make_prompt(
        &mut self,
        input: Input,
        home: &Home,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Prompt {
        let Input {
            uri,
            repl,
            scratch,
            backup,
            cell,
        } = input;
        let past = Past::new(&cell.text);
        let mut cell = self.make_cell(cell, home, w, cx);
        cell.doc.address = Some(uri.into());
        cell.editor
            .update(cx, |state, cx| state.set_readonly(false, cx));
        Prompt {
            cell,
            asks: true,
            scratch,
            repl,
            grew: None,
            past,
            backup,
            follows: true,
            extent: px(0.),
        }
    }

    /// The interactive window that a command is for: the one in front.
    fn window_mut(&mut self, ix: usize) -> Option<&mut Notebook> {
        match self.tabs.get_mut(ix) {
            Some(Tab::Notebook(book)) if book.is_interactive() => Some(book),
            _ => None,
        }
    }

    pub(in crate::workbench) fn has_interactive_window(&self) -> bool {
        self.recent_window().is_some()
    }

    fn recent_window(&self) -> Option<usize> {
        let order = self.groups.editor_order(editor_switch::Order::Recent);
        let is = |ix: &usize| matches!(&self.tabs[*ix], Tab::Notebook(book) if book.is_interactive() && !book.is_repl());
        order.into_iter().find(is)
    }

    /// Whether the command palette leaves out a command of notebooks.
    pub(in crate::workbench) fn hides_cell_command(&self, id: &str) -> bool {
        let book = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => Some(book),
            _ => None,
        };
        let interactive = book.is_some_and(|book| book.is_interactive());
        let repl = book.is_some_and(|book| book.is_repl());
        match id {
            BOX => self.recent_window().is_none(),
            CELLS => !interactive || repl,
            repls::RUN => true,
            id if variables::handles(id) && self.variables.is_known => false,
            variables::FOCUS => true,
            id if repls::handles(id) => !self.has_recent_repl(),
            id if handles(id) => true,
            layout::CONFIGURE => false,
            layout::SELECT => self.settings.get(layout::GUIDED, "") != true,
            id if layout::handles(id) => true,
            id if cursors::handles(id) => book.is_none() || interactive || !self.has_cell_cursors(),
            whole_output::SHOW | output_preview::OPEN => true,
            failures::ACTIONS => !book
                .and_then(|book| book.chosen())
                .is_some_and(|cell| self.failure_of(cell).is_some()),
            id => commands::handles(id) && (book.is_none() || interactive && !allows(id)),
        }
    }

    pub(super) fn window_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let mut ix = self.active;
        if id == BOX
            && self.window_mut(ix).is_none()
            && let Some(recent) = self.recent_window()
        {
            self.activate(recent, w, cx);
            ix = self.active;
        }
        let Some(book) = self.window_mut(ix) else {
            return;
        };
        match id {
            RUN | repls::RUN => return self.run_prompt(w, cx),
            CLEAR => return self.write_prompt("", w, cx),
            OLDER | NEWER => {
                let older = id == OLDER;
                let Some(prompt) = &mut book.prompt else {
                    return;
                };
                let text = prompt.past.step(older).to_owned();
                if !(older && text.is_empty()) {
                    self.write_prompt(&text, w, cx);
                }
                return;
            }
            START | END => {
                if let Some(cell) = book.chosen() {
                    cell.editor.update(cx, |state, cx| {
                        let at = if id == START { 0 } else { state.text().len() };
                        state.set_selections(vec![(at..at, false)], cx);
                    });
                }
            }
            TOP => book.scroll.set_offset(gpui::point(px(0.), px(0.))),
            BOTTOM => book.follow(),
            BOX | CELLS => {
                book.ask(true);
                book.in_text = id == BOX;
                self.focus_editor(w, cx);
                self.tell_cell();
            }
            _ => {}
        }
        cx.notify();
    }

    /// Give the box another text, with the cursor at its start.
    fn write_prompt(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(book) = self.window_mut(ix) else {
            return;
        };
        let Some(key) = book.input_key().map(Path::to_owned) else {
            return;
        };
        self.in_text_at(&key, |app| {
            let editor = app.tabs[ix].text_editor().cloned();
            app.edit_for_extension(ix, text, &[], None, w, cx);
            if let Some(editor) = editor {
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(0..0, false)], cx);
                });
            }
            app.changed_with_eol(ix, None, w, cx);
        });
    }

    /// Run the text in the box as a new cell at the end.
    fn run_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(book) = self.window_mut(ix) else {
            return;
        };
        let (blocked, busy) = (book.disconnected, book.saving() || book.kernel.busy);
        let Some(prompt) = &mut book.prompt else {
            return;
        };
        let editor = prompt.cell.editor.read(cx);
        let text = editor.value().to_string();
        if text.trim().is_empty() || editor.is_composing() {
            return;
        }
        if blocked {
            return self.message("error", "The notebook extension host has stopped.", cx);
        }
        if busy {
            return self.message("info", "Wait until the notebook is saved or has run.", cx);
        }
        prompt.past.ran(&text);
        let language = prompt.cell.language.clone();
        let mut entries = book.entries();
        let at = entries.len();
        entries.push(Entry::New(Draft {
            markup: false,
            language,
            text,
            origin: Origin::Nothing,
        }));
        self.write_prompt("", w, cx);
        let select = |len| Selection::single(at, len);
        self.arrange_in(ix, entries, vec![], select, w, cx);
        let collapse = self.settings.get(COLLAPSE, "").as_str().map(str::to_owned);
        let Some(book) = self.window_mut(ix) else {
            return;
        };
        // What ran can't be undone.
        book.history = Default::default();
        // Other editors stay where they are, or go to the end.
        book.aims = false;
        let id = book.id.clone();
        let handles: Vec<_> = book.cell_handle(at).into_iter().collect();
        book.collapse_new(&handles, true, collapse.as_deref());
        book.follow();
        let mut events = book.look_events();
        events.push(book.selection_event());
        for event in events {
            self.send(event);
        }
        self.window_grew(&id);
        self.run_cells(ix, handles, cx);
        self.repl_ran(ix, w, cx);
        self.title(w);
        cx.notify();
    }

    /// An extension put cells into a window.
    pub(super) fn cells_added(
        &mut self,
        ix: usize,
        before: &[u64],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let collapse = self.settings.get(COLLAPSE, "").as_str().map(str::to_owned);
        let Some(book) = self.window_mut(ix) else {
            return;
        };
        let handles = book.cells.iter().map(|cell| cell.handle);
        let new: Vec<_> = handles.filter(|handle| !before.contains(handle)).collect();
        if new.is_empty() {
            return;
        }
        book.collapse_new(&new, false, collapse.as_deref());
        let (id, events) = (book.id.clone(), book.look_events());
        events.into_iter().for_each(|event| self.send(event));
        self.window_grew(&id);
        self.repl_ran(ix, w, cx);
    }

    /// The last cell has more to show, in every editor of the window.
    pub(super) fn window_grew(&mut self, id: &str) {
        let books = self.tabs.iter_mut().filter_map(Tab::book_mut);
        for book in books.filter(|book| book.id == id) {
            book.grew(&self.settings);
        }
    }

    /// The editor of a window that shows it for an extension. Only the user
    /// makes more of them.
    pub(super) fn box_to_show(&self, ix: usize, placement: &host::Placement) -> usize {
        let is_it = |slot: &usize| self.own_index(*slot) == Some(ix);
        let chosen = placement.column.filter(|&col| col >= 0 || col == -2);
        let Some(column) = chosen else { return ix };
        let down = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "")
            == "down";
        let group = self.groups.existing_column(column, down);
        let mut there = group
            .into_iter()
            .flat_map(|group| self.groups.indices(group));
        let there = there.find(|slot| is_it(slot)).copied();
        let mut all = (0..self.groups.len()).flat_map(|group| self.groups.indices(group));
        there
            .or_else(|| all.find(|slot| is_it(slot)).copied())
            .unwrap_or(ix)
    }

    /// Nothing brings these windows back.
    pub(in crate::workbench) fn drop_dirty_windows(&self) {
        for tab in self.tabs.iter().filter(|tab| tab.is_dirty_window()) {
            if let Tab::Notebook(book) = tab {
                self.send(json!({"type":"notebook","op":"close","id":book.id}));
            }
        }
    }

    /// The notebooks of the last extension host open again from what is in
    /// their files, or beside them.
    pub(in crate::workbench) fn reopen_windows(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            let Tab::Notebook(book) = &self.tabs[ix] else {
                continue;
            };
            let returns = book.disconnected && book.can_come_back();
            let Some(path) = book.page().filter(|_| returns) else {
                continue;
            };
            let path = path.to_owned();
            self.wait_for_host(ix);
            self.wait_as_page(ix, path, w, cx);
        }
    }

    /// Put a page in the place of a notebook until the host has read it again.
    pub(super) fn wait_as_page(
        &mut self,
        ix: usize,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Notebook(book) = &self.tabs[ix] else {
            return;
        };
        let (had_keys, id) = (book.has_keys(w, cx), book.id.clone());
        // The page comes last, and takes the place of the notebook.
        let page = self.add_unopened(path.clone(), unopened::Why::Notebook(None), w, cx);
        if page + 1 == self.tabs.len() {
            let old = self.tabs.swap_remove(ix);
            self.keep_place(ix, old.last_place());
            old.release_preview_images(w, cx);
            if let Tab::Notebook(book) = old {
                self.keep_notebook(*book, w, cx);
            }
        }
        // The other editors wait as well.
        let is_twin = |tab: &Tab| matches!(tab, Tab::Twin(book) if book.id == id);
        while let Some(ix) = self.tabs.iter().position(is_twin)
            && self.add_waiting_page(&path).is_some()
        {
            let old = self.tabs.swap_remove(ix);
            self.keep_place(ix, old.last_place());
            old.release_preview_images(w, cx);
        }
        if had_keys {
            w.focus(&self.focus, cx);
        }
    }

    /// Outputs and pages of a window can get taller at any time.
    pub(super) fn follow_cells(&mut self, view: &str, cx: &mut Context<Self>) {
        if self.view_mut(view).is_some_and(Notebook::settle) {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_goes_back_to_what_ran_and_forward_to_what_was_being_written() {
        let mut past = Past::new("");
        past.write("a");
        past.ran("a");
        past.write("b");
        past.ran("b");
        past.write("dra");
        past.write("draft");
        assert_eq!(past.step(true), "b");
        // Showing it in the box is no change.
        past.write("b");
        assert_eq!(past.step(true), "a");
        assert_eq!(past.step(true), "a");
        assert_eq!(past.step(false), "b");
        assert_eq!(past.step(false), "draft");
        assert_eq!(past.step(false), "draft");
        // A changed text of the past becomes the one being written.
        past.step(true);
        past.write("b2");
        assert_eq!(past.texts, ["a", "b", "b2"]);
        assert_eq!(past.step(true), "b");
    }

    #[test]
    fn every_text_is_remembered_once_and_old_ones_go() {
        let mut past = Past::new("");
        for text in ["a", "b", "a"] {
            past.write(text);
            past.ran(text);
        }
        assert_eq!(past.texts, ["b", "a", ""]);
        for number in 0..80 {
            past.ran(&number.to_string());
        }
        assert_eq!(past.texts.len(), PAST);
        assert_eq!(past.texts.front().unwrap(), "31");
        assert_eq!(past.texts.back().unwrap(), "");
    }

    #[test]
    fn cells_that_ran_can_be_shown_and_deleted_but_not_changed() {
        for id in [
            "notebook.cell.delete",
            "notebook.cell.copy",
            "notebook.cell.collapseCellInput",
            "notebook.cell.expandAllCellOutputs",
            "notebook.selectKernel",
            "notebook.interruptExecution",
        ] {
            assert!(allows(id), "{id}");
        }
        for id in [
            "notebook.cell.cut",
            "notebook.cell.paste",
            "notebook.cell.split",
            "notebook.cell.moveUp",
            "notebook.cell.execute",
            "notebook.cell.changeToMarkdown",
            "notebook.cell.insertCodeCellBelow",
            "notebook.execute",
            "addCode",
        ] {
            assert!(!allows(id), "{id}");
        }
    }
}
