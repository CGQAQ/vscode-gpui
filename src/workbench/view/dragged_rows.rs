//! Rows of Search, Problems and Source Control and the parts of the
//! breadcrumbs stand for a file, or for a place in one, when they are dragged.
use super::file_drop::{self, Place};
use super::*;
use crate::workbench::{
    crumbs::{Pane, Part},
    problems::Row,
    search::results::Item,
    source_control::changes::Key,
};

fn pos(line: usize, character: usize) -> Pos {
    Pos { line, character }
}

impl Workbench {
    /// All chosen rows go with a chosen one. Folders bring nothing.
    pub(super) fn drag_found(
        &self,
        line: Stateful<Div>,
        ix: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let row = self.found.results.rows().get(ix);
        if row.is_none_or(|row| matches!(row.item, Item::Folder { .. })) {
            return line;
        }
        file_drop::listed(line, cx, move |app| {
            let matches = &app.search.matches;
            let results = &app.found.results;
            let chosen = |ix: usize| {
                let key = results.rows().get(ix).and_then(|row| row.key(matches));
                key.is_some_and(|key| results.is_chosen(&key))
            };
            let rows = match chosen(ix) {
                true => (0..results.rows().len()).filter(|&ix| chosen(ix)).collect(),
                false => vec![ix],
            };
            let rows = rows.into_iter().filter_map(|ix| results.rows().get(ix));
            rows.filter_map(|row| {
                let hit = matches.get(row.hits.start)?;
                match row.item {
                    Item::Folder { .. } => None,
                    Item::File => Some((hit.path.clone(), None)),
                    // The lines of a cell are not those of the file.
                    Item::Hit if hit.cell.is_some() => Some((hit.path.clone(), None)),
                    Item::Hit => Some((hit.path.clone(), Some((hit.start, hit.end)))),
                }
            })
            .collect()
        })
    }

    pub(super) fn drag_problem(
        &self,
        line: Stateful<Div>,
        ix: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        file_drop::listed(line, cx, move |app| {
            let tree = &app.problem_view.tree;
            let rows = match tree.is_chosen(ix) {
                true => tree.choice().collect(),
                false => vec![ix],
            };
            let rows = rows.into_iter().filter_map(|ix| tree.rows.get(ix));
            rows.filter_map(|row| app.problem_place(row)).collect()
        })
    }

    fn problem_place(&self, row: &Row) -> Option<Place> {
        let (path, part) = match *row {
            Row::File { first, .. } => (&self.problems.get(first)?.path, None),
            Row::Marker { index, .. } | Row::Line { index, .. } => {
                let at = self.problems.get(index)?;
                let start = pos(at.line, at.character);
                let part = (start, pos(at.end_line, at.end_character));
                (&at.path, Some(part))
            }
            Row::Related { index, place, .. } => {
                let at = self.problems.get(index)?.related.get(place)?;
                let start = pos(at.line, at.character);
                let part = (start, pos(at.end_line, at.end_character));
                (&at.path, Some(part))
            }
        };
        // A place in a cell says nothing about the file of the notebook.
        let file = self.text_file(path);
        Some((file.to_owned(), part.filter(|_| file == path)))
    }

    /// Only files, as in VS Code.
    pub(super) fn drag_change(
        &self,
        line: Stateful<Div>,
        key: &Key,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Key::File(_, path) = key else {
            return line;
        };
        let path = path.clone();
        file_drop::listed(line, cx, move |_| vec![(path.clone(), None)])
    }

    pub(super) fn drag_crumb(
        &self,
        crumb: Stateful<Div>,
        pane: &Pane,
        part: &Part,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let path = match part {
            Part::Folder { path, .. } | Part::File(path) => path.clone(),
            Part::Symbol(item) => {
                let symbol = &pane.tree.item(*item).symbol;
                if symbol.is_provider() || !pane.path().is_absolute() {
                    return crumb;
                }
                return file_drop::symbol(crumb, pane.path(), &symbol.name, symbol.extent(), cx);
            }
            Part::Symbols => return crumb,
        };
        if !path.is_absolute() {
            return crumb;
        }
        file_drop::listed(crumb, cx, move |_| vec![(path.clone(), None)])
    }
}
