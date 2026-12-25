//! The text of a cell is an open text like any other. It has an address and a
//! version, and languages work in it the same way. A notebook stands for the
//! text with the cursor, and for a moment for another one while that changes.
use super::*;
use crate::host::notebook::Address;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The indentation that the host assumes for a cell.
pub(super) const USUAL: document::indentation::Indent = document::indentation::Indent {
    tab_size: 4,
    insert_spaces: true,
    indent_size: None,
};

/// What cells have from their notebook.
#[derive(Clone, Default)]
pub(super) struct Home {
    pub id: String,
    pub title: String,
    pub path: Option<PathBuf>,
    pub address: Option<Address>,
    pub budget: preview::Budget,
    /// Whether nobody can change the cells, because they ran.
    pub ran: bool,
    /// Editors from before the notebook was closed.
    pub kept: Rc<RefCell<HashMap<u64, kept_undo::Reused>>>,
}

impl Home {
    /// The address of a cell, such as `vscode-notebook-cell:/a.ipynb#W2sZmlsZQ%3D%3D`.
    /// The handle has base seven, and the letter in front tells its length,
    /// which lets addresses sort in the order of the handles.
    pub fn key(&self, handle: u64) -> Option<PathBuf> {
        let Address { before, after } = self.address.as_ref()?;
        let mut digits = Vec::new();
        let mut rest = handle;
        while rest > 0 || digits.is_empty() {
            digits.push(char::from(b'0' + (rest % 7) as u8));
            rest /= 7;
        }
        let pad = b"WXYZabcdef".get(digits.len() - 1).unwrap_or(&b'z');
        let digits: String = digits.into_iter().rev().collect();
        Some(format!("{before}{}{digits}{after}", char::from(*pad)).into())
    }
}

/// Which cell a notebook stood for before another one took its turn.
pub(in crate::workbench) struct Turn {
    book: String,
    before: Option<u64>,
}

impl Notebook {
    /// The text that has the cursor, or that takes its turn.
    pub(in crate::workbench) fn text(&self) -> Option<&Document> {
        self.face(self.current()?).map(|cell| &cell.doc)
    }

    pub(in crate::workbench) fn text_mut(&mut self) -> Option<&mut Document> {
        self.face_mut(self.current()?).map(|cell| &mut cell.doc)
    }

    fn current(&self) -> Option<usize> {
        match self.turn {
            Some(handle) => self.faces().position(|cell| cell.handle == handle),
            None => self.entered(),
        }
    }

    /// The cell whose text the user works in.
    fn entered(&self) -> Option<usize> {
        if self.asks() {
            return Some(self.cells.len());
        }
        let index = self.selection.focus;
        let shows = (self.cells.get(index)).is_some_and(|cell| cell.shows_text());
        (self.in_text && shows).then_some(index)
    }

    /// The cell whose text the user works in. The box below them is none.
    pub(in crate::workbench) fn entered_cell(&self) -> Option<u64> {
        self.cell_handle(self.current()?)
    }

    /// The text of a cell, whether or not anybody works in it.
    pub(in crate::workbench) fn text_in_cell(&self, handle: u64) -> Option<&Document> {
        let cell = self.cells.iter().find(|cell| cell.handle == handle);
        cell.map(|cell| &cell.doc)
    }

    /// Whether the page has the text of this cell. It can be in a folded
    /// section, or show something else.
    pub(in crate::workbench) fn has_text_of(&self, handle: u64) -> bool {
        let index = self.cells.iter().position(|cell| cell.handle == handle);
        index.is_some_and(|ix| self.cells[ix].shows_text() && !self.hidden().contains(&ix))
    }

    /// The key of the text that the user works in.
    pub(in crate::workbench) fn entered_key(&self) -> Option<&Path> {
        self.face(self.entered()?)?.doc.key()
    }

    /// The key of the text that extensions know as the active one. A chosen
    /// cell is enough for that, the keyboard doesn't have to be in it.
    pub(in crate::workbench) fn active_key(&self) -> Option<&Path> {
        self.active_text()?.key()
    }

    fn active_text(&self) -> Option<&Document> {
        let cell = self.chosen()?;
        (!cell.markup || cell.look.editing).then_some(&cell.doc)
    }

    /// The key of the text of the selected cell.
    pub(in crate::workbench) fn focused_key(&self) -> Option<&Path> {
        self.chosen()?.doc.key()
    }

    /// Whether it is another cell's turn than that of the user.
    pub(in crate::workbench) fn is_elsewhere(&self) -> bool {
        self.turn.is_some() && self.current() != self.entered()
    }

    pub(in crate::workbench) fn texts(&self) -> impl Iterator<Item = &Document> {
        self.faces().map(|cell| &cell.doc)
    }

    /// The texts that are on the page.
    pub(in crate::workbench) fn shown_texts(&self) -> impl Iterator<Item = &Document> {
        let hidden = self.hidden();
        let cells = self.faces().enumerate();
        cells
            .filter(move |(index, cell)| {
                let seen = self.viewport.as_ref();
                let in_box = *index == self.cells.len();
                cell.shows_text()
                    && !hidden.contains(index)
                    && (in_box || seen.is_none_or(|range| range.contains(index)))
            })
            .map(|(_, cell)| &cell.doc)
    }

    /// Put the cursor into the text with this key.
    pub(in crate::workbench) fn enter_key(&mut self, key: &Path) {
        let found = self.faces().position(|cell| cell.doc.key() == Some(key));
        let Some(index) = found else { return };
        self.ask(index == self.cells.len());
        if self.asks() {
            return;
        }
        self.selection = Selection::single(index, self.cells.len());
        self.unfold_to(index);
        let cell = &mut self.cells[index];
        cell.look.editing = cell.markup;
        cell.look.input = false;
        let handle = cell.handle;
        self.show_text(handle, None);
    }

    /// An extension gave the text in turn another language.
    pub(in crate::workbench) fn set_language(&mut self, language: &str) {
        if let Some(index) = self.current()
            && let Some(cell) = self.face_mut(index)
        {
            cell.language = language.to_owned();
        }
    }

    /// The editor has another text now. Tells the host about it.
    pub(in crate::workbench) fn text_event(&mut self) -> Option<Value> {
        let index = self.current()?;
        let in_box = index == self.cells.len();
        let id = self.id.clone();
        let cell = self.face_mut(index)?;
        cell.doc.version += 1;
        cell.set_text(cell.doc.text.clone());
        let event = cell.text_event(&id);
        if in_box {
            self.asked();
        } else {
            self.changed();
        }
        Some(event)
    }

    /// Settings may have changed.
    pub(in crate::workbench) fn configure_cells(
        &mut self,
        settings: &settings::Settings,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        let path = self.path.clone();
        let place = settings::cells::place(path.as_deref());
        for cell in self.faces_mut() {
            cell.doc.place = Some(place.clone());
            let indent = settings.cell_indentation(path.as_deref(), &cell.language);
            cell.doc.configure_indent(indent, host, cx);
        }
    }

    /// What the host does not know yet about the indentation of cells.
    pub(super) fn indent_events(&mut self) -> Vec<Value> {
        let cells = self.faces_mut();
        let news = cells.filter(|cell| cell.told_indent != cell.doc.indent);
        let tell = |cell: &mut Cell| {
            let doc = &cell.doc;
            cell.told_indent = doc.indent;
            json!({"type":"editorOptions", "path":doc.key(), "version":doc.version,
                "indentation":doc.indent})
        };
        news.map(tell).collect()
    }

    pub(super) fn home(&self) -> Home {
        Home {
            id: self.id.clone(),
            title: self.title.clone(),
            path: self.path.clone(),
            address: self.address.clone(),
            budget: self.budget.clone(),
            ran: self.is_interactive(),
            kept: Default::default(),
        }
    }
}

impl Cell {
    pub(super) fn text_event(&self, book: &str) -> Value {
        json!({"type":"notebook", "op":"text", "id":book, "handle":self.handle,
               "text":self.sent.as_ref(), "version":self.doc.version})
    }
}

impl Workbench {
    /// Let notebooks stand for the text that `is` finds until the turn ends.
    fn start_turn(&mut self, is: impl Fn(&Document) -> bool) -> Option<Turn> {
        let mut books = self.tabs.iter_mut().filter_map(|tab| match tab {
            Tab::Notebook(book) => Some(book),
            _ => None,
        });
        books.find_map(|book| {
            let cell = book.faces().find(|cell| is(&cell.doc))?;
            let handle = cell.handle;
            Some(Turn {
                book: book.id.clone(),
                before: book.turn.replace(handle),
            })
        })
    }

    fn end_turn(&mut self, turn: Option<Turn>) {
        if let Some(turn) = turn
            && let Some(ix) = self.notebook_by_id(&turn.book)
            && let Tab::Notebook(book) = &mut self.tabs[ix]
        {
            book.turn = turn.before;
        }
    }

    /// Work with the text of an editor, which can be that of a cell.
    pub(in crate::workbench) fn in_text_of<R>(
        &mut self,
        editor: &Entity<EditorState>,
        run: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let turn = self.start_turn(|doc| doc.editor == *editor);
        let result = run(self);
        self.end_turn(turn);
        result
    }

    /// Work with the text that has this key, which can be that of a cell.
    pub(in crate::workbench) fn in_text_at<R>(
        &mut self,
        key: &Path,
        run: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let turn = self.start_turn(|doc| doc.key() == Some(key));
        let result = run(self);
        self.end_turn(turn);
        result
    }

    /// A click in the text of a cell, which can be on a link or a name.
    pub(super) fn cell_mouse_down(
        &mut self,
        editor: &Entity<EditorState>,
        event: &gpui::MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_on_peek(event.position) {
            // This is about another text.
            return self.enter_twin(editor.entity_id(), cx);
        }
        self.selection_input.mouse(editor.entity_id());
        let enters = matches!(
            event.button,
            gpui::MouseButton::Left | gpui::MouseButton::Right
        );
        if enters {
            self.enter_twin(editor.entity_id(), cx);
        }
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(cell) = book.faces().find(|cell| cell.editor == *editor) else {
            return;
        };
        if enters {
            // The click is about this text, also if the cursor comes later.
            let (id, handle) = (book.id.clone(), cell.handle);
            self.enter_cell(&id, handle, cx);
        }
        self.editor_mouse_down(event, w, cx);
    }

    /// The host has to know which cell has the cursor before it hears more
    /// about it.
    pub(in crate::workbench) fn tell_cell(&mut self) {
        let ix = self.active;
        let Some(Tab::Notebook(_)) = self.tabs.get(ix) else {
            return;
        };
        self.sync_tabs();
        if self.tabs[ix].text().is_some() {
            self.send_indentation(ix);
            self.send_selection(ix);
        } else if let Some(doc) = self.tabs[ix].book().and_then(Notebook::active_text) {
            let mut event = doc.selection_event(self.selection_input.source(&doc.editor));
            event["tabId"] = Value::Null;
            self.send(event);
        }
    }

    /// The same after another cell was chosen, wherever that came from.
    pub(in crate::workbench) fn tell_chosen_cell(&mut self) {
        let (Some(Tab::Notebook(book)), Some(last)) = (self.tabs.get(self.active), &self.last_tabs)
        else {
            return;
        };
        let front = self.groups.public(self.front_index());
        let told = last["tabs"][front]["cell"].as_str();
        if told != book.active_key().and_then(Path::to_str) {
            self.tell_cell();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_cells_are_those_of_vs_code() {
        let mut home = Home::default();
        assert_eq!(home.key(1), None);
        home.address = Some(Address {
            before: "vscode-notebook-cell:/a.ipynb#".into(),
            after: "sZmlsZQ%3D%3D".into(),
        });
        for (handle, part) in [
            (0, "W0"),
            (6, "W6"),
            (7, "X10"),
            (48, "X66"),
            (49, "Y100"),
            (7u64.pow(10), "z10000000000"),
        ] {
            let key = format!("vscode-notebook-cell:/a.ipynb#{part}sZmlsZQ%3D%3D");
            assert_eq!(home.key(handle), Some(key.into()), "{handle}");
        }
    }
}
