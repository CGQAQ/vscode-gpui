//! Cells for the examples from VS Code, as if a notebook had just opened with
//! them, and what the page tells about them afterwards.
use super::*;
use arrange::{Draft, Entry, History, Origin};
use std::ops::Range;

/// The selected cells without the order in which someone chose them.
fn merged(focus: usize, ranges: &[Range<usize>]) -> Value {
    let mut ranges: Vec<_> = ranges.iter().filter(|range| !range.is_empty()).collect();
    ranges.sort_by_key(|range| range.start);
    let mut found = Vec::<[usize; 2]>::new();
    for range in ranges {
        match found.last_mut() {
            Some(last) if last[1] >= range.start => last[1] = last[1].max(range.end),
            _ => found.push([range.start, range.end]),
        }
    }
    let ranges = found.into_iter().map(|range| json!(range));
    std::iter::once(json!(focus)).chain(ranges).collect()
}

/// The focus and the selected ranges, as the examples have them.
fn places(at: &Value) -> (usize, Vec<Range<usize>>) {
    let number = |value: &Value| value.as_u64().unwrap() as usize;
    let at = at.as_array().unwrap();
    let ranges = at[1..].iter();
    let ranges = ranges.map(|range| number(&range[0])..number(&range[1]));
    (number(&at[0]), ranges.collect())
}

/// The state of an example in the form that [`Notebook::staged`] has.
pub(in crate::workbench) fn expected(state: &Value) -> Value {
    let mut state = state.clone();
    let (focus, ranges) = places(&state["at"]);
    state["at"] = merged(focus, &ranges);
    state
}

impl Notebook {
    pub(in crate::workbench) fn staged(&self) -> Value {
        let cells = self.cells.iter();
        let cells: Vec<_> = cells
            .map(|cell| [cell.language.as_str(), cell.sent.as_ref()])
            .collect();
        let editing = self.cells.iter().enumerate();
        let editing = editing.filter(|(_, cell)| cell.markup && cell.look.editing);
        let editing: Vec<_> = editing.map(|(index, _)| index).collect();
        json!({
            "cells": cells,
            "at": merged(self.selection.focus, &self.selection.ranges),
            "hidden": self.hidden(),
            "editing": editing,
            "typing": self.in_text,
        })
    }
}

impl Workbench {
    pub(in crate::workbench) fn stage_cells(
        &mut self,
        case: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drafts = case["cells"].as_array().unwrap().iter().map(|cell| {
            let [language, text] = [&cell[0], &cell[1]].map(|part| part.as_str().unwrap());
            Entry::New(Draft {
                markup: language == "markdown",
                language: language.into(),
                text: text.into(),
                origin: Origin::Nothing,
            })
        });
        let drafts = drafts.collect();
        self.arrange(drafts, vec![], |len| Selection::single(0, len), w, cx);
        let (focus, ranges) = places(&case["at"]);
        let keys = self.focus.clone();
        let book = self.book().unwrap();
        book.find = None;
        book.history = History::default();
        book.retired.clear();
        book.in_text = false;
        book.folded.clear();
        for index in case["fold"].as_array().into_iter().flatten() {
            book.fold(index.as_u64().unwrap() as usize, true);
        }
        if let Some(typing) = case["typing"].as_array() {
            let cell = &mut book.cells[focus];
            cell.look.editing = cell.markup;
            book.in_text = true;
            cell.editor.update(cx, |state, cx| {
                let places = typing.iter().map(|place| {
                    let [line, character] = [0, 1].map(|ix| place[ix].as_u64().unwrap() as usize);
                    let at = crate::document::Pos { line, character }.byte(state.text());
                    (at..at, false)
                });
                let places = places.collect();
                state.set_selections(places, cx);
            });
        }
        let len = book.cells.len();
        book.selection = Selection::new(ranges, Some(focus), len);
        // VS Code shows every cell that someone selects.
        book.show_selected(&[]);
        book.focus(&keys, w, cx);
        self.copied_cells = Default::default();
    }

    pub(in crate::workbench) fn staged_action(
        &mut self,
        id: &str,
        on: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cell_action(id, on, w, cx);
    }
}
