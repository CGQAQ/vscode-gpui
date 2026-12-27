//! The outline of a notebook. The Outline view, the breadcrumbs, Go to Symbol
//! and the headings that stay in view use the same entries.
use super::*;
use crate::workbench::locale::NativeMenu;
#[cfg(test)]
mod cases;
pub(in crate::workbench) mod entries;
use crate::host::{Symbol, notebook::CellSymbols};
use document::Pos;
use entries::{CODE, HEADING, Part, TEXT, at_cell, cell_at};
use gpui::{Pixels, Point};
use std::rc::Rc;

/// As long as VS Code waits after a change.
const PAUSE: Duration = Duration::from_millis(300);
/// Only this many cells with code tell their symbols.
const MOST: usize = 50;

const HEADINGS_ONLY: &str = "notebook.outline.toggleShowMarkdownHeadersOnly";
const CODE_CELLS: &str = "notebook.outline.toggleCodeCells";
const CODE_SYMBOLS: &str = "notebook.outline.toggleCodeCellSymbols";
pub(super) const RUN_ONE: &str = "notebook.section.runSingleCell";
pub(super) const RUN: &str = "notebook.section.runCells";
pub(super) const FOLD: &str = "notebook.section.foldSection";
pub(super) const EXPAND: &str = "notebook.section.expandSection";

/// Commands that change a setting, the setting and its default.
const SETTINGS: [(&str, &str, bool); 4] = [
    (
        HEADINGS_ONLY,
        "notebook.outline.showMarkdownHeadersOnly",
        true,
    ),
    (CODE_CELLS, "notebook.outline.showCodeCells", false),
    (CODE_SYMBOLS, "notebook.outline.showCodeCellSymbols", true),
    (sticky::TOGGLE, sticky::ENABLED, false),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, RUN_ONE | FOLD | EXPAND) || SETTINGS.iter().any(|(command, ..)| *command == id)
}

/// What only the menus of the Outline view offer, as in VS Code.
pub(super) fn is_in_menus(id: &str) -> bool {
    handles(id) && id != sticky::TOGGLE
}

/// A command for a section, from a menu: the notebook, the cell and the command.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct SectionAction(pub String, pub u64, pub &'static str);

/// Which entries the settings leave out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Shown {
    headings_only: bool,
    code: bool,
    symbols: bool,
    code_in_crumbs: bool,
}

impl Shown {
    pub fn read(settings: &settings::Settings, path: Option<&Path>) -> Self {
        let get = |key: &str| settings.at(path, key, "");
        Self {
            headings_only: get(SETTINGS[0].1) != false,
            code: get(SETTINGS[1].1) == true,
            symbols: get(SETTINGS[2].1) != false,
            code_in_crumbs: get("notebook.breadcrumbs.showCodeCells") != false,
        }
    }

    /// Whether lists leave out this kind of entry.
    pub fn hides(&self, kind: u32) -> bool {
        match kind {
            HEADING => false,
            TEXT => self.headings_only,
            CODE => !self.code,
            _ => !(self.code && self.symbols),
        }
    }

    pub fn hides_in_crumbs(&self, kind: u32) -> bool {
        kind == CODE && !self.code_in_crumbs
    }

    fn needs_symbols(&self) -> bool {
        self.code && self.symbols
    }
}

#[derive(Default)]
pub(super) struct Outline {
    /// Counts the changes of the entries.
    version: u64,
    pub(super) entries: Rc<Vec<Symbol>>,
    /// The cells that the entries count.
    handles: Vec<u64>,
    /// The state of the notebook that the entries show, and the one that a
    /// task waits for.
    seen: Option<u64>,
    due: Option<u64>,
    task: Option<Task<()>>,
    parts: BTreeMap<u64, (SharedString, Part)>,
    symbols: BTreeMap<u64, Vec<Symbol>>,
    /// The texts that the host was asked about.
    asked: BTreeMap<u64, SharedString>,
    observing: bool,
    /// The cell that a list points at.
    pub(super) pointed: Option<u64>,
}

/// Where a notebook was before a list showed other places in it.
pub(in crate::workbench) struct Before {
    id: String,
    /// The first cell of the page, unless that is at its start.
    place: Option<(u64, f32)>,
}

impl Outline {
    /// Show the entries of another editor of the notebook.
    pub(super) fn follow(&mut self, own: &Self) {
        if self.version != own.version {
            self.version = own.version;
            self.entries = own.entries.clone();
        }
        if self.handles != own.handles {
            self.handles.clone_from(&own.handles);
        }
    }
}

impl Notebook {
    pub(in crate::workbench) fn outline_version(&self) -> u64 {
        self.outline.version
    }

    pub(in crate::workbench) fn outline_entries(&self) -> Vec<Symbol> {
        self.outline.entries.to_vec()
    }

    /// The position of the selected cell among the entries.
    pub(in crate::workbench) fn outline_position(&self) -> Pos {
        at_cell(self.selection.focus)
    }

    /// The entry of a cell with code that has this problem.
    pub(in crate::workbench) fn outline_cell(&self, problem: &host::Problem) -> Option<Pos> {
        let is = |cell: &&Cell| cell.doc.key() == Some(problem.path.as_path());
        let cell = self.cells.iter().find(is).filter(|cell| !cell.markup)?;
        let handles = &self.outline.handles;
        let index = handles.iter().position(|handle| *handle == cell.handle)?;
        problem
            .applies_to_version(cell.doc.version)
            .then(|| at_cell(index))
    }

    /// The name that lists show and remember the notebook by.
    pub(in crate::workbench) fn outline_path(&self) -> PathBuf {
        let path = self.path.clone();
        path.unwrap_or_else(|| PathBuf::from(&self.title))
    }

    fn refresh_outline(&mut self) {
        let outline = &mut self.outline;
        outline.seen = Some(self.revision);
        outline.due = None;
        outline.task = None;
        let mut known = std::mem::take(&mut outline.parts);
        for cell in &self.cells {
            let old = known.remove(&cell.handle);
            let old = old.filter(|(text, part)| {
                cell.markup && *text == cell.sent && !matches!(part, Part::Code(..))
            });
            let part = old.unwrap_or_else(|| {
                let part = if cell.markup {
                    entries::read(&cell.sent)
                } else {
                    let symbols = outline.symbols.get(&cell.handle).cloned();
                    entries::code(&cell.sent, symbols.unwrap_or_default())
                };
                (cell.sent.clone(), part)
            });
            outline.parts.insert(cell.handle, part);
        }
        let there = &outline.parts;
        outline.symbols.retain(|cell, _| there.contains_key(cell));
        outline.asked.retain(|cell, _| there.contains_key(cell));
        outline.handles = self.cells.iter().map(|cell| cell.handle).collect();
        let parts = outline
            .handles
            .iter()
            .map(|handle| &outline.parts[handle].1);
        let entries = entries::entries(parts);
        if entries != *outline.entries || outline.version == 0 {
            outline.entries = Rc::new(entries);
            outline.version += 1;
        }
    }

    /// Cells whose symbols the host was not asked for since they changed.
    fn unknown_symbols(&mut self) -> Vec<u64> {
        let code = self.cells.iter().filter(|cell| !cell.markup).take(MOST);
        let asked = &mut self.outline.asked;
        let new = code.filter(|cell| asked.get(&cell.handle) != Some(&cell.sent));
        let new: Vec<_> = new.map(|cell| (cell.handle, cell.sent.clone())).collect();
        let handles = new.iter().map(|(handle, _)| *handle).collect();
        asked.extend(new);
        handles
    }

    /// Where the cell of an entry is now.
    fn cell_of(&self, symbol: &Symbol) -> Option<(usize, Option<Pos>)> {
        let (cell, place) = cell_at(symbol);
        let handle = self.outline.handles.get(cell)?;
        let index = self.cells.iter().position(|cell| cell.handle == *handle)?;
        Some((index, place))
    }

    /// The buttons that an entry has: its cell, what runs it, and whether its
    /// section is folded.
    pub(in crate::workbench) fn entry_actions(
        &self,
        symbol: &Symbol,
    ) -> Option<(u64, &'static str, Option<bool>)> {
        let (index, _) = self.cell_of(symbol)?;
        let handle = self.cells[index].handle;
        match symbol.kind {
            CODE => Some((handle, RUN_ONE, None)),
            HEADING => {
                let (_, folded) = self.section(index)?;
                Some((handle, RUN, Some(folded)))
            }
            _ => None,
        }
    }

    pub(in crate::workbench) fn entry_runs(&self, symbol: &Symbol) -> bool {
        let cell = self.cell_of(symbol).map(|(index, _)| &self.cells[index]);
        symbol.kind == CODE && cell.is_some_and(|cell| cell.running)
    }

    /// Scroll to the middle unless all of the cell is in view.
    fn show_in_middle(&mut self, index: usize) {
        let view = self.scroll.bounds();
        let Some(cell) = self.place_of(index) else {
            return;
        };
        if cell.size.height > view.size.height {
            self.scroll.scroll_to_top_of_item(index);
        } else if cell.top() < view.top() - look::SLACK
            || cell.bottom() > view.bottom() + look::SLACK
        {
            self.scroll.scroll_to_middle(index);
        }
    }
}

impl Workbench {
    fn book_by_id(&self, id: &str) -> Option<&Notebook> {
        match self.tabs.get(self.notebook_by_id(id)?)? {
            Tab::Notebook(book) => Some(book),
            _ => None,
        }
    }

    pub(super) fn book_by_id_mut(&mut self, id: &str) -> Option<&mut Notebook> {
        let ix = self.notebook_by_id(id)?;
        match self.tabs.get_mut(ix)? {
            Tab::Notebook(book) => Some(book),
            _ => None,
        }
    }

    /// Called for each frame, so that no change of a visible notebook is
    /// missed.
    pub(in crate::workbench) fn sync_book_outlines(&mut self, cx: &mut Context<Self>) {
        let open = self.section_open(explorer::sections::Section::Outline);
        for group in 0..self.groups.len() {
            let Some(ix) = self.groups.selected(group) else {
                continue;
            };
            // Any editor on the screen needs what only the leader keeps.
            let ix = match self.tabs.get(ix).and_then(Tab::book) {
                Some(_) => self.own_index(ix).unwrap_or(ix),
                None => continue,
            };
            let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
                continue;
            };
            let observing = open
                && ix == self.active
                && Shown::read(&self.settings, book.path.as_deref()).needs_symbols();
            let started = observing && !book.outline.observing;
            book.outline.observing = observing;
            let id = book.id.clone();
            if book.outline.seen.is_none() {
                book.refresh_outline();
            } else if book.outline.seen != Some(book.revision)
                && book.outline.due != Some(book.revision)
            {
                book.outline.due = Some(book.revision);
                let id = id.clone();
                book.outline.task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    let _ = this.update(cx, |app, cx| {
                        if let Some(book) = app.book_by_id_mut(&id) {
                            book.refresh_outline();
                            app.ask_for_symbols(&id);
                            cx.notify();
                        }
                    });
                }));
            }
            if started {
                self.ask_for_symbols(&id);
            }
        }
    }

    fn ask_for_symbols(&mut self, id: &str) {
        let Some(book) = self.book_by_id_mut(id) else {
            return;
        };
        if !book.outline.observing || book.disconnected {
            return;
        }
        let handles = book.unknown_symbols();
        if !handles.is_empty() {
            self.send(json!({"type":"notebook", "op":"symbols", "id":id, "handles":handles}));
        }
    }

    pub(super) fn receive_cell_symbols(
        &mut self,
        id: &str,
        cells: Vec<CellSymbols>,
        cx: &mut Context<Self>,
    ) {
        let all = self
            .settings
            .at(None, "notebook.gotoSymbols.showAllSymbols", "")
            != false;
        let Some(book) = self.book_by_id_mut(id) else {
            return;
        };
        let cells = cells.into_iter().map(|cell| (cell.handle, cell.items));
        book.outline.symbols.extend(cells);
        book.refresh_outline();
        let entries = book.outline.entries.clone();
        if let Some(Picker::DocumentSymbols { book, items, .. }) = &mut self.picker
            && book.as_deref() == Some(id)
        {
            *items = Some(entries::listed(&entries, all));
            self.filter(cx);
        }
        cx.notify();
    }

    /// Go to Symbol in the active notebook.
    pub(in crate::workbench) fn book_symbols(
        &mut self,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.dismiss(w, cx);
        }
        let all = self
            .settings
            .at(None, "notebook.gotoSymbols.showAllSymbols", "")
            != false;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        book.refresh_outline();
        let handles = match all && !book.disconnected {
            true => book.unknown_symbols(),
            false => vec![],
        };
        let (id, path) = (book.id.clone(), book.outline_path());
        let (version, entries) = (book.outline.version, book.outline.entries.clone());
        let items = handles.is_empty().then(|| entries::listed(&entries, all));
        if !handles.is_empty() {
            self.send(json!({"type":"notebook", "op":"symbols", "id":id, "handles":handles}));
        }
        self.symbol_session += 1;
        let picker = Picker::DocumentSymbols {
            session: self.symbol_session,
            panel: None,
            book: Some(id),
            path,
            version,
            items,
        };
        self.pick_with_query(picker, query, w, cx);
    }

    /// Select the cell of an entry, or put the cursor on its symbol. `enter`
    /// also moves the keyboard there.
    pub(in crate::workbench) fn show_entry(
        &mut self,
        id: &str,
        symbol: &Symbol,
        enter: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book_by_id_mut(id) else {
            return;
        };
        let Some((index, place)) = book.cell_of(symbol) else {
            return;
        };
        let ranges = book.selection.ranges.clone();
        book.unfold_to(index);
        book.show_in_list(index);
        book.outline.pointed = None;
        if let Some(at) = place {
            let cell = &mut book.cells[index];
            cell.look.input = false;
            multi_cursor::set(&cell.editor, (at, at), &[], cx);
            let handle = cell.handle;
            book.in_text = true;
            book.show_text(handle, None);
        } else {
            book.in_text = enter && symbol.kind == CODE && book.cells[index].shows_text();
            book.scroll.scroll_to_top_of_item(index);
        }
        book.sticky.keep(index);
        let mut events = book.look_events();
        if book.selection.ranges != ranges {
            events.push(book.selection_event());
        }
        let is_active = self.notebook_by_id(id) == Some(self.active);
        if enter
            && is_active
            && let Some(book) = self.book_by_id(id)
        {
            book.focus(&self.focus, w, cx);
        }
        for event in events {
            self.send(event);
        }
        cx.notify();
    }

    /// Choose the first entry of a cell in the active notebook.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn show_entry_of_cell(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let book = self.tabs[self.active].book().unwrap();
        let mut entries = book.outline.entries.iter();
        let entry = entries.find(|entry| entries::cell_at(entry).0 == index);
        let (id, entry) = (book.id.clone(), entry.unwrap().clone());
        self.show_entry(&id, &entry, true, w, cx);
    }

    /// Let the notebook show the cell of an entry while a list is open.
    pub(in crate::workbench) fn point_at_entry(
        &mut self,
        id: &str,
        symbol: &Symbol,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book_by_id_mut(id) else {
            return;
        };
        let Some((mut index, _)) = book.cell_of(symbol) else {
            return;
        };
        // A folded cell is behind its heading.
        if book.hidden().contains(&index) {
            index = book.neighbor(index, false).unwrap_or(index);
        }
        book.outline.pointed = Some(book.cells[index].handle);
        book.show_in_middle(index);
        cx.notify();
    }

    /// The active notebook, to come back to the same place.
    pub(in crate::workbench) fn book_place(&self) -> Option<Before> {
        match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => Some(Before {
                id: book.id.clone(),
                place: book.anchor(),
            }),
            _ => None,
        }
    }

    pub(in crate::workbench) fn return_to_book(&mut self, before: &Before) {
        if let Some(book) = self.book_by_id_mut(&before.id) {
            book.outline.pointed = None;
            book.scroll.set_offset(Default::default());
            book.stay_at(before.place);
        }
    }

    pub(in crate::workbench) fn point_away_from_cells(&mut self) {
        for tab in &mut self.tabs {
            if let Some(book) = tab.book_mut() {
                book.outline.pointed = None;
            }
        }
    }

    pub(super) fn outline_book_command(
        &mut self,
        id: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, key, usual)) = SETTINGS.iter().find(|(command, ..)| *command == id) {
            let on = self.settings.get(key, "").as_bool().unwrap_or(*usual);
            let local = self.settings.workspace.get(key).is_some();
            if let Err(error) = self.write_preference(local, key, json!(!on), cx) {
                let text = format!("Could not change the setting {key}. {error:#}");
                self.message("error", text, cx);
            }
            return;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(cell) = book.cells.get(book.selection.focus) {
            let action = SectionAction(book.id.clone(), cell.handle, id);
            self.section_action(&action, w, cx);
        }
    }

    pub(in crate::workbench) fn section_action(
        &mut self,
        SectionAction(id, handle, command): &SectionAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        let Some(book) = self.book_by_id_mut(id) else {
            return;
        };
        let Some(index) = (book.cells.iter()).position(|cell| cell.handle == *handle) else {
            return;
        };
        match *command {
            RUN_ONE => {
                let cells = book.code_of([index]);
                self.run_cells(ix, cells, cx);
            }
            RUN => {
                if let Some((section, _)) = book.section(index) {
                    let cells = book.code_of(section);
                    self.run_cells(ix, cells, cx);
                }
            }
            FOLD | EXPAND => {
                book.fold_down(index, *command == FOLD);
                // The selected cell can be in the section.
                if book.hidden().contains(&book.selection.focus) {
                    book.show_in_list(index);
                    let event = book.selection_event();
                    let list = book.list.as_ref();
                    let had_keys = list.is_some_and(|list| list.contains_focused(w, cx));
                    if let Some(book) = self.book_by_id(id).filter(|_| had_keys) {
                        book.focus(&self.focus, w, cx);
                    }
                    self.send(event);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The menu that filters the Outline view of a notebook.
    pub(in crate::workbench) fn outline_filter_menu(
        &self,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let item = |menu: NativeMenu, title: &'static str, (id, key, usual)| {
            let on = self.settings.get(key, "").as_bool().unwrap_or(usual);
            menu.menu_with_check(title, on, Box::new(Cmd(id)))
        };
        let menu = item(NativeMenu::new(), "Markdown Headers Only", SETTINGS[0]).separator();
        let menu = item(menu, "Code Cells", SETTINGS[1]);
        item(menu, "Code Cell Symbols", SETTINGS[2]).show(position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_choose_the_entries() {
        let mut settings = settings::Settings::default();
        let hidden = |settings: &settings::Settings| {
            let shown = Shown::read(settings, None);
            [HEADING, TEXT, CODE, 11].map(|kind| shown.hides(kind))
        };
        assert_eq!(hidden(&settings), [false, true, true, true]);
        settings.user = json!({"notebook.outline.showCodeCells": true});
        assert_eq!(hidden(&settings), [false, true, false, false]);
        settings.user["notebook.outline.showCodeCellSymbols"] = json!(false);
        settings.user["notebook.outline.showMarkdownHeadersOnly"] = json!(false);
        settings.user["notebook.breadcrumbs.showCodeCells"] = json!(false);
        assert_eq!(hidden(&settings), [false, false, false, true]);
        let shown = Shown::read(&settings, None);
        assert!(shown.hides_in_crumbs(CODE) && !shown.hides_in_crumbs(TEXT));
    }

    #[test]
    fn menus_have_commands_that_the_palette_leaves_out() {
        let ids = COMMANDS.iter().map(|row| row.0);
        assert_eq!(ids.clone().filter(|id| handles(id)).count(), 7);
        assert_eq!(ids.filter(|id| is_in_menus(id)).count(), 6);
        assert!(!handles(RUN));
    }
}
