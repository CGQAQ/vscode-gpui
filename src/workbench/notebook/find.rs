//! Find and replace in a notebook. One box looks through the text of all
//! cells, the formatted Markdown, and what the cells have printed.
mod hits;
mod run;
mod searched;
#[cfg(feature = "smoke")]
mod staged;
mod view;

use super::{options::Options, outputs::Words, *};
use crate::workbench::{
    finder::{
        self,
        matches::{self, MOST, Matcher},
    },
    search::history::Field,
};
use gpui::{Bounds, HighlightStyle, Pixels, px, rgba};
use gpui_kit::component::{
    input::InputState,
    text::{RangeHighlight, RenderedText},
};
pub(super) use hits::Area;
use hits::{Filters, Hit};
pub(super) use run::handles;
pub(in crate::workbench) use run::is_local;
pub(in crate::workbench) use searched::Reading;
pub(super) use searched::{Finder, Searched};
use std::{cell::Cell as Slot, ops::Range, rc::Rc};
#[cfg(feature = "smoke")]
pub(in crate::workbench) use view::Filter;

/// The part of the notebook that a search stays in.
enum Scope {
    Cells(Vec<u64>),
    /// Parts of the text of one cell.
    Text(u64, Vec<Range<usize>>),
}

/// What was searched in a cell, and what was found.
#[derive(Default)]
struct Seen {
    text: Option<SharedString>,
    formatted: Option<RenderedText>,
    outputs: Vec<Option<Words>>,
    hits: Vec<(Area, Range<usize>)>,
}

/// What is marked in formatted Markdown: the text of a cell, which has the
/// number 0, and its outputs.
pub(super) type Marked = BTreeMap<(u64, usize), (gpui::EntityId, RenderedText, Marks)>;

/// Whether two texts are the same. Copies of a long one share their letters.
pub(super) fn is_same(a: &SharedString, b: &SharedString) -> bool {
    a.len() == b.len() && (a.as_ptr() == b.as_ptr() || a == b)
}

/// The Markdown of a cell as it is shown.
fn formatted(cell: &Cell, cx: &mut App) -> Option<RenderedText> {
    let state = cell.is_formatted().then(|| cell.formatted_text(cx));
    state.map(|state| state.read(cx).rendered_text())
}

/// What a cell shows below its text.
fn outputs(cell: &Cell, options: &Options, cx: &mut App) -> Vec<Option<Words>> {
    if !cell.has_output() || cell.look.output {
        return Vec::new();
    }
    let scrolls = cell.look.is_scrolling(options);
    let parts = cell.rendered.iter();
    parts.map(|part| part.words(options, scrolls, cx)).collect()
}

impl Seen {
    fn is_current(&self, other: &Self) -> bool {
        let text = match (&self.text, &other.text) {
            (Some(a), Some(b)) => is_same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let same = |(a, b): (&Option<Words>, &Option<Words>)| match (a, b) {
            (Some(a), Some(b)) => a.is(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        text && self.formatted == other.formatted
            && self.outputs.len() == other.outputs.len()
            && self.outputs.iter().zip(&other.outputs).all(same)
    }

    /// Find all matches, in the text only in some areas.
    fn search(&mut self, matcher: &Matcher, areas: &[Range<usize>]) {
        let mut hits = Vec::new();
        let mut look = |area, text: &str, areas: &[Range<usize>]| {
            let found = matcher.find(text, areas, MOST);
            // An expression can match nothing between two letters.
            let found = found.into_iter().filter(|hit| !hit.is_empty());
            hits.extend(found.map(|range| (area, range)));
        };
        if let Some(text) = &self.text {
            look(Area::Text, text, areas);
        }
        let whole = |text: &str| std::iter::once(0..text.len()).collect::<Vec<_>>();
        if let Some(text) = &self.formatted {
            let text = text.as_str();
            look(Area::Formatted, text, &whole(text));
        }
        for (index, words) in self.outputs.iter().enumerate() {
            if let Some(words) = words {
                let text = words.text();
                look(Area::Output(index), text, &whole(text));
            }
        }
        self.hits = hits;
    }
}

/// Where the current match was drawn. The page scrolls there in the frames
/// after a step, because a cell can only then have opened.
#[derive(Clone, Default)]
pub(super) struct Seek(Rc<(Slot<u8>, Place, Slot<Option<Pixels>>)>);

type Place = Slot<Option<Bounds<Pixels>>>;

impl Seek {
    const FRAMES: u8 = 4;

    fn start(&self) {
        self.0.0.set(Self::FRAMES);
        self.0.1.set(None);
        self.0.2.set(None);
    }

    pub(super) fn is_on(&self) -> bool {
        self.0.0.get() > 0
    }

    pub(super) fn at(&self, place: Bounds<Pixels>) {
        self.0.1.set(Some(place));
    }

    fn next(&self) -> Option<Bounds<Pixels>> {
        self.0.0.set(self.0.0.get().saturating_sub(1));
        self.0.1.take()
    }

    /// How far a cell moved since the last frame. Formatted text tells its
    /// place while it is painted, and by then the page is where it is.
    fn moved(&self, top: Option<Pixels>) -> Option<Pixels> {
        Some(top? - self.0.2.replace(top)?)
    }
}

pub(super) type Marks = Vec<(Range<usize>, bool)>;

pub(super) struct Find {
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    /// The box with its buttons.
    area: FocusHandle,
    pub visible: bool,
    replacing: bool,
    options: matches::Options,
    filters: Filters,
    /// The filters of the settings.
    usual: Filters,
    scope: Option<Scope>,
    text: String,
    separators: String,
    matcher: Option<Matcher>,
    invalid: bool,
    seen: BTreeMap<u64, Seen>,
    hits: Vec<Hit>,
    current: Option<usize>,
    pub seek: Seek,
    settle: Option<Task<()>>,
    _events: [Subscription; 2],
}

impl Notebook {
    /// The text fields of the search in this notebook.
    pub(in crate::workbench) fn find_fields(&self) -> impl Iterator<Item = &Entity<InputState>> {
        let find = self.find.as_ref();
        find.into_iter()
            .flat_map(|find| [&find.query, &find.replacement])
    }
}

impl Find {
    fn current(&self) -> Option<&Hit> {
        self.hits.get(self.current?)
    }

    fn marks(&self, cell: u64, area: Area) -> Marks {
        let current = self
            .current()
            .filter(|hit| (hit.cell, hit.area) == (cell, area));
        let hits = self.seen.get(&cell).into_iter().flat_map(|seen| &seen.hits);
        hits.filter(|(place, _)| *place == area)
            .map(|(_, range)| {
                (
                    range.clone(),
                    current.is_some_and(|hit| hit.range == *range),
                )
            })
            .collect()
    }

    /// What the editor of a cell shows of the search.
    pub(super) fn in_text(&self, cell: u64) -> Option<view::Found> {
        if !self.visible {
            return None;
        }
        let marks = self.marks(cell, Area::Text);
        let current = marks.iter().find(|(_, is_current)| *is_current);
        let current = current.map(|(range, _)| range.clone());
        Some(view::Found {
            text: self.text.clone().into(),
            current,
            all: marks.into_iter().map(|(range, _)| range).collect(),
            scopes: match &self.scope {
                Some(Scope::Text(handle, ranges)) if *handle == cell => ranges.clone(),
                _ => Vec::new(),
            },
        })
    }

    /// The matches in the texts of cells.
    pub(super) fn in_texts(&self) -> Vec<(u64, Range<usize>)> {
        let hits = self.hits.iter().filter(|hit| hit.area == Area::Text);
        hits.map(|hit| (hit.cell, hit.range.clone())).collect()
    }

    /// Whether the search stays in some cells and this is one of them.
    pub(super) fn has_in_scope(&self, cell: u64) -> bool {
        matches!(&self.scope, Some(Scope::Cells(cells)) if cells.contains(&cell))
    }

    /// The parts of a cell to search. Nothing means that it is left out.
    fn parts(&self, cell: &Cell, options: &Options, cx: &mut App) -> Option<Seen> {
        let whole = match &self.scope {
            None => true,
            Some(Scope::Cells(cells)) if cells.contains(&cell.handle) => true,
            Some(Scope::Text(handle, _)) if *handle == cell.handle => false,
            _ => return None,
        };
        let mut seen = Seen::default();
        if !whole || self.filters.text(cell.markup, cell.is_formatted()) {
            seen.text = Some(cell.sent.clone());
        }
        if whole && self.filters.formatted {
            seen.formatted = formatted(cell, cx);
        }
        if whole && self.filters.outputs {
            seen.outputs = outputs(cell, options, cx);
        }
        Some(seen)
    }
}

/// How a match looks outside of editors.
pub(super) fn mark(is_current: bool, cx: &App) -> HighlightStyle {
    HighlightStyle {
        background_color: Some(color(is_current, cx)),
        ..Default::default()
    }
}

fn color(is_current: bool, cx: &App) -> gpui::Hsla {
    let color = match is_current {
        true => crate::theme::ink(cx, "editor.findMatchBackground", 0x515c6aff, 0xa8ac94ff),
        false => crate::theme::ink(
            cx,
            "editor.findMatchHighlightBackground",
            0xea5c0055,
            0xea5c0055,
        ),
    };
    rgba(color).into()
}

/// How far to scroll so that a place is on the screen, below what lies over the
/// page.
fn missing(scroll: &gpui::ScrollHandle, place: Bounds<Pixels>, covered: Pixels) -> Pixels {
    let view = scroll.bounds();
    if place.top() >= view.top() + covered && place.bottom() <= view.bottom() {
        return px(0.);
    }
    let now = scroll.offset().y;
    let to = now + view.center().y - place.center().y;
    to.clamp(-scroll.max_offset().y, px(0.)) - now
}

impl Notebook {
    /// Search what has changed since the last time, or everything. Returns
    /// whether the page looks different now.
    fn research(&mut self, options: &Options, anew: bool, cx: &mut App) -> bool {
        let Some(find) = self.find.as_deref_mut().filter(|find| find.visible) else {
            return false;
        };
        let mut old = std::mem::take(&mut find.seen);
        let order: Vec<_> = self.cells.iter().map(|cell| cell.handle).collect();
        let mut changed = anew;
        let last = find.current().cloned();
        for cell in &self.cells {
            let Some(mut seen) = find.parts(cell, options, cx) else {
                continue;
            };
            match old.remove(&cell.handle) {
                Some(old) if !anew && old.is_current(&seen) => seen.hits = old.hits,
                _ => {
                    changed = true;
                    if let Some(matcher) = &find.matcher {
                        seen.search(matcher, &find.areas(&cell.sent));
                    }
                }
            }
            find.seen.insert(cell.handle, seen);
        }
        // Cells that moved have the same matches in another order.
        let hits = order.iter().flat_map(|&cell| {
            let hits = find.seen.get(&cell).into_iter().flat_map(|seen| &seen.hits);
            hits.map(move |(area, range)| Hit {
                cell,
                area: *area,
                range: range.clone(),
            })
        });
        let hits: Vec<_> = hits.take(MOST).collect();
        if !changed && hits == find.hits {
            return false;
        }
        find.hits = hits;
        find.current = hits::nearest(&find.hits, &order, last.as_ref(), self.selection.focus);
        true
    }

    /// Mark the matches in formatted Markdown.
    fn mark_formatted(&mut self, cx: &mut App) -> bool {
        let mut marked = std::mem::take(&mut self.marked);
        let finder = self.finder();
        let mut changed = false;
        let texts = self.cells.iter().flat_map(|cell| {
            let outputs = cell.rendered.iter().enumerate();
            let outputs = outputs.map(move |(ix, part)| {
                let key = (cell.handle, ix + 1);
                (key, Area::Output(ix), part.formatted.get(), true)
            });
            let text = (cell.handle, 0);
            let shown = cell.is_formatted();
            std::iter::once((text, Area::Formatted, cell.formatted.get(), shown)).chain(outputs)
        });
        for (key, area, state, shown) in texts {
            let Some(state) = state else {
                marked.remove(&key);
                continue;
            };
            let wanted = finder.filter(|_| shown);
            let wanted = wanted.map_or_else(Vec::new, |finder| finder.marks(key.0, area));
            let text = state.read(cx).rendered_text();
            let id = state.entity_id();
            let is_done = match marked.get(&key) {
                Some((of, old, marks)) if *of == id => *old == text && *marks == wanted,
                _ => wanted.is_empty(),
            };
            if is_done {
                continue;
            }
            changed = true;
            let marks: Vec<_> = wanted
                .iter()
                .map(|(range, is_current)| {
                    RangeHighlight::new(range.clone(), color(*is_current, cx))
                })
                .collect();
            // Text that was parsed meanwhile is searched in the next frame.
            state.update(cx, |state, cx| _ = state.set_range_highlights(marks, cx));
            marked.insert(key, (id, text, wanted));
        }
        self.marked = marked;
        changed
    }

    /// Scroll to the current match. Returns whether it can take another frame.
    fn seek(&self, cx: &App) -> bool {
        let Some(finder) = self.finder().filter(|finder| finder.seek().is_on()) else {
            return false;
        };
        let place = finder.seek().next();
        let cell = finder.goal().and_then(|hit| {
            let index = (self.cells.iter()).position(|cell| cell.handle == hit.cell)?;
            Some((hit, index, &self.cells[index]))
        });
        let Some((hit, index, cell)) = cell else {
            return false;
        };
        let place = match hit.area {
            _ if !self.scroll.is_laid(index) => None,
            Area::Text => cell.editor.read(cx).range_to_bounds(&hit.range),
            Area::Formatted => {
                let moved = finder.seek().moved(self.scroll.top_of(index));
                let (place, moved) = (place.zip(moved)).unzip();
                place.map(|place| place + gpui::point(px(0.), moved.unwrap_or_default()))
            }
            Area::Output(_) => place,
        };
        let Some(place) = place else {
            return finder.seek().is_on();
        };
        // An output can scroll inside of the page.
        let inner = match hit.area {
            Area::Output(index) => cell.rendered.get(index).map(|part| &part.scroll),
            _ => None,
        };
        let inner = inner.filter(|inner| inner.max_offset().y > px(0.));
        let moved = inner.is_some_and(|inner| {
            let (by, now) = (missing(inner, place, px(0.)), inner.offset());
            inner.set_offset(gpui::point(now.x, now.y + by));
            by != px(0.)
        });
        if !moved {
            let covered = self.find.as_deref().filter(|find| find.visible);
            let covered = px(covered.map_or(0., view::height));
            let by = missing(self.scroll.handle(), place, covered);
            if by != px(0.) {
                self.scroll.shift(index, by);
            }
        }
        finder.seek().is_on()
    }
}

impl Notebook {
    /// The number of matches and the text, for a screen reader.
    pub(in crate::workbench) fn count(&self) -> Option<(String, &str)> {
        let find = self.find.as_deref().filter(|find| find.visible)?;
        let number = find.current.map_or(0, |at| at + 1);
        let count = matches::label(number, find.hits.len());
        (!find.text.is_empty()).then_some((count, &*find.text))
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The number of the current match and of all, and where it is.
    pub(in crate::workbench) fn found(&self, cx: &App) -> String {
        let Some(find) = self.find.as_deref() else {
            return String::new();
        };
        let count = find.hits.len();
        let Some(hit) = find.current() else {
            return format!("0 of {count}");
        };
        let index = self.cells.iter().position(|cell| cell.handle == hit.cell);
        let index = index.unwrap();
        let cell = &self.cells[index];
        let seen = &find.seen[&hit.cell];
        let text = match hit.area {
            Area::Text => cell.editor.read(cx).value().to_string(),
            Area::Formatted => seen.formatted.as_ref().unwrap().as_str().to_owned(),
            Area::Output(at) => seen.outputs[at].as_ref().unwrap().text().to_owned(),
        };
        let number = find.current.unwrap() + 1;
        let (area, text) = (hit.area, &text[hit.range.clone()]);
        format!("{number} of {count}: {index} {area:?} {text}")
    }

    /// Type into the field of the box that has the keyboard.
    pub(in crate::workbench) fn write_in_find_box(&self, text: &str, w: &mut Window, cx: &mut App) {
        let find = self.find.as_deref().unwrap();
        let field = find.focused(w, cx).unwrap();
        find.field(field).clone().update(cx, |state, cx| {
            state.select_all(w, cx);
            state.replace(text.to_owned(), w, cx);
        });
    }

    /// Where a button of the box is, counted from its right edge.
    pub(in crate::workbench) fn find_button_at(&self, index: usize) -> gpui::Point<Pixels> {
        let corner = self.scroll.bounds().top_right();
        corner + gpui::point(px(-32. - 24. * index as f32), px(18.))
    }

    /// Whether the cell of the current match is on the screen.
    pub(in crate::workbench) fn shows_match(&self) -> bool {
        let hit = self.find.as_deref().and_then(Find::current).unwrap();
        let index = self.cells.iter().position(|cell| cell.handle == hit.cell);
        let place = self.place_of(index.unwrap()).unwrap();
        let view = self.scroll.bounds();
        place.top() < view.bottom() && place.bottom() > view.top()
    }
}
