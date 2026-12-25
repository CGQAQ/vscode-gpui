//! Changes to the text of cells that extensions, formatters and a save make,
//! and the commands that ask for them.
use super::*;
use crate::host::notebook::Texts;
use document::{Ranges, Tracked};
use saving::tidy::{self, Step};
use std::ops::Range;

pub(super) const FORMAT: &str = "notebook.format";
pub(super) const FORMAT_CELL: &str = "notebook.formatCell";
pub(super) const COMMENT: &str = "notebook.commentSelectedCells";
pub(in crate::workbench) const INDENTATION: &str = "notebook.selectIndentation";
/// What the list of [`INDENTATION`] offers. As in VS Code, the command palette
/// leaves these out.
const INDENTING: &str = "notebook.action.";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, FORMAT | FORMAT_CELL | COMMENT | INDENTATION) || is_listed_elsewhere(id)
}

pub(super) fn is_listed_elsewhere(id: &str) -> bool {
    id.starts_with(INDENTING) && (id.contains("ndent") || id.ends_with("TabDisplaySize"))
}

fn clipped(ranges: Ranges, end: usize) -> Ranges {
    let clip = |(range, reversed): (Range<usize>, bool)| {
        (range.start.min(end)..range.end.min(end), reversed)
    };
    ranges.into_iter().map(clip).collect()
}

/// A cell with its next text and what changes in it.
pub(super) type Change = (u64, String, Tracked);

impl Notebook {
    /// Whether these cells still have the text that a change was made for.
    fn takes(&self, revision: u64, mut handles: impl Iterator<Item = u64>, cx: &App) -> bool {
        self.revision == revision
            && !self.disconnected
            && handles.all(|handle| {
                let cell = self.cells.iter().find(|cell| cell.handle == handle);
                cell.is_some_and(|cell| {
                    let editor = cell.editor.read(cx);
                    !editor.is_composing() && editor.value() == cell.sent
                })
            })
    }
}

impl Workbench {
    /// Give cells the texts of an extension. Either all notebooks change or
    /// none.
    pub(in crate::workbench) fn write_cells(
        &mut self,
        edits: Vec<Texts>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let fits = edits.iter().all(|edit| {
            let book = (self.notebook_by_id(&edit.id)).and_then(|ix| self.notebook_at(ix));
            let handles = edit.cells.iter().map(|cell| cell.handle);
            book.is_some_and(|book| book.takes(edit.revision, handles, cx))
        });
        if !fits {
            return false;
        }
        for Texts { id, cells, .. } in edits {
            let Some(ix) = self.notebook_by_id(&id) else {
                continue;
            };
            let Some(book) = self.notebook_at(ix) else {
                continue;
            };
            let old = |handle| book.cells.iter().find(|cell| cell.handle == handle);
            let changes = cells.into_iter().filter_map(|cell| {
                let old = &old(cell.handle)?.sent;
                let edits = Tracked::from_spans(old, &cell.text, &cell.spans)
                    .unwrap_or_else(|| Tracked::between(old, &cell.text));
                Some((cell.handle, cell.text, edits))
            });
            let changes = changes.collect();
            self.rewrite_cells(ix, changes, false, w, cx);
        }
        true
    }

    /// Make changes to several cells of a notebook one step to undo, such as
    /// a new name for a symbol. All other changes come back. With a `link`,
    /// the change goes on in other files.
    pub(in crate::workbench) fn join_cell_changes<T>(
        &mut self,
        changes: Vec<(crate::host::Change, T)>,
        link: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(crate::host::Change, T)> {
        let place = |app: &Self, change: &crate::host::Change| {
            let ix = app.key_index(&change.path)?;
            let mut cells = app.notebook_at(ix)?.cells.iter();
            let cell = cells.find(|cell| cell.doc.key() == Some(&change.path))?;
            let moves = |selection: &crate::host::EditSelection| selection.after.is_some();
            let follows = !change.selection.as_ref().is_some_and(moves);
            (change.tabstops.is_empty() && follows).then_some((ix, cell.handle))
        };
        let places = changes.iter().map(|(change, _)| place(self, change));
        let places: Vec<_> = places.collect();
        let count = |ix| places.iter().flatten().filter(|at| at.0 == ix).count();
        let mut books: BTreeMap<usize, Vec<Change>> = BTreeMap::new();
        let mut rest = vec![];
        for ((change, other), at) in changes.into_iter().zip(&places) {
            let several = at.filter(|at| link != 0 || count(at.0) > 1);
            let cell = several.and_then(|(ix, handle)| {
                let mut cells = self.notebook_at(ix)?.cells.iter();
                Some((ix, cells.find(|cell| cell.handle == handle)?))
            });
            let Some((ix, cell)) = cell else {
                rest.push((change, other));
                continue;
            };
            let text = change.text.replace("\r\n", "\n");
            let edits = Tracked::from_spans(&cell.sent, &text, &change.spans)
                .unwrap_or_else(|| Tracked::between(&cell.sent, &text));
            let own = books.entry(ix).or_default();
            own.push((cell.handle, text, edits));
        }
        for (ix, changes) in books {
            self.rewrite_cells(ix, changes, false, w, cx);
            if let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) {
                book.link_step(link);
            }
        }
        rest
    }

    fn notebook_at(&self, ix: usize) -> Option<&Notebook> {
        match self.tabs.get(ix) {
            Some(Tab::Notebook(book)) => Some(book),
            _ => None,
        }
    }

    /// Change the text of cells as one step to undo. Cursors stay at their
    /// text, or with `fixed` at their offsets, and the keyboard where it is.
    pub(super) fn rewrite_cells(
        &mut self,
        ix: usize,
        changes: Vec<Change>,
        fixed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.notebook_at(ix).filter(|_| !changes.is_empty()) else {
            return;
        };
        let (mut texts, mut carets) = (Vec::new(), Vec::new());
        let mut had_keys = false;
        for (handle, text, edits) in changes {
            let Some(cell) = book.cells.iter().find(|cell| cell.handle == handle) else {
                continue;
            };
            let editor = cell.editor.read(cx);
            had_keys |= editor.focus_handle(cx).is_focused(w);
            let caret = editor.selections();
            carets.push((
                handle,
                if fixed {
                    clipped(caret, text.len())
                } else {
                    edits.follow(&caret)
                },
            ));
            texts.push((handle, text));
        }
        let (entries, selection) = (book.entries(), book.selection.clone());
        self.arrange_in(ix, entries, texts, |_| selection, w, cx);
        let Some(book) = self.notebook_at(ix) else {
            return;
        };
        for (handle, caret) in carets {
            if let Some(cell) = book.cells.iter().find(|cell| cell.handle == handle) {
                (cell.editor).update(cx, |state, cx| state.set_selections(caret, cx));
            }
        }
        if had_keys {
            book.focus(&self.focus, w, cx);
        }
        self.sync_tabs();
        self.title(w);
    }

    /// Remove what the settings do not want in saved cells. Only code counts.
    /// While the user may still be typing, the lines with a cursor stay.
    pub(in crate::workbench) fn tidy_cells(
        &mut self,
        id: &str,
        revision: u64,
        step: Step,
        typing: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.notebook_by_id(id) else {
            return false;
        };
        let Some(book) = self.notebook_at(ix) else {
            return false;
        };
        let code = || book.cells.iter().filter(|cell| !cell.markup);
        if !book.takes(revision, code().map(|cell| cell.handle), cx) {
            return false;
        }
        let path = book.path.as_deref();
        let chosen = book.chosen().filter(|_| typing).map(|cell| cell.handle);
        let changes = code().filter_map(|cell| {
            let selections = match chosen == Some(cell.handle) {
                true => cell.editor.read(cx).selections(),
                false => Default::default(),
            };
            let carets: Vec<_> = (selections.iter())
                .map(|(range, reversed)| if *reversed { range.start } else { range.end })
                .collect();
            let (language, text) = (&cell.language, &cell.sent);
            let next = tidy::cell(&self.settings, path, language, text, step, &carets)?;
            let edits = Tracked::between(&cell.sent, &next);
            Some((cell.handle, next, edits))
        });
        let changes = changes.collect();
        // The cursor does not go into a line that was added.
        self.rewrite_cells(ix, changes, step == Step::Ending, w, cx);
        true
    }

    pub(super) fn text_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(book) = self.notebook_at(ix) else {
            return self.message("info", "Open a notebook first.", cx);
        };
        if book.disconnected {
            return self.message("error", "The notebook extension host has stopped.", cx);
        }
        let mut event = json!({"type":"notebook", "id":book.id, "op":"format"});
        match id {
            FORMAT => {}
            FORMAT_CELL => {
                let key = book.focused_key();
                event = json!({"type":"format", "path":key, "part":false, "choose":false});
            }
            COMMENT => return self.comment_cells(w, cx),
            INDENTATION => event["op"] = json!("indent"),
            _ => {
                event["op"] = json!("indent");
                event["command"] = json!(id.trim_start_matches(INDENTING));
            }
        }
        self.send(event);
    }

    /// Put the text of the selected cells into comments, or take it out.
    fn comment_cells(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(book) = self.notebook_at(ix) else {
            return;
        };
        let cells = book.selection.indices().into_iter();
        let changes = cells.filter_map(|index| {
            let cell = &book.cells[index];
            let old: &str = &cell.sent;
            let whole = |range: Range<usize>| vec![(range, false)];
            let step = cell.doc.indent.step();
            let about = (cell.language.as_str(), book.path.as_deref(), step);
            let (next, _) = line_commands::toggle_comment(self, about, old, &whole(0..old.len()))?;
            let edits = Tracked::between(old, &next);
            (next != old).then_some((cell.handle, next, edits))
        });
        let changes = changes.collect();
        self.rewrite_cells(ix, changes, false, w, cx);
    }

    /// The indentation of the selected cell, for the status bar.
    pub(in crate::workbench) fn cell_indentation(&self) -> Option<String> {
        let book = self.notebook_at(self.active)?;
        let indent = book.cells.get(book.selection.focus)?.doc.indent;
        Some(match indent.insert_spaces {
            true => format!("Spaces: {}", indent.step()),
            false => format!("Tab Size: {}", indent.step()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_for_the_text_of_cells_are_known() {
        let ids = COMMANDS.iter().map(|row| row.0);
        let ids: Vec<_> = ids.filter(|id| handles(id)).collect();
        assert_eq!(ids.len(), 9);
        assert!(!handles("notebook.cell.execute") && !handles("notebook.formatOnSave"));
        assert!(is_listed_elsewhere("notebook.action.changeTabDisplaySize"));
        assert!(!is_listed_elsewhere(INDENTATION) && !is_listed_elsewhere(FORMAT));
    }
}
