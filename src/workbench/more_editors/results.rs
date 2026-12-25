//! The results in a Search Editor as one text, as VS Code has them. The window
//! shows a list, so this knows which rows the lines of the text have.
mod rows;
use super::*;
use crate::{
    workbench::{
        decorations::Drawn,
        diff::{self, colors::Colored},
        search_editor::{self, Part, Row, body},
    },
    workspace::search::{Match, SourceLine},
};
use gpui::{Div, Hsla, ScrollStrategy, div};
use rows::{Rows, Strip, Strips};

pub(super) struct Results {
    pub editor: Entity<EditorState>,
    pub version: u64,
    of: Stamp,
    lines: Vec<Line>,
    strips: Strips,
}

/// The search, its rows, and whether they are from a file.
type Stamp = (u64, usize, bool);

/// A line of the text. In some, the place in a file comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Line {
    row: Option<usize>,
    /// How long that is.
    before: usize,
}

fn stamp(page: &search_editor::Editor) -> Stamp {
    (page.search.generation, page.rows.len(), page.snapshot)
}

/// Where the lines are in the list. A line with several matches has the row of
/// the first one.
fn lines(parts: &[Part], rows: &[Row], matches: &[Match], sources: &[SourceLine]) -> Vec<Line> {
    let mut known = HashMap::new();
    let mut file = 0;
    for (row, kind) in rows.iter().enumerate() {
        let line = match *kind {
            Row::File { first, .. } => {
                file = first;
                None
            }
            Row::Hit(hit) => Some(matches[hit].start.line),
            Row::Context(source) => Some(sources[source].number),
            Row::Snapshot { .. } => continue,
        };
        known.entry((file, line)).or_insert(row);
    }
    let row = |file, line| known.get(&(file, line)).copied();
    let lines = parts.iter().map(|part| match *part {
        Part::Other => Line::default(),
        Part::File(first) => Line {
            row: row(first, None),
            before: 0,
        },
        Part::Source(source, before) => Line {
            row: row(sources[source].file, Some(sources[source].number)),
            before,
        },
    });
    lines.collect()
}

impl Results {
    /// The last line that begins with this row or before it.
    fn line_of(&self, row: usize) -> usize {
        let is_before = |line: &Line| line.row.is_some_and(|at| at <= row);
        self.lines.iter().rposition(is_before).unwrap_or(0)
    }

    /// The next row at a line or after it.
    fn row_of(&self, line: usize) -> Option<usize> {
        let rest = self.lines.get(line.min(self.lines.len()))?;
        rest.row.or_else(|| {
            let mut rest = self.lines[line..].iter();
            rest.find_map(|line| line.row)
        })
    }

    /// Where a match begins in the text.
    fn place(&self, page: &search_editor::Editor, row: usize) -> Pos {
        let line = self.line_of(row);
        let character = match page.rows.get(row) {
            Some(Row::Hit(hit)) => {
                self.lines[line].before + page.search.matches[*hit].start.character
            }
            _ => 0,
        };
        Pos { line, character }
    }
}

/// The marks of extensions in a row of the list.
pub(in crate::workbench) struct RowMarks {
    drawn: Drawn,
    text: Rope,
    /// The line of the row in the text.
    line: Range<usize>,
    /// The letters of that line in the row, and where they begin there.
    shown: (Range<usize>, usize),
    /// Whether a mark in the line says something when the mouse is over it.
    pub(in crate::workbench) speaks: bool,
    strips: Strips,
}

impl RowMarks {
    /// The colors behind the row, and its text with everything in it. `found`
    /// is what the search has found there.
    pub(in crate::workbench) fn show(
        self,
        text: String,
        found: Option<Colored>,
        cx: &App,
    ) -> (Vec<Hsla>, Div) {
        let found = Vec::from_iter(found);
        let (line, (letters, start)) = (&self.line, self.shown);
        let shown = (line.start + letters.start..line.start + letters.end, start);
        let (behind, (code, pieces)) = diff::listed(
            text,
            &self.drawn,
            &self.text,
            line,
            (letters, start),
            found,
            cx,
        );
        let (strips, pieces) = (self.strips, std::cell::Cell::new(pieces));
        let row = div().flex().items_center().min_w_0().overflow_hidden();
        let row = row
            .children(code)
            .on_children_prepainted(move |bounds, _, _| {
                let Some(area) = bounds.into_iter().reduce(|all, one| all.union(&one)) else {
                    return;
                };
                strips.borrow_mut().push(Strip {
                    area,
                    pieces: pieces.take(),
                    shown: shown.clone(),
                });
            });
        (behind, row)
    }
}

/// Which part of a line the list shows of a match at this place in it, and
/// where that begins. A long line begins with three dots.
fn snippet(hit: &Match, place: usize) -> (Range<usize>, usize) {
    let dots = '…'.len_utf8();
    let cut = hit.text.starts_with('…') && hit.highlight.start >= dots;
    let start = if cut { dots } else { 0 };
    let first = place.saturating_sub(hit.highlight.start - start);
    (first..first + hit.text.len() - start, start)
}

impl Workbench {
    /// Keep the texts of the Search Editors on the screen.
    pub(super) fn sync_found(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let pages = (self.tabs.iter()).filter_map(|tab| match tab {
            Tab::Search(page) => Some(page.id()),
            _ => None,
        });
        let pages: Vec<_> = pages.collect();
        self.more.results.retain(|id, _| pages.contains(id));
        let shown = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        for ix in shown.collect::<Vec<_>>() {
            let Some(Tab::Search(page)) = self.tabs.get(ix) else {
                continue;
            };
            let (id, of) = (page.id(), stamp(page));
            let last = self.more.results.get(&id);
            // Until a search ends, the last results stay as in VS Code.
            if page.search.searching || last.is_some_and(|last| last.of == of) {
                continue;
            }
            let Some((text, lines)) = self.text_of_results(page) else {
                self.more.results.remove(&id);
                continue;
            };
            let Some(last) = self.more.results.get_mut(&id) else {
                let editor = self.new_text_editor(text.into(), "text", w, cx);
                let results = Results {
                    editor,
                    version: 1,
                    of,
                    lines,
                    strips: Default::default(),
                };
                self.more.results.insert(id, results);
                continue;
            };
            last.version += 1;
            (last.of, last.lines) = (of, lines);
            let (editor, version) = (last.editor.clone(), last.version);
            let old = editor.read(cx).text().clone();
            editor.update(cx, |state, cx| state.set_value(text, w, cx));
            self.decorations.replaced(&editor, &old, version, cx);
        }
    }

    fn text_of_results(&self, page: &search_editor::Editor) -> Option<(String, Vec<Line>)> {
        if page.snapshot {
            let mut ends = page.rows.iter().filter_map(|row| match row {
                Row::Snapshot { start, end } => Some((*start, *end)),
                _ => None,
            });
            let start = ends.clone().next().map_or(0, |(start, _)| start);
            let text = page.snapshot_line(start, ends.next_back().map_or(start, |(_, end)| end))?;
            let line = |row| Line {
                row: Some(row),
                before: 0,
            };
            return Some((text.to_owned(), (0..page.rows.len()).map(line).collect()));
        }
        if page.waiting || page.cancelled {
            return Some(Default::default());
        }
        let state = &page.search;
        let project = &self.workspace.project;
        let (text, parts) = body(&state.matches, &page.lines, project, state.truncated).ok()?;
        let lines = lines(&parts, &page.rows, &state.matches, &page.lines);
        Some((text, lines))
    }

    pub(super) fn shown_results(
        &self,
        page: &search_editor::Editor,
        group: usize,
        cx: &App,
    ) -> Option<More> {
        let results = self.more.results.get(&page.id())?;
        let text = results.editor.read(cx).text();
        let cursor = page.selected.map(|row| results.place(page, row));
        let cursor = cursor.unwrap_or_default();
        let rows = search_editor::visible_rows(&page.scroll, page.rows.len());
        let ranges = (!rows.is_empty()).then(|| {
            let (first, last) = (results.line_of(rows.start), results.line_of(rows.end - 1));
            // The first file has the summary above it.
            let line = if rows.start == 0 { 0 } else { first };
            Pos { line, character: 0 }..Pos::at(text, text.line_end_offset(last))
        });
        Some(More {
            place: Place::Results(page.id()),
            known: false,
            seen: Seen {
                id: format!("{PREFIX}search {}", page.id()),
                version: results.version,
                content: Content::Text {
                    uri: format!("search-editor:#{}", page.id()),
                    side: None,
                    language_id: Some("search-result".into()),
                    column: Some(group),
                    line_numbers: None,
                },
                selections: vec![(cursor, cursor)],
                ranges: ranges.into_iter().collect(),
            },
        })
    }

    pub(super) fn reveal_found(&self, id: u64, (first, last): (usize, usize), kind: u8) {
        let page = self.tabs.iter().find_map(|tab| match tab {
            Tab::Search(page) if page.id() == id => Some(page),
            _ => None,
        });
        let Some((page, results)) = page.zip(self.more.results.get(&id)) else {
            return;
        };
        let rows = search_editor::visible_rows(&page.scroll, page.rows.len());
        let (Some(first), last) = (results.row_of(first), results.row_of(last)) else {
            return;
        };
        let is_shown = rows.contains(&first) && rows.contains(&last.unwrap_or(first));
        let strategy = match kind {
            0 | 2 if is_shown => return,
            1 | 2 => ScrollStrategy::Center,
            3 => ScrollStrategy::Top,
            _ => ScrollStrategy::Nearest,
        };
        page.scroll.scroll_to_item(first, strategy);
    }

    /// The match in this line gets the cursor.
    pub(super) fn select_found(&mut self, id: u64, line: usize) {
        let row = self
            .more
            .results
            .get(&id)
            .and_then(|results| results.row_of(line));
        if let Some(page) = self.search_editor_mut(id) {
            let is_match = |row: &usize| matches!(page.rows.get(*row), Some(Row::Hit(_)));
            page.selected = row.filter(is_match);
        }
    }

    /// What extensions draw in a row of a Search Editor.
    pub(in crate::workbench) fn row_marks(
        &self,
        page: &search_editor::Editor,
        row: usize,
        cx: &App,
    ) -> Option<RowMarks> {
        let results = self.more.results.get(&page.id())?;
        let drawn = self.decorations.drawn(results.editor.entity_id(), cx)?;
        if results.of != stamp(page) {
            return None;
        }
        let at = results.line_of(row);
        let text = results.editor.read(cx).text().clone();
        let start = text.line_start_offset(at);
        let line = start..text.line_end_offset(at);
        let has_marks =
            (drawn.kinds.iter()).any(|kind| kind.spans.within(line.clone()).next().is_some());
        if !has_marks {
            return None;
        }
        let speaks = self.decorations.speaks(results.editor.entity_id(), &line);
        let shown = match page.rows.get(row)? {
            Row::Hit(hit) => {
                let place = results.place(page, row).byte(&text) - start;
                snippet(&page.search.matches[*hit], place)
            }
            _ => (results.lines[at].before..line.len(), 0),
        };
        Some(RowMarks {
            drawn,
            text,
            line,
            shown,
            speaks,
            strips: results.strips.clone(),
        })
    }

    /// The rows of a Search Editor whose text this is.
    pub(in crate::workbench) fn rows_of(&self, editor: &Entity<EditorState>) -> Option<Rows<'_>> {
        let mut all = self.more.results.iter();
        let (id, results) = all.find(|(_, results)| results.editor == *editor)?;
        let page = self.tabs.iter().find_map(|tab| match tab {
            Tab::Search(page) if page.id() == *id => Some(page),
            _ => None,
        })?;
        let list = page.scroll.0.borrow();
        Some(Rows {
            strips: &results.strips,
            area: list.base_handle.bounds(),
            scrolled: list.base_handle.offset().y,
        })
    }

    /// Follows the mouse over the results. Their rows are about to be placed.
    pub(in crate::workbench) fn listen_found(
        &self,
        id: u64,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let results = self.more.results.get(&id)?;
        Some(view::hover_card::listen(&results.editor, cx.weak_entity()))
    }

    pub(in crate::workbench) fn forget_rows(&self, id: u64) {
        if let Some(results) = self.more.results.get(&id) {
            results.strips.borrow_mut().clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{self, search::Query};
    use anyhow::Result;

    #[test]
    fn lines_of_the_text_know_their_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("a.txt"), "one\nhit and hit\nthree\n")?;
        let project = workspace::Project::single(dir.path().canonicalize()?);
        let query = Query {
            term: "hit".into(),
            ..Default::default()
        };
        let found = workspace::search::find(dir.path(), &query, &Default::default(), || false)?;
        let matches = found.hits;
        let source = |number, matched, text: &str| SourceLine {
            file: 0,
            number,
            matched,
            text: text.into(),
        };
        let sources = [
            source(0, false, "one"),
            source(1, true, "hit and hit"),
            source(2, false, "three"),
        ];
        let (text, parts) = body(&matches, &sources, &project, false)?;
        assert_eq!(
            text,
            "2 results - 1 file\n\na.txt:\n  1  one\n  2: hit and hit\n  3  three\n"
        );
        let rows = [
            Row::File { first: 0, count: 2 },
            Row::Context(0),
            Row::Hit(0),
            Row::Hit(1),
            Row::Context(2),
        ];
        let lines = lines(&parts, &rows, &matches, &sources);
        let at = |row, before| Line { row, before };
        assert_eq!(lines[..3], [at(None, 0), at(None, 0), at(Some(0), 0)]);
        assert_eq!(lines[3..], [at(Some(1), 5), at(Some(2), 5), at(Some(4), 5)]);
        assert_eq!(snippet(&matches[1], 13), (5..16, 0));
        Ok(())
    }
}
