//! What the Search view knows of a notebook: the texts of its cells, the marks
//! of what it has found outside of their editors, and the way to a match.
use super::*;
use crate::workspace::search::{
    Match,
    cells::{self, Book, Goal, Open},
};
use gpui_kit::component::input::Rope;
use std::{collections::HashMap, sync::Arc};

/// A cell as it was read, to notice that something has changed.
struct Read {
    handle: u64,
    version: u64,
    markup: bool,
    seen: Seen,
}

impl Read {
    fn new(cell: &Cell, options: &Options, cx: &mut App) -> Self {
        Self {
            handle: cell.handle,
            version: cell.doc.version,
            markup: cell.markup,
            seen: Seen {
                text: Some(cell.sent.clone()),
                formatted: formatted(cell, cx),
                outputs: outputs(cell, options, cx),
                hits: Vec::new(),
            },
        }
    }

    fn is_current(&self, other: &Self) -> bool {
        let known = |cell: &Self| (cell.handle, cell.version, cell.markup);
        known(self) == known(other) && self.seen.is_current(&other.seen)
    }

    fn parts(&self) -> Vec<(Area, SharedString)> {
        let seen = &self.seen;
        let text = seen.text.iter().map(|text| (Area::Text, text.clone()));
        let formatted = seen.formatted.iter();
        let formatted = formatted.map(|text| (Area::Formatted, text.as_str().to_owned().into()));
        let outputs = seen.outputs.iter().enumerate();
        let outputs = outputs
            .filter_map(|(index, words)| Some((Area::Output(index), words.as_ref()?.shared())));
        let parts = text.chain(formatted).chain(outputs);
        parts.filter(|(_, text)| !text.is_empty()).collect()
    }
}

/// The cells of an open notebook for a search.
pub(in crate::workbench) struct Reading {
    cells: Vec<Read>,
    pub book: Arc<Book>,
}

/// Matches of the Search view that no editor marks.
#[derive(Default)]
pub(in crate::workbench::notebook) struct Searched {
    hits: Vec<Hit>,
    /// The chosen one, and the one that the page goes to.
    current: Option<Hit>,
    goal: Option<Hit>,
    seek: Seek,
}

/// Who marks matches in a notebook: its own box or, without that, the Search
/// view.
#[derive(Clone, Copy)]
pub(in crate::workbench::notebook) enum Finder<'a> {
    Find(&'a Find),
    Search(&'a Searched),
}

impl<'a> Finder<'a> {
    /// The matches in a part of a cell, and which of them is the current one.
    pub fn marks(self, cell: u64, area: Area) -> Marks {
        match self {
            Self::Find(find) => find.marks(cell, area),
            Self::Search(searched) => {
                let hits = searched.hits.iter();
                let hits = hits.filter(|hit| (hit.cell, hit.area) == (cell, area));
                let is_current = |hit: &Hit| searched.current.as_ref() == Some(hit);
                hits.map(|hit| (hit.range.clone(), is_current(hit)))
                    .collect()
            }
        }
    }

    pub fn seek(self) -> &'a Seek {
        match self {
            Self::Find(find) => &find.seek,
            Self::Search(searched) => &searched.seek,
        }
    }

    /// Where the page scrolls to.
    pub(super) fn goal(self) -> Option<&'a Hit> {
        match self {
            Self::Find(find) => find.current(),
            Self::Search(searched) => searched.goal.as_ref(),
        }
    }

    /// The cell that the page scrolls to.
    pub fn goal_cell(self) -> Option<u64> {
        self.goal().map(|hit| hit.cell)
    }

    pub fn has_in_scope(self, cell: u64) -> bool {
        matches!(self, Self::Find(find) if find.has_in_scope(cell))
    }
}

/// Where a match is in the text of its part, if that is still the same one.
fn range(book: &Book, goal: &Goal) -> Option<Range<usize>> {
    let (_, text) = book.part(&goal.cell)?;
    if !cells::is_same(&goal.digest, text) {
        return None;
    }
    let text = Rope::from(&**text);
    Some(goal.start.byte(&text)..goal.end.byte(&text))
}

impl Notebook {
    pub(in crate::workbench::notebook) fn finder(&self) -> Option<Finder<'_>> {
        let find = self.find.as_deref().filter(|find| find.visible);
        let searched = &self.searched;
        let has_any = !searched.hits.is_empty() || searched.goal.is_some();
        find.map(Finder::Find)
            .or(has_any.then_some(Finder::Search(searched)))
    }

    /// Read the cells again. Tells whether they have something new.
    fn read(&self, last: Option<Reading>, options: &Options, cx: &mut App) -> (Reading, bool) {
        let cells = self.cells.iter();
        let cells: Vec<_> = cells.map(|cell| Read::new(cell, options, cx)).collect();
        let (old, texts) = match last {
            Some(last) => {
                let both = last.cells.iter().zip(&cells);
                if last.cells.len() == cells.len()
                    && both.into_iter().all(|(old, new)| old.is_current(new))
                {
                    return (last, false);
                }
                (last.cells, last.book.cells.clone())
            }
            None => Default::default(),
        };
        let mut old: HashMap<_, _> = (old.into_iter().zip(texts))
            .map(|(read, cell)| (read.handle, (read, cell)))
            .collect();
        let texts = cells.iter().zip(&self.cells).map(|(read, cell)| {
            let known = old.remove(&read.handle);
            if let Some((_, cell)) = known.filter(|(old, _)| old.is_current(read)) {
                return cell;
            }
            cells::Cell {
                open: cell.doc.key().map(|key| Open {
                    handle: read.handle,
                    key: key.into(),
                    version: read.version,
                }),
                markup: read.markup,
                formatted: read.seen.formatted.is_some(),
                parts: read.parts(),
            }
        });
        let book = Arc::new(Book {
            cells: texts.collect(),
            open: true,
        });
        (Reading { cells, book }, true)
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The marks of the Search view outside of editors, the current one with
    /// an arrow.
    pub(in crate::workbench) fn searched(&self) -> Vec<String> {
        let searched = &self.searched;
        let line = |hit: &Hit| {
            let mark = if searched.current.as_ref() == Some(hit) {
                ">"
            } else {
                " "
            };
            let cell = self.cells.iter().position(|cell| cell.handle == hit.cell);
            format!("{mark}{} {:?} {:?}", cell.unwrap(), hit.area, hit.range)
        };
        searched.hits.iter().map(line).collect()
    }
}

impl Workbench {
    /// Read all open notebooks for a search. Returns those that are not the
    /// same as before.
    pub(in crate::workbench) fn read_notebooks(&mut self, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let mut last = std::mem::take(&mut self.found.books);
        let mut changed = vec![];
        for tab in &self.tabs {
            let Tab::Notebook(book) = tab else { continue };
            let Some(path) = &book.path else { continue };
            if self.found.books.contains_key(path) {
                continue;
            }
            let options = self.settings.notebook(Some(path), &book.view_type);
            let (reading, is_new) = book.read(last.remove(path), &options, cx);
            if is_new {
                changed.push(path.clone());
            }
            self.found.books.insert(path.clone(), reading);
        }
        changed.extend(last.into_keys());
        changed
    }

    /// Show what the Search view has found in notebooks.
    pub(in crate::workbench) fn mark_notebooks(
        &mut self,
        matches: &[Match],
        current: Option<&Match>,
    ) {
        let files = matches.chunk_by(|a, b| a.path == b.path);
        let files: HashMap<_, _> = files.map(|group| (&*group[0].path, group)).collect();
        let books = &self.found.books;
        for book in self.tabs.iter_mut().filter_map(Tab::book_mut) {
            let searched = &mut book.searched;
            searched.hits.clear();
            searched.current = None;
            let path = book.path.as_deref();
            let Some((hits, reading)) =
                path.and_then(|path| Some((*files.get(path)?, books.get(path)?)))
            else {
                continue;
            };
            for hit in hits {
                let Some(goal) = hit.goal().filter(|goal| goal.cell.area != Area::Text) else {
                    continue;
                };
                let Some((open, range)) =
                    (goal.cell.open.as_ref()).zip(range(&reading.book, &goal))
                else {
                    continue;
                };
                let found = Hit {
                    cell: open.handle,
                    area: goal.cell.area,
                    range,
                };
                if current.is_some_and(|other| std::ptr::eq(other, hit)) {
                    searched.current = Some(found.clone());
                }
                searched.hits.push(found);
            }
        }
    }

    /// Go to a match in the notebook of this tab. Returns whether its text is
    /// still there.
    pub(in crate::workbench) fn go_in_notebook(
        &mut self,
        ix: usize,
        goal: &Goal,
        focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.read_notebooks(cx);
        let Some(book) = self.tabs.get_mut(ix).and_then(Tab::book_mut) else {
            return false;
        };
        let path = book.path.as_deref();
        let reading = path.and_then(|path| self.found.books.get(path));
        let range = reading.and_then(|reading| range(&reading.book, goal));
        let Some((open, range)) = goal.cell.open.as_ref().zip(range) else {
            return false;
        };
        let handles = book.cells.iter().map(|cell| cell.handle);
        let Some(index) = { handles }.position(|handle| handle == open.handle) else {
            return false;
        };
        let hit = Hit {
            cell: open.handle,
            area: goal.cell.area,
            range,
        };
        let is_text = hit.area == Area::Text;
        let mut events = book.go_to_hit(index, hit.clone(), cx);
        book.in_text = is_text;
        book.searched.goal = Some(hit);
        book.searched.seek.start();
        events.extend(book.look_events());
        if focus {
            book.focus(&self.focus, w, cx);
        }
        for event in events {
            self.send(event);
        }
        cx.notify();
        true
    }
}
