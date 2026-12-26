//! Where the user was in an editor of a notebook: the selected cell, the
//! place in the list, the cursors, and what is folded or collapsed. The next
//! editor of the notebook in the same group starts there, also after a restart.
use super::*;
use crate::workbench::folding::Own;
use gpui::px;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Outputs can take so long until they have their height.
const SETTLES: Duration = Duration::from_secs(3);

/// The folded lines of a cell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Folded {
    folds: tracked::Folds,
    /// The lines that the user made foldable.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    own: Vec<(usize, usize)>,
    /// They fit only a text of this length.
    size: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct CellPlace {
    index: usize,
    folded: bool,
    editing: bool,
    input: bool,
    output: bool,
    lines: Option<bool>,
    scrolls: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cursors: Vec<(Pos, Pos)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines_folded: Option<Folded>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Place {
    focus: usize,
    typing: bool,
    /// The first cell in view, and how far below the start of the list it is.
    top: (usize, f32),
    /// Those that aren't like new ones.
    cells: Vec<CellPlace>,
    /// The cursors in the box of an interactive window.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    asks: Vec<(Pos, Pos)>,
}

/// The list scrolls to a cell. That stays in place while the outputs above it
/// grow, until the user scrolls.
pub(super) struct Going {
    cell: usize,
    top: f32,
    offset: Option<f32>,
    until: Instant,
}

impl Cell {
    /// None if there is only one, at the start.
    fn cursors(&self, cx: &App) -> Vec<(Pos, Pos)> {
        let (first, others) = document::selections(self.editor.read(cx));
        let mut cursors = vec![first];
        cursors.extend(others);
        if cursors == [Default::default()] {
            cursors.clear();
        }
        cursors
    }

    fn set_cursors(&mut self, cursors: &[(Pos, Pos)], cx: &mut Context<Workbench>) {
        if let Some((first, others)) = cursors.split_first() {
            multi_cursor::set(&self.editor, *first, others, cx);
            self.doc.capture_selections(cx);
        }
    }
}

impl CellPlace {
    fn of(index: usize, cell: &Cell, folded: bool, own: Own, cx: &App) -> Self {
        let look = &cell.look;
        let state = cell.editor.read(cx);
        let folds = Folded {
            folds: tracked::Folds::capture(state),
            own: own.of(&cell.editor, cx),
            size: state.text().len(),
        };
        let any = !folds.own.is_empty() || !state.display_map().folded_ranges().is_empty();
        Self {
            index,
            folded,
            editing: look.editing && !look.by_find,
            input: look.input,
            output: look.output,
            lines: look.lines,
            scrolls: look.scrolls,
            cursors: cell.cursors(cx),
            lines_folded: any.then_some(folds),
        }
    }

    fn is_new(&self) -> bool {
        let new = Self {
            index: self.index,
            ..Default::default()
        };
        *self == new
    }
}

impl Notebook {
    fn place_now(&self, own: Own, cx: &App) -> Place {
        let first = self.scroll.top_item();
        let top = match (&self.going, self.scroll.bounds_for_item(first)) {
            (Some(going), _) => (going.cell, going.top),
            (None, Some(bounds)) => {
                let top = bounds.top() + self.scroll.offset().y - self.scroll.bounds().top();
                (first, f32::from(top))
            }
            (None, None) => (0, 0.),
        };
        let cells = self.cells.iter().enumerate();
        let cells = cells.map(|(index, cell)| {
            let folded = self.folded.contains(&cell.handle);
            CellPlace::of(index, cell, folded, own, cx)
        });
        let asks = self.prompt.as_ref().map(|prompt| prompt.cell.cursors(cx));
        Place {
            focus: self.selection.focus,
            typing: self.in_text && !self.asks(),
            top,
            cells: cells.filter(|cell| !cell.is_new()).collect(),
            asks: asks.unwrap_or_default(),
        }
    }

    /// Whether it was on the screen, so that its place says something.
    fn was_drawn(&self) -> bool {
        self.scroll.bounds().size.height > px(0.)
    }

    /// Go back to a place. The file can have other cells by now.
    pub(super) fn go_to(&mut self, place: Place, cx: &mut Context<Workbench>) {
        let len = self.cells.len();
        self.selection = Selection::single(place.focus, len);
        self.in_text = place.typing;
        // The keyboard starts in the box, as it does in a new window.
        if self.is_interactive() {
            self.ask(true);
        }
        if let Some(prompt) = &mut self.prompt {
            prompt.cell.set_cursors(&place.asks, cx);
        }
        self.folded.clear();
        for cell in &mut self.cells {
            cell.look = look::Look::default();
            // It can be a copy of another editor.
            if !cell
                .editor
                .read(cx)
                .display_map()
                .folded_ranges()
                .is_empty()
            {
                cell.editor.update(cx, |state, cx| state.unfold_all(cx));
            }
        }
        for kept in place.cells {
            let Some(cell) = self.cells.get_mut(kept.index) else {
                continue;
            };
            cell.look = look::Look {
                editing: kept.editing && cell.markup,
                by_find: false,
                input: kept.input,
                output: kept.output,
                lines: kept.lines,
                scrolls: kept.scrolls,
            };
            if kept.folded && cell.level.is_some() {
                self.folded.insert(cell.handle);
            }
            cell.set_cursors(&kept.cursors, cx);
            if let Some(kept) = kept.lines_folded {
                cell.editor.update(cx, |state, cx| {
                    if kept.size == state.text().len() {
                        let same = document::Tracked::default();
                        kept.folds.restore(state, &same, None, cx);
                    }
                });
            }
        }
        self.unfold_to(self.selection.focus);
        self.last_place = None;
        self.going = (len > 0).then(|| Going {
            cell: place.top.0.min(len - 1),
            top: place.top.1,
            offset: None,
            until: Instant::now() + SETTLES,
        });
    }

    /// The first cell in view and how far below the start of the list it is,
    /// unless the list is at its start.
    pub(super) fn anchor(&self) -> Option<(u64, f32)> {
        if self.scroll.offset().y >= px(0.) || !self.was_drawn() {
            return None;
        }
        let first = self.scroll.top_item();
        let bounds = self.scroll.bounds_for_item(first)?;
        let top = bounds.top() + self.scroll.offset().y - self.scroll.bounds().top();
        Some((self.cells.get(first)?.handle, f32::from(top)))
    }

    /// Keep a cell where it was, although there are others above it now.
    pub(super) fn stay_at(&mut self, anchor: Option<(u64, f32)>) {
        let cells = self.cells.iter();
        let anchor = anchor.and_then(|(handle, top)| {
            let cell = cells.map(|cell| cell.handle).position(|own| own == handle);
            Some((cell?, top))
        });
        if let Some((cell, top)) = anchor {
            self.going = Some(Going {
                cell,
                top,
                offset: None,
                until: Instant::now() + SETTLES,
            });
        }
    }

    /// The list was moved for something else than the user.
    pub(super) fn go_on(&mut self) {
        if let Some(going) = &mut self.going {
            going.offset = None;
        }
    }

    /// Whether the list has to be drawn again.
    fn arrive(&mut self) -> bool {
        let Some(going) = &mut self.going else {
            return false;
        };
        let now = self.scroll.offset();
        let moved = going
            .offset
            .is_some_and(|y| (y - f32::from(now.y)).abs() > 1.);
        if moved || Instant::now() > going.until {
            self.going = None;
            return false;
        }
        let Some(bounds) = self.scroll.bounds_for_item(going.cell) else {
            return false;
        };
        let start = f32::from(bounds.top() - self.scroll.bounds().top());
        let most = f32::from(self.scroll.max_offset().y);
        let y = (going.top - start).clamp(-most, 0.);
        going.offset = Some(y);
        if (y - f32::from(now.y)).abs() < 0.5 {
            return false;
        }
        self.scroll.set_offset(gpui::point(now.x, px(y)));
        true
    }
}

impl Tab {
    /// Where the user was in the notebook of this tab when it was last drawn.
    pub(in crate::workbench) fn last_place(&self) -> Option<Place> {
        match self {
            Self::Unopened(page) => page.place.clone(),
            tab => tab.book()?.last_place.clone(),
        }
    }
}

impl Workbench {
    /// After a frame, when the places of the cells are known.
    pub(super) fn settle_place(&mut self, view: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.view_mut(view) else {
            return;
        };
        let grew = book.take_growth();
        let followed = book.follow_text(cx) | book.follow_lead(cx);
        if book.arrive() || grew || followed {
            cx.defer_here(w, |_, _, cx| cx.notify());
        }
        let Some(ix) = self.notebook_view(view) else {
            return;
        };
        let place = (self.tabs[ix].book()).map(|book| book.place_now(self.folds_of_users(), cx));
        if let Some(book) = self.tabs[ix].book_mut() {
            book.last_place = place;
        }
    }

    /// The place to remember of an editor that closes.
    pub(in crate::workbench) fn place_of_book(
        &self,
        ix: usize,
        cx: &App,
    ) -> Option<(PathBuf, Place)> {
        let book = self.tabs[ix].book()?;
        let shows = !book.is_interactive() && book.was_drawn();
        let place = book.place_now(self.folds_of_users(), cx);
        Some((book.path.clone().filter(|_| shows)?, place))
    }

    /// The page in this tab waits for a notebook that was there.
    pub(in crate::workbench) fn keep_place(&mut self, ix: usize, place: Option<Place>) {
        if let Tab::Unopened(page) = &mut self.tabs[ix] {
            page.place = place;
        }
    }

    /// Put an editor of a notebook where it was, or stay at another cell that
    /// it has to show.
    pub(in crate::workbench) fn recall_place(
        &mut self,
        ix: usize,
        place: Place,
        stays: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_active = ix == self.active;
        let to_end = self.settings.get(interactive::ALWAYS_SCROLL, "") != false;
        let fallback = self.focus.clone();
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        for kept in &place.cells {
            let cell = book.cells.get(kept.index);
            if let Some((cell, kept)) = cell.zip(kept.lines_folded.as_ref())
                && let text = cell.editor.read(cx).text()
                && text.len() == kept.size
            {
                (self.folding).set_own(&cell.editor, &kept.own, text);
            }
        }
        let selection = book.selection.clone();
        let list = book.list.as_ref().is_some_and(|list| list.is_focused(w));
        book.go_to(place, cx);
        if book.is_interactive() && to_end {
            book.going = None;
            book.follow();
        }
        if stays {
            book.selection = selection;
            book.in_text = book.asks();
            book.going = None;
            book.unfold_to(book.selection.focus);
        }
        let mut events = book.look_events();
        events.push(book.selection_event());
        if is_active && list {
            book.focus(&fallback, w, cx);
        }
        events.into_iter().for_each(|event| self.send(event));
        cx.notify();
    }

    /// Show a notebook that is open now in the other tabs that waited for it.
    pub(super) fn fill_pages(
        &mut self,
        id: &str,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        while let Some(ix) = self.unopened_index(path) {
            let place = self.tabs[ix].last_place();
            let Some(own) = self.notebook_by_id(id) else {
                return;
            };
            self.add_twin(own, w, cx);
            self.tabs.swap_remove(ix);
            if let Some(place) = place {
                self.recall_place(ix, place, false, w, cx);
            }
            if ix == self.active {
                self.activate(ix, w, cx);
            }
        }
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    pub(in crate::workbench) fn text_of(&self, index: usize) -> &str {
        &self.cells[index].doc.text
    }

    pub(in crate::workbench) fn bounds_of_text(
        &self,
        index: usize,
        cx: &App,
    ) -> gpui::Bounds<gpui::Pixels> {
        self.cells[index].editor.read(cx).input_bounds()
    }

    pub(in crate::workbench) fn top(&self, cx: &App) -> (usize, f32) {
        self.place_now(Own::default(), cx).top
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_goes_through_a_session() {
        let place = Place {
            focus: 3,
            typing: true,
            top: (2, -14.5),
            cells: vec![CellPlace {
                index: 1,
                folded: true,
                lines: Some(false),
                lines_folded: Some(Folded {
                    own: vec![(2, 5)],
                    size: 90,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            asks: vec![Default::default()],
        };
        let text = serde_json::to_string(&place).unwrap();
        assert_eq!(serde_json::from_str::<Place>(&text).unwrap(), place);
        assert_eq!(
            serde_json::from_str::<Place>("{}").unwrap(),
            Place::default()
        );
        assert!(!place.cells[0].is_new());
    }
}
