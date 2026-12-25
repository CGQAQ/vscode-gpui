//! Column (box) selection from the keyboard. It follows display rows and
//! visible columns, so tabs, wide characters and wrapped lines keep a box.
use super::*;
use gpui::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Step {
    Left,
    Right,
    Up(bool),
    Down(bool),
    /// Only makes a box from a selection.
    Stay,
    /// Makes one selection between the corners.
    Join,
    /// Goes to a place, from another one or from where the box began.
    Place {
        at: Pos,
        column: usize,
        extends: bool,
    },
}

impl Step {
    pub(in crate::workbench) fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "cursorColumnSelectLeft" => Self::Left,
            "cursorColumnSelectRight" => Self::Right,
            "cursorColumnSelectUp" => Self::Up(false),
            "cursorColumnSelectPageUp" => Self::Up(true),
            "cursorColumnSelectDown" => Self::Down(false),
            "cursorColumnSelectPageDown" => Self::Down(true),
            _ => return None,
        })
    }
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    Step::parse(id).is_some()
}

/// Corners as (display row, visible column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Corners {
    from: (usize, usize),
    to: (usize, usize),
}

pub(in crate::workbench) struct Memory {
    version: u64,
    selections: Vec<Selection>,
    corners: Corners,
}

/// One caret or selection per row, or a caret at the end of every row when
/// all of them are too short to reach the box.
pub(in crate::workbench) fn select(
    rows: &[&str],
    from: usize,
    to: usize,
    tab: usize,
) -> Vec<Option<(usize, usize)>> {
    let result = rows
        .iter()
        .map(|text| {
            let (start, first) = columns::offset(text, from, tab);
            let (end, last) = columns::offset(text, to, tab);
            let outside = (from < to && (first > to || last < from))
                || (from > to && (last > from || first < to));
            (!outside).then_some((start, end))
        })
        .collect::<Vec<_>>();
    if result.iter().any(Option::is_some) {
        return result;
    }
    rows.iter().map(|t| Some((t.len(), t.len()))).collect()
}

/// One selection for each row that the box reaches.
fn box_of(rows: &Rows, text: &str, corners: Corners, tab_size: usize) -> Vec<Selection> {
    let mut lines = vec![corners.from.0];
    while let Some(&row) = lines.last()
        && row != corners.to.0
        && lines.len() <= 10_000
        && let Some(next) = rows.step(row, corners.to.0 > row)
    {
        lines.push(next);
    }
    let spans = lines
        .iter()
        .map(|&row| rows.fragment(row))
        .collect::<Vec<_>>();
    let texts = spans.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>();
    select(&texts, corners.from.1, corners.to.1, tab_size)
        .into_iter()
        .zip(&spans)
        .filter_map(|(found, span)| {
            let (a, b) = found?;
            let (a, b) = (span.start + a, span.start + b);
            Some((a.min(b)..a.max(b), a > b))
        })
        .collect()
}

/// The corners of selections that the mouse made as a box.
fn corners_of(
    selections: &[Selection],
    corner: impl Fn(usize, bool) -> (usize, usize),
) -> Option<Corners> {
    let ends = |(range, reversed): &Selection| {
        let (start, end) = (corner(range.start, false), corner(range.end, true));
        if *reversed {
            (end, start)
        } else {
            (start, end)
        }
    };
    let (first, others) = selections.split_first()?;
    let is_above = first.0.start < others.first()?.0.start;
    let far = if is_above {
        others.last()
    } else {
        others.first()
    }?;
    let (from, _) = ends(first);
    // Short rows end before the edge of the box.
    let columns = selections.iter().map(|item| ends(item).1.1);
    let edge = if first.1 {
        columns.min()
    } else {
        columns.max()
    }?;
    Some(Corners {
        from,
        to: (ends(far).1.0, edge),
    })
}

impl Workbench {
    pub(in crate::workbench) fn select_columns(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        Step::parse(id).is_some_and(|step| self.step_columns(step, window, cx))
    }

    /// Selects a box up to a visible column in the row of a place.
    pub(in crate::workbench) fn place_columns(
        &mut self,
        at: Pos,
        column: usize,
        extends: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let step = Step::Place {
            at,
            column,
            extends,
        };
        self.step_columns(step, w, cx)
    }

    /// Selects the same corners as a box, or as text between them.
    pub(in crate::workbench) fn convert_columns(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = if on { Step::Stay } else { Step::Join };
        self.step_columns(step, window, cx);
    }

    /// Whether the selections of an editor are columns, from keys or the mouse.
    pub(in crate::workbench) fn has_columns(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        let tab = self.tabs.iter().find(|tab| tab.editor() == Some(editor));
        let memory = tab.and_then(|tab| self.column_selections.get(&tab.tab_id()));
        memory.is_some_and(|memory| memory.selections == editor.read(cx).selections())
            || self.pointer.made_columns(editor, cx)
    }

    fn step_columns(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let (editor, text, version, tab_size) = match tab {
            Tab::Doc(doc) => (&doc.editor, &doc.text, doc.version, doc.indent.tab_size),
            Tab::Search(page) => {
                let doc = &page.doc;
                (&doc.editor, &doc.text, doc.version, doc.indent.tab_size)
            }
            Tab::Virtual(doc) => (
                &doc.editor,
                &doc.text,
                doc.version,
                self.settings.tab_size(None, &doc.language).tab_size,
            ),
            _ => return false,
        };
        let state = editor.read(cx);
        if state.is_composing() || state.text().len() != text.len() {
            return false;
        }
        let tab_id = tab.tab_id();
        let selections = state.selections();
        let rows = Rows::new(state, text, tab_size);
        let corner = |at, trailing| {
            let row = rows.row(at, trailing);
            let start = rows.fragment(row).start.min(at);
            (row, columns::visible(&text[start..at], tab_size))
        };
        let mut corners = self
            .column_selections
            .get(&tab_id)
            .filter(|m| m.version == version && m.selections == selections)
            .map_or_else(
                || {
                    let made = corners_of(&selections, corner).filter(|corners| {
                        let mut found = box_of(&rows, text, *corners, tab_size);
                        let mut old = selections.clone();
                        found.sort_unstable_by_key(|(range, _)| range.start);
                        old.sort_unstable_by_key(|(range, _)| range.start);
                        found == old
                    });
                    if let Some(corners) = made {
                        return corners;
                    }
                    let (range, reversed) = &selections[0];
                    let (start, end) = (corner(range.start, false), corner(range.end, true));
                    if *reversed {
                        Corners {
                            from: end,
                            to: start,
                        }
                    } else {
                        Corners {
                            from: start,
                            to: end,
                        }
                    }
                },
                |m| m.corners,
            );
        let page = page(state);
        match step {
            Step::Stay => {}
            Step::Join => {
                let place = |(row, column)| {
                    let row = rows.fragment(row);
                    row.start + columns::offset(&text[row], column, tab_size).0
                };
                let (from, to) = (place(corners.from), place(corners.to));
                let next = vec![(from.min(to)..from.max(to), from > to)];
                let editor = editor.clone();
                editor.update(cx, |state, cx| state.set_selections(next, cx));
                self.publish_command(false, window, cx);
                return true;
            }
            Step::Place {
                at,
                column,
                extends,
            } => {
                corners.to = (rows.row(at.byte(state.text()), false), column);
                if !extends {
                    corners.from = corners.to;
                }
            }
            Step::Left => corners.to.1 = corners.to.1.saturating_sub(1),
            Step::Right => {
                let (a, b) = (corners.from.0, corners.to.0);
                let widest = (a.min(b)..=a.max(b))
                    .map(|row| columns::visible(&text[rows.fragment(row)], tab_size))
                    .max()
                    .unwrap_or(0);
                if corners.to.1 < widest {
                    corners.to.1 += 1;
                }
            }
            Step::Up(paged) | Step::Down(paged) => {
                let down = matches!(step, Step::Down(_));
                for _ in 0..if paged { page } else { 1 } {
                    let Some(row) = rows.step(corners.to.0, down) else {
                        break;
                    };
                    corners.to.0 = row;
                }
            }
        }
        let next = box_of(&rows, text, corners, tab_size);
        // The far corner, where the box grows, is the part to keep in view.
        let reveal = next.last().map(|(range, reversed)| {
            let at = if *reversed { range.start } else { range.end };
            Pos::at(state.text(), at)
        });
        let editor = editor.clone();
        editor.update(cx, |state, cx| state.set_selections(next, cx));
        if let Some(at) = reveal {
            Self::reveal_editor(&editor, at, at, 0, cx);
        }
        let selections = editor.read(cx).selections();
        window.focus(&editor.focus_handle(cx), cx);
        self.publish_command(false, window, cx);
        self.column_selections.insert(
            tab_id,
            Memory {
                version,
                selections,
                corners,
            },
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_use_visible_columns_and_skip_short_rows() {
        let rows = ["abcdef", "\tx", "ab", "", "變數ab"];
        assert_eq!(
            select(&rows, 1, 5, 4),
            [Some((1, 5)), Some((0, 2)), Some((1, 2)), None, Some((0, 7))]
        );
        assert_eq!(select(&rows[..1], 5, 2, 4), [Some((5, 2))]);
        assert_eq!(select(&["ab", ""], 5, 9, 4), [Some((2, 2)), Some((0, 0))]);
        assert_eq!(select(&["ab", ""], 0, 0, 4), [Some((0, 0)), Some((0, 0))]);
        assert_eq!(
            Step::parse("cursorColumnSelectPageDown"),
            Some(Step::Down(true))
        );
        assert_eq!(Step::parse("cursorDown"), None);
    }
}
