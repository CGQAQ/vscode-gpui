//! Marks for the matches inside open editors while the Search view is shown.
use super::*;
use crate::workbench::decorations::Bands;
use crate::workspace::search::cells::InCell;
use gpui::{App, EntityId, HighlightStyle, rgba};
use gpui_kit::component::input::{
    LineDecorationCollection, OverviewRulerDecoration, TextDecoration, TextDecorationCollection,
};
use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc};

/// The scrollbar and the minimap have no room for more.
const MOST_LINES: usize = 4_096;

struct Layer {
    text: TextDecorationCollection,
    ruler: ruler::Ruler,
    lines: Vec<Range<usize>>,
}

/// The lines of a match that shows without taking the keyboard.
#[derive(Clone, PartialEq)]
struct Shown {
    editor: EntityId,
    version: u64,
    lines: Range<usize>,
}

#[derive(PartialEq)]
struct State {
    generation: u64,
    theme: String,
    current: Option<usize>,
    editors: Vec<EntityId>,
    /// The addresses of what was read in notebooks.
    books: Vec<usize>,
}

/// Text layers of an editor cannot be removed, so they are used again.
#[derive(Default)]
pub struct Marks {
    state: Option<State>,
    layers: HashMap<EntityId, Layer>,
    shown: Option<Shown>,
    band: Option<(Shown, LineDecorationCollection)>,
}

impl Marks {
    pub fn point_at(&mut self, editor: EntityId, version: u64, lines: Range<usize>) {
        self.shown = Some(Shown {
            editor,
            version,
            lines,
        });
    }

    pub fn point_away(&mut self) {
        self.shown = None;
    }

    /// The lines with matches in an editor.
    pub fn lines(&self, editor: EntityId) -> &[Range<usize>] {
        self.layers
            .get(&editor)
            .map_or(&[], |layer| layer.lines.as_slice())
    }

    #[cfg(feature = "smoke")]
    pub fn band(&self) -> Option<Range<usize>> {
        self.band.as_ref().map(|(shown, _)| shown.lines.clone())
    }

    fn clear(&mut self, cx: &mut App) {
        for layer in self.layers.values_mut() {
            layer.clear(cx);
        }
    }
}

impl Layer {
    fn clear(&mut self, cx: &mut App) {
        if !self.lines.is_empty() {
            self.lines.clear();
            self.text.clear(cx);
            self.ruler.clear(cx);
        }
    }
}

/// Matches of one line count once.
fn lines(group: &[Match]) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = vec![];
    for hit in group {
        let next = hit.start.line..hit.end.line + 1;
        if let Some(last) = lines.last_mut()
            && next.start < last.end
        {
            last.end = last.end.max(next.end);
        } else if lines.len() < MOST_LINES {
            lines.push(next);
        }
    }
    lines
}

impl Workbench {
    pub(in crate::workbench) fn sync_search_marks(&mut self, cx: &mut Context<Self>) {
        if !self.search.matches.is_empty() {
            self.read_books(cx);
        }
        let shown = self.side_visible(Sidebar::Search);
        let previews = self.quick.preview.active() || self.crumbs.previews();
        self.sync_shown_match(shown || previews || self.problems_visible(), cx);
        if !shown || self.search.matches.is_empty() {
            if self.found.marks.state.take().is_some() {
                self.found.marks.clear(cx);
                self.mark_notebooks(&[], None);
            }
            return;
        }
        let cells = self.tabs.iter().filter_map(Tab::book);
        let cells = cells.flat_map(notebook::Notebook::texts);
        let editors: Vec<_> = (self.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Doc(doc) => Some((&doc.editor, doc.path.as_deref()?)),
                Tab::Linked(view) => Some((&view.editor, view.path.as_deref()?)),
                _ => None,
            })
            .chain(cells.filter_map(|doc| Some((&doc.editor, doc.key()?))))
            .chain((self.halves.iter()).filter_map(|half| match &half.other {
                halves::Other::View(view) => Some((&view.editor, view.path.as_deref()?)),
                halves::Other::Defaults(_) => None,
            }))
            .collect();
        let books = self.found.books.values();
        let mut books: Vec<_> = books
            .map(|reading| Arc::as_ptr(&reading.book).addr())
            .collect();
        books.sort_unstable();
        let state = State {
            generation: self.search.generation,
            theme: cx.global::<theme::Active>().id.clone(),
            current: self.match_at_cursor(),
            editors: editors.iter().map(|(e, _)| e.entity_id()).collect(),
            books,
        };
        let marks = &mut self.found.marks;
        if marks.state.as_ref() == Some(&state) {
            return;
        }
        let matches = &self.search.matches;
        // The text of a cell has a key of its own. Outputs have no editor.
        let texts = matches.chunk_by(|a, b| a.path == b.path && a.source() == b.source());
        let texts = texts.filter(|group| group[0].cell.as_ref().is_none_or(InCell::is_text));
        let files: HashMap<_, _> = texts.map(|group| (group[0].source(), group)).collect();
        let current = state.current.and_then(|ix| matches.get(ix));
        let style = |background, foreground: &str| {
            let color = theme::named_color(cx, foreground, background >> 8);
            HighlightStyle {
                background_color: Some(rgba(background).into()),
                color: color.map(|color| gpui::rgb(color).into()),
                ..Default::default()
            }
        };
        let strong = theme::mark(cx, "editor.findMatchBackground", 0x99);
        let weak = theme::mark(cx, "editor.findMatchHighlightBackground", 0x44);
        let strong = style(strong, "editor.findMatchForeground");
        let weak = style(weak, "editor.findMatchHighlightForeground");
        let key = "editorOverviewRuler.findMatchForeground";
        let ruler = rgba(theme::ink(cx, key, 0xd186167e, 0xd186167e));
        marks.layers.retain(|id, _| state.editors.contains(id));
        for (editor, path) in editors {
            let id = editor.entity_id();
            let Some(group) = files.get(path) else {
                if let Some(layer) = marks.layers.get_mut(&id) {
                    layer.clear(cx);
                }
                continue;
            };
            let text = editor.read(cx).text();
            let place = |hit: &Match| hit.start.byte(text)..hit.end.byte(text);
            let decorations = group.iter().map(|hit: &Match| {
                let chosen = current.is_some_and(|other| std::ptr::eq(other, hit));
                TextDecoration::new(place(hit), if chosen { strong } else { weak })
            });
            let decorations: Vec<_> = decorations.collect();
            let lines = lines(group);
            let rows = lines.iter().map(|rows| {
                let start = |line| Pos { line, character: 0 }.byte(text);
                let mark = OverviewRulerDecoration::new(start(rows.start)..start(rows.end - 1));
                mark.with_color(ruler.into())
            });
            let rows: Vec<_> = rows.collect();
            let layer = marks.layers.entry(id).or_insert_with(|| {
                editor.update(cx, |state, cx| Layer {
                    text: state.create_decorations_collection(vec![], cx),
                    ruler: ruler::Ruler::new(state, vec![], cx),
                    lines: vec![],
                })
            });
            layer.text.set(decorations, cx);
            layer.ruler.set(rows, cx);
            layer.lines = lines;
        }
        marks.state = Some(state);
        let current = self.match_at_cursor();
        let matches = std::mem::take(&mut self.search.matches);
        self.mark_notebooks(&matches, current.and_then(|ix| matches.get(ix)));
        self.search.matches = matches;
    }

    /// The whole line stands out until the text changes or the user goes in.
    fn sync_shown_match(&mut self, visible: bool, cx: &mut Context<Self>) {
        let shown = self.found.marks.shown.as_ref();
        let editor = shown.filter(|_| visible).and_then(|shown| {
            let is_shown = |tab: &Tab| {
                let editor = tab.editor();
                editor.is_some_and(|editor| editor.entity_id() == shown.editor)
            };
            let ix = self.tabs.iter().position(is_shown)?;
            let doc = self.tabs[self.model_index(ix)?].doc()?;
            (doc.version == shown.version).then(|| self.tabs[ix].editor().cloned())?
        });
        let marks = &mut self.found.marks;
        if editor.is_none() {
            marks.shown = None;
        }
        if marks.band.as_ref().map(|(shown, _)| shown) == marks.shown.as_ref() {
            return;
        }
        if let Some((_, band)) = marks.band.take() {
            band.dispose(cx);
        }
        let Some((shown, editor)) = marks.shown.clone().zip(editor) else {
            return;
        };
        let key = "editor.rangeHighlightBackground";
        let color = rgba(theme::ink(cx, key, 0xffffff0b, 0xfdff0033));
        let bands = Rc::new(Bands::lines(shown.lines.clone(), color.into()));
        let band = editor.update(cx, |state, cx| {
            state.create_line_decorations_collection(bands, cx)
        });
        marks.band = Some((shown, band));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_on_one_line_share_a_mark() {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("a.txt"), "cat cat\n\ncat\nx\ny\nx").unwrap();
        let find = |term: &str| {
            let query = Query {
                term: term.into(),
                regex: true,
                ..Default::default()
            };
            let found = search::find(&root, &query, &Buffers::new(), || false);
            lines(&found.unwrap().hits)
        };
        assert_eq!(find("cat"), vec![0..1, 2..3]);
        assert_eq!(find("cat\\nx|x"), vec![2..4, 5..6]);
        assert!(find("dog").is_empty());
    }
}
