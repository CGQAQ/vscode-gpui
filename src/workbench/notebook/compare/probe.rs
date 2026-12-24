//! What workflows read from a comparison of notebooks.
use super::*;
use gpui::{Bounds, IntoElement, Pixels, Styled, canvas};

thread_local! {
    static MARKS: RefCell<BTreeMap<String, Bounds<Pixels>>> = RefCell::default();
}

fn name(what: &str, at: Option<&Row>) -> String {
    match at {
        None => format!("{what} bar"),
        Some(Row::Metadata) => format!("{what} notebook"),
        Some(Row::Hidden(run)) => format!("{what} hidden {}", run.start),
        Some(Row::Cell(index)) => format!("{what} {index}"),
    }
}

/// Remember where a button or a heading is.
pub(super) fn mark(what: &str, at: Option<&Row>) -> impl IntoElement + use<> {
    let name = name(what, at);
    let place = move |at, _: &mut Window, _: &mut App| {
        MARKS.with_borrow_mut(|marks| _ = marks.insert(name, at));
    };
    canvas(place, |_, _, _, _| {}).absolute().inset_0()
}

impl Workbench {
    pub(in crate::workbench) fn forget_compared_marks(&self) {
        MARKS.with_borrow_mut(BTreeMap::clear);
    }

    pub(in crate::workbench) fn compared_mark(&self, name: &str) -> Option<Bounds<Pixels>> {
        MARKS.with_borrow(|marks| marks.get(name).copied())
    }

    /// The first row on the screen.
    pub(in crate::workbench) fn compared_top(&self) -> usize {
        let cells = self.active_comparison().unwrap().cells.as_ref().unwrap();
        cells.list.state.logical_scroll_top().item_ix
    }

    /// The colored parts of a line in the metadata of the new notebook.
    pub(in crate::workbench) fn compared_colors(&self, line: usize, cx: &App) -> Vec<gpui::Hsla> {
        let diff = self.active_comparison().unwrap();
        let shown = diff.cells.as_ref().unwrap().shown.as_ref().unwrap();
        let texts = &shown.metadata;
        let colors = texts.diff.colors_in(1, &texts.code[1], line, cx);
        colors.into_iter().map(|(_, color)| color).collect()
    }

    /// The rows of the active comparison. Capital letters are open sections,
    /// and an exclamation mark follows what changed.
    pub(in crate::workbench) fn compared_sketch(&self) -> Vec<String> {
        let cells = self
            .active_comparison()
            .and_then(|diff| diff.cells.as_ref());
        let Some((cells, shown)) = cells.and_then(|cells| Some((cells, cells.shown.as_ref()?)))
        else {
            return vec![];
        };
        let rows = cells.list.rows.borrow();
        let rows = rows.iter().map(|row| {
            let text = match row {
                Row::Metadata => format!("notebook {}", shown.metadata.changed),
                Row::Hidden(run) => format!("hidden {}", run.len()),
                Row::Cell(index) => {
                    let pair = &shown.pairs[*index];
                    let sections = [
                        (Section::Input, 'i'),
                        (Section::Metadata, 'm'),
                        (
                            Section::Outputs,
                            if pair.outputs_as_text() { 't' } else { 'o' },
                        ),
                    ];
                    let mut line = format!("{:?} ", pair.kind);
                    for (section, letter) in sections {
                        let Some(texts) = pair.texts(section) else {
                            continue;
                        };
                        line.push(match pair.is_open(section) {
                            true => letter.to_ascii_uppercase(),
                            false => letter,
                        });
                        line.push_str(if texts.changed { "!" } else { "" });
                    }
                    let (before, after) = pair.input.diff.both_texts();
                    let text = if after.is_empty() { before } else { after };
                    line + " " + text.lines().next().unwrap_or_default()
                }
            };
            let is_current = cells.current.as_ref() == Some(row);
            format!("{}{text}", if is_current { "> " } else { "" })
        });
        rows.collect()
    }
}
