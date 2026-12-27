//! The page with the cells of a notebook. Only those near the screen are laid
//! out, so a long notebook is as quick as a short one. What is on the screen
//! stays there when cells above it turn out to be taller or shorter.
use super::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, ScrollHandle, Style, point, px, relative, size,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

type List = Vec<(u64, Option<f32>)>;

/// The space around the cells.
pub(super) const SIDE: f32 = 20.;
pub(super) const END: f32 = 12.;
/// The same as `END`. Sums of many heights need more digits than places in the
/// window do.
const EDGE: f64 = END as f64;
/// Places in the window are rounded, so this much still counts as in view.
const SLACK: f64 = 0.5;
/// How often to look again whether the cells fill the page.
const TURNS: usize = 8;
/// How many cells to build at once.
const FEW: usize = 8;

fn long(size: Pixels) -> f64 {
    f32::from(size).into()
}

fn short(size: f64) -> Pixels {
    px(size as f32)
}

/// A cell in the list. Folded ones have no height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Row {
    handle: u64,
    /// Where it starts, counted from the first cell.
    top: f64,
    size: f64,
    hidden: bool,
    /// Whether it was laid out in the last frame.
    laid: bool,
}

impl Row {
    fn end(&self) -> f64 {
        self.top + self.size
    }
}

/// What the next frame has to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// Move as little as possible until the cell is in view.
    Near(usize),
    /// The same, but so much of its start is enough.
    Start(usize, f64),
    /// The start of a cell is so far below the start of the page.
    At(usize, f64),
    Middle(usize),
    End,
}

#[derive(Clone, Default)]
struct State {
    rows: Vec<Row>,
    /// Of each cell from its last frame, or a guess before that.
    heights: HashMap<u64, f64>,
    ask: Option<Ask>,
    /// The cells of the last frame, and whether some of them were new in it.
    laid: HashSet<u64>,
    has_new: bool,
    /// Whether to stay at the end until somebody scrolls away from it.
    ends: bool,
    /// The offset after the last frame.
    last: f64,
    /// How far the offset moved only because cells got other heights.
    drift: f64,
}

impl State {
    /// How far a page of this height can scroll.
    fn most(&self, view: f64) -> f64 {
        let end = self.rows.last().map_or(0., Row::end);
        (end + 2. * EDGE - view).max(0.)
    }
}

/// Where the page is, and where its cells are.
#[derive(Clone, Default)]
pub(super) struct Page {
    /// Follows the mouse wheel.
    scroll: ScrollHandle,
    state: Rc<RefCell<State>>,
}

impl Page {
    /// Another page that starts at the same place.
    pub fn copy(&self) -> Self {
        let scroll = ScrollHandle::default();
        scroll.set_offset(self.scroll.offset());
        Self {
            scroll,
            state: Rc::new(RefCell::new(self.state.borrow().clone())),
        }
    }

    pub fn handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    pub fn offset(&self) -> Point<Pixels> {
        self.scroll.offset()
    }

    pub fn set_offset(&self, offset: Point<Pixels>) {
        self.scroll.set_offset(offset);
    }

    /// The offset, as if all cells had always had the heights of today. It
    /// changes only when something scrolls.
    pub fn steady(&self) -> f32 {
        (long(self.scroll.offset().y) - self.state.borrow().drift) as f32
    }

    pub fn max_offset(&self) -> Point<Pixels> {
        let view = self.bounds().size.height;
        point(px(0.), short(self.state.borrow().most(long(view))))
    }

    /// The page in the window.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.scroll.bounds()
    }

    /// Where a cell was in the last frame, without the offset. Away from the
    /// page that is a guess.
    pub fn bounds_for_item(&self, index: usize) -> Option<Bounds<Pixels>> {
        let row = *self.state.borrow().rows.get(index)?;
        let view = self.bounds();
        let start = view.origin + point(px(SIDE), short(EDGE + row.top));
        let width = view.size.width - px(2. * SIDE);
        Some(Bounds::new(start, size(width, short(row.size))))
    }

    /// Where a cell was in the window in the last frame.
    pub fn place_of(&self, index: usize) -> Option<Bounds<Pixels>> {
        let mut cell = self.bounds_for_item(index)?;
        cell.origin.y = self.bounds().top() + self.top_of(index)?;
        Some(cell)
    }

    /// Whether a cell was laid out in the last frame. What others know about
    /// their places is old.
    pub fn is_laid(&self, index: usize) -> bool {
        let state = self.state.borrow();
        state.rows.get(index).is_some_and(|row| row.laid)
    }

    /// Whether new cells came near the page. Marks in their texts are only
    /// there in the next frame.
    pub fn take_new(&self) -> bool {
        std::mem::take(&mut self.state.borrow_mut().has_new)
    }

    pub fn is_hidden(&self, index: usize) -> bool {
        let state = self.state.borrow();
        state.rows.get(index).is_none_or(|row| row.hidden)
    }

    /// The first cell in view.
    pub fn top_item(&self) -> usize {
        let start = -long(self.offset().y) - EDGE;
        let state = self.state.borrow();
        let first = state.rows.partition_point(|row| row.end() <= start);
        first.min(state.rows.len().saturating_sub(1))
    }

    /// The last cell in view.
    pub fn bottom_item(&self) -> usize {
        let end = long(self.bounds().size.height) - long(self.offset().y) - EDGE;
        let state = self.state.borrow();
        (state.rows.partition_point(|row| row.top < end)).saturating_sub(1)
    }

    /// Show a cell in the next frame.
    pub fn scroll_to_item(&self, index: usize) {
        self.state.borrow_mut().ask = Some(Ask::Near(index));
    }

    /// Show so much of the start of a cell in the next frame.
    pub fn scroll_to_start(&self, index: usize, height: Pixels) {
        self.state.borrow_mut().ask = Some(Ask::Start(index, long(height)));
    }

    pub fn scroll_to_top_of_item(&self, index: usize) {
        self.put(index, 0.);
    }

    /// Show the start of a cell so far below the start of the page.
    pub fn put(&self, index: usize, top: f32) {
        self.state.borrow_mut().ask = Some(Ask::At(index, top.into()));
    }

    pub fn scroll_to_middle(&self, index: usize) {
        self.state.borrow_mut().ask = Some(Ask::Middle(index));
    }

    /// Move a cell and all that is around it.
    pub fn shift(&self, index: usize, by: Pixels) {
        let top = self.top_of(index).unwrap_or_default();
        self.put(index, f32::from(top + by));
    }

    /// How far below the start of the page a cell starts.
    pub fn top_of(&self, index: usize) -> Option<Pixels> {
        let top = self.state.borrow().rows.get(index)?.top;
        Some(short(long(self.offset().y) + EDGE + top))
    }

    /// Go to the end and stay there, until somebody scrolls away from it.
    pub fn follow_end(&self) {
        let state = &mut *self.state.borrow_mut();
        (state.ask, state.ends) = (Some(Ask::End), true);
    }

    pub fn follows_end(&self) -> bool {
        self.state.borrow().ends
    }

    /// A cell gets taller above the page, and what is on it stays there.
    pub fn grow(&self, index: usize, by: f32) {
        let by = f64::from(by);
        let state = &mut *self.state.borrow_mut();
        let Some((row, below)) =
            (state.rows.get_mut(index..)).and_then(|rows| rows.split_first_mut())
        else {
            return;
        };
        row.size += by;
        state.heights.insert(row.handle, row.size);
        below.iter_mut().for_each(|row| row.top += by);
        state.last -= by;
        state.drift -= by;
        let now = self.offset();
        self.scroll.set_offset(now - point(px(0.), short(by)));
    }

    /// The cells of the next frame. `None` is a folded one, and the others
    /// have a guess for their height.
    fn list(&self, cells: List) {
        let now = self.offset();
        let view = long(self.bounds().size.height);
        let state = &mut *self.state.borrow_mut();
        let mut top = 0.;
        let old = std::mem::take(&mut state.rows);
        for (handle, guess) in cells {
            let height = |guess: f32| *state.heights.entry(handle).or_insert(guess.into());
            let size = guess.map_or(0., height);
            state.rows.push(Row {
                handle,
                top,
                size,
                hidden: guess.is_none(),
                laid: false,
            });
            top += size;
        }
        // At the very start a new first cell comes into view.
        if now.y < px(0.) {
            let by = moved(&old, &state.rows, -long(now.y) - EDGE, view);
            state.last -= by;
            state.drift -= by;
            self.scroll
                .set_offset(point(now.x, short(long(now.y) - by)));
        }
        // Cells can come back, so a few others stay.
        if state.heights.len() > 2 * state.rows.len() + 100 {
            let rows = state.rows.iter().map(|row| row.handle);
            let there: HashSet<_> = rows.collect();
            (state.heights).retain(|handle, _| there.contains(handle));
        }
    }

    fn has_height(&self, handle: u64) -> bool {
        self.state.borrow().heights.contains_key(&handle)
    }
}

/// How much taller the cells above the page are in a new list. Those that were
/// in view can have changed places among each other.
fn moved(old: &[Row], new: &[Row], start: f64, view: f64) -> f64 {
    let is_same = |(old, new): (&Row, &Row)| (old.handle, old.hidden) == (new.handle, new.hidden);
    if old.len() == new.len() && old.iter().zip(new).all(is_same) {
        return 0.;
    }
    let first = old.partition_point(|row| row.end() <= start);
    let last = old.partition_point(|row| row.top < start + view);
    let Some(shown) = old.get(first..last).filter(|shown| !shown.is_empty()) else {
        return 0.;
    };
    let was_shown: HashSet<_> = shown.iter().map(|row| row.handle).collect();
    let is_left = |row: &&Row| !row.hidden && was_shown.contains(&row.handle);
    let mut above = -shown[0].top;
    let mut least: Option<f64> = None;
    for row in new {
        if is_left(&row) {
            // Some of them can be far away now, or have new ones between them.
            least = least.filter(|by| by.abs() <= above.abs()).or(Some(above));
        } else {
            above += row.size;
        }
    }
    least.unwrap_or_default()
}

/// Finds out which cells are on the page, and where they are.
struct Plan<'a> {
    rows: Vec<Row>,
    /// Lays cells out and returns their heights.
    measure: &'a mut dyn FnMut(&[usize]) -> Vec<f64>,
    is_known: Vec<bool>,
    /// The height of the page, and how much is laid out above and below it.
    view: f64,
    room: f64,
}

impl Plan<'_> {
    /// Lay out some of these cells. Returns whether there was nothing to do.
    fn know(&mut self, cells: impl Iterator<Item = usize>) -> bool {
        let new = cells.filter(|&ix| !self.is_known[ix] && !self.rows[ix].hidden);
        let new: Vec<_> = new.take(FEW).collect();
        if new.is_empty() {
            return true;
        }
        let sizes = (self.measure)(&new);
        for (ix, size) in new.into_iter().zip(sizes) {
            (self.rows[ix].size, self.is_known[ix]) = (size, true);
        }
        false
    }

    /// Lay out the cells from `first` on until one ends below `end`. The first
    /// starts at `top`. Returns where the last one ends, and whether there are
    /// no more.
    fn down(&mut self, first: usize, top: f64, end: f64) -> (f64, bool) {
        loop {
            let (mut at, mut ix) = (top, first);
            while ix < self.rows.len() && at < end {
                at += self.rows[ix].size;
                ix += 1;
            }
            if self.know(first..ix) {
                return (at, ix == self.rows.len());
            }
        }
    }

    /// The same for the cells above one that starts at `top`.
    fn up(&mut self, first: usize, top: f64, end: f64) -> (f64, bool) {
        loop {
            let (mut at, mut ix) = (top, first);
            while ix > 0 && at > end {
                ix -= 1;
                at -= self.rows[ix].size;
            }
            if self.know((ix..first).rev()) {
                return (at, ix == 0);
            }
        }
    }

    fn top(&self, index: usize) -> f64 {
        self.rows[..index].iter().map(|row| row.size).sum()
    }

    /// The cell that stays in its place, and how far below the start of the
    /// page it starts.
    fn anchor(&mut self, offset: f64, ask: Option<Ask>) -> (usize, f64) {
        let last = self.rows.len() - 1;
        let view = self.view;
        match ask {
            Some(Ask::At(index, top)) => return (index.min(last), top),
            Some(Ask::Middle(index)) => {
                let index = index.min(last);
                self.know(index..index + 1);
                return (index, (view - self.rows[index].size) / 2.);
            }
            Some(Ask::End) => {
                self.know(last..last + 1);
                return (last, view - EDGE - self.rows[last].size);
            }
            Some(Ask::Near(wanted) | Ask::Start(wanted, _)) => {
                let index = wanted.min(last);
                self.know(index..index + 1);
                let (top, mut size) = (offset + EDGE + self.top(index), self.rows[index].size);
                if let Some(Ask::Start(_, least)) = ask.filter(|_| top >= -SLACK) {
                    size = size.min(least);
                }
                if size > view || top < -SLACK {
                    return (index, 0.);
                }
                if top + size > view + SLACK {
                    return (index, view - size);
                }
            }
            None => {}
        }
        let mut top = offset + EDGE;
        for (ix, row) in self.rows.iter().enumerate() {
            if !row.hidden && (top + row.size > 0. || ix == last) {
                return (ix, top);
            }
            top += row.size;
        }
        (last, top)
    }

    /// Lay out what is near the page. Returns the offset.
    fn settle(&mut self, offset: f64, ask: Option<Ask>) -> f64 {
        let (mut index, mut top) = self.anchor(offset, ask);
        for turn in 0..TURNS {
            let (view, room) = (self.view, self.room);
            let (end, is_last) = self.down(index, top, view + room);
            let missing = view - end - EDGE;
            if is_last && missing > 0. {
                top += missing;
            }
            let (start, is_first) = self.up(index, top, -room);
            let above = start - EDGE;
            if is_first && above > 0. {
                top -= above;
                // More of them can fit at the end now.
                self.down(index, top, view + room);
            }
            // A cell that was only near can still have moved out of view.
            let ask = ask.filter(|_| turn + 1 < TURNS);
            let Some(Ask::Near(wanted) | Ask::Start(wanted, _)) = ask else {
                break;
            };
            let wanted = wanted.min(self.rows.len() - 1);
            let offset = top - EDGE - self.top(index);
            let (next, place) = self.anchor(offset, ask);
            if next != wanted || (place - offset - EDGE - self.top(wanted)).abs() < 0.5 {
                break;
            }
            (index, top) = (next, place);
        }
        top - EDGE - self.top(index)
    }
}

type Needed = Box<dyn Fn((), &mut Window, &mut App) -> Vec<usize>>;
type Build = Box<dyn Fn(Vec<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

/// Draws the cells of a page.
pub(super) struct Cells {
    page: Page,
    /// Cells that have to be there wherever the page is.
    needed: Needed,
    /// Makes the cells with some numbers.
    build: Build,
    laid: BTreeMap<usize, AnyElement>,
}

impl Element for Cells {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let end = self.page.state.borrow().rows.last().map_or(0., Row::end);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = short(end).into();
        style.flex_shrink = 0.;
        (w.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        let page = self.page.bounds();
        let view = long(page.size.height);
        let now = self.page.offset();
        let before = long(now.y);
        let (rows, ask) = {
            let state = &mut *self.page.state.borrow_mut();
            let is_at_end = before <= 1. - state.most(view);
            let moved = before - state.last;
            if is_at_end && moved > 0. {
                // Only because there is less to see.
                state.drift += moved;
            }
            state.ends &= is_at_end || moved.abs() < 0.5;
            // Without a page there is no place on it.
            let ask = if view > 0. { state.ask.take() } else { None };
            (state.rows.clone(), ask.or(state.ends.then_some(Ask::End)))
        };
        if rows.is_empty() {
            return;
        }
        let space = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::MinContent,
        );
        let needed = (self.needed)((), w, cx);
        let (build, laid) = (&self.build, &mut self.laid);
        let mut measure = |cells: &[usize]| {
            let built = build(cells.to_vec(), w, cx);
            let sizes = cells.iter().zip(built).map(|(ix, mut cell)| {
                let height = cell.layout_as_root(space, w, cx).height;
                laid.insert(*ix, cell);
                long(height)
            });
            sizes.collect()
        };
        let mut plan = Plan {
            is_known: vec![false; rows.len()],
            rows,
            measure: &mut measure,
            view,
            room: view,
        };
        let needed = needed.into_iter().filter(|ix| *ix < plan.rows.len());
        let needed: Vec<_> = needed.collect();
        while !plan.know(needed.iter().copied()) {}
        let offset = plan.settle(before, ask);
        let (mut rows, is_known) = (plan.rows, plan.is_known);
        let mut top = 0.;
        let state = &mut *self.page.state.borrow_mut();
        for (ix, row) in rows.iter_mut().enumerate() {
            (row.top, row.laid) = (top, is_known[ix]);
            top += row.size;
            if row.laid {
                state.heights.insert(row.handle, row.size);
            }
        }
        let laid = rows.iter().filter(|row| row.laid).map(|row| row.handle);
        let last = std::mem::replace(&mut state.laid, laid.collect());
        state.has_new |= !state.laid.is_subset(&last);
        if ask.is_none() {
            state.drift += offset - before;
        }
        self.page.scroll.set_offset(point(now.x, short(offset)));
        let places: Vec<_> = rows.iter().map(|row| row.top).collect();
        (state.rows, state.last) = (rows, offset);
        state.ends &= offset <= 1. - state.most(view);
        let place = |ix| {
            point(
                bounds.left(),
                page.top() + short(offset + EDGE + places[ix]),
            )
        };
        for (ix, cell) in &mut self.laid {
            cell.prepaint_at(place(*ix), w, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        for cell in self.laid.values_mut() {
            cell.paint(w, cx);
        }
    }
}

impl Cell {
    /// About how tall it is, before anybody has seen it.
    fn guess(&self) -> f32 {
        const LINE: f32 = 20.;
        let lines = |text: &str| text.lines().count().max(1) as f32;
        let text = match self.look.input {
            true => 24.,
            false if self.shows_text() => lines(&self.sent).min(1000.) * LINE + 14.,
            false => lines(&self.sent) * 24. + 8.,
        };
        let output = match self.has_output() {
            true if self.look.output => 24.,
            true => lines(&self.output).min(30.) * LINE + 12.,
            false => 0.,
        };
        // With the row above the text and the gap below the cell.
        31. + text + output + 14.
    }
}

impl Notebook {
    /// Where a cell was in the window in the last frame.
    pub(in crate::workbench) fn place_of(&self, index: usize) -> Option<Bounds<Pixels>> {
        self.scroll.place_of(index)
    }

    /// The cells of the page, which `draw` makes when they come near it.
    pub(super) fn sheet(
        &self,
        draw: impl Fn(&Self, &Workbench, &[usize], &mut Context<Workbench>) -> Vec<AnyElement> + 'static,
        cx: &mut Context<Workbench>,
    ) -> Cells {
        let hidden = self.hidden();
        let cells = self.cells.iter().enumerate().map(|(ix, cell)| {
            let guess = || match self.scroll.has_height(cell.handle) {
                true => 0.,
                false => cell.guess(),
            };
            (cell.handle, (!hidden.contains(&ix)).then(guess))
        });
        self.scroll.list(cells.collect());
        fn book<'a>(app: &'a Workbench, view: &str) -> Option<&'a Notebook> {
            app.tabs[app.notebook_view(view)?].book()
        }
        let view = self.view.clone();
        let build = cx.processor(move |app: &mut Workbench, wanted: Vec<usize>, _, cx| {
            let app = &*app;
            let book = book(app, &view);
            book.map_or(vec![], |book| draw(book, app, &wanted, cx))
        });
        let view = self.view.clone();
        let needed = cx.processor(move |app: &mut Workbench, (), w, cx| {
            let form = app.comments.focused_input(w, cx);
            let thread =
                form.and_then(|(provider, thread, _)| app.comments.thread((provider, thread)));
            let text = thread.filter(|thread| thread.in_cell());
            let text = text.map(|thread| thread.text());
            book(app, &view).map_or(vec![], |book| book.needed(text))
        });
        Cells {
            page: self.scroll.clone(),
            needed: Box::new(needed),
            build: Box::new(build),
            laid: BTreeMap::new(),
        }
    }

    /// Cells that something is about to happen in: the one with the keyboard,
    /// also if that is in a comment on its text, and those with places that
    /// somebody wants to see.
    fn needed(&self, commented: Option<&Path>) -> Vec<usize> {
        let goal = self.finder().and_then(|finder| finder.goal_cell());
        let wanted = [goal, self.follow.cell(), self.follow.lead.cell()];
        let is_wanted = |cell: &Cell| {
            wanted.contains(&Some(cell.handle))
                || (commented.is_some() && cell.doc.key() == commented)
        };
        let cells = self.cells.iter().enumerate();
        cells
            .filter(|(ix, cell)| *ix == self.selection.focus || is_wanted(cell))
            .map(|(ix, _)| ix)
            .collect()
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The cells that the last frame had.
    pub(in crate::workbench) fn laid_cells(&self) -> Vec<usize> {
        let cells = 0..self.cells.len();
        cells.filter(|ix| self.scroll.is_laid(*ix)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of 100 with cells of a real height, of which it knows nothing.
    struct Sample {
        rows: Vec<Row>,
        real: Vec<f64>,
        seen: Vec<usize>,
    }

    impl Sample {
        fn new(guess: f64, real: &[f64]) -> Self {
            let rows = (0..real.len()).map(|ix| Row {
                handle: ix as u64,
                size: guess,
                ..Default::default()
            });
            Self {
                rows: rows.collect(),
                real: real.to_vec(),
                seen: vec![],
            }
        }

        /// The offset, and which cells are laid out.
        fn settle(&mut self, offset: f64, ask: Option<Ask>) -> (f64, std::ops::Range<usize>) {
            self.seen.clear();
            let (seen, real) = (&mut self.seen, &self.real);
            let mut measure = |cells: &[usize]| {
                seen.extend(cells);
                cells.iter().map(|ix| real[*ix]).collect()
            };
            let mut plan = Plan {
                rows: self.rows.clone(),
                measure: &mut measure,
                is_known: vec![false; real.len()],
                view: 100.,
                room: 50.,
            };
            let offset = plan.settle(offset, ask);
            let there = |ix: &usize| plan.is_known[*ix] || plan.rows[*ix].hidden;
            let first = (0..real.len()).find(there).unwrap();
            let last = (first..real.len()).take_while(there).last().unwrap();
            self.rows = plan.rows;
            (offset, first..last + 1)
        }

        fn top(&self, index: usize, offset: f64) -> f64 {
            let above: f64 = self.rows[..index].iter().map(|row| row.size).sum();
            offset + EDGE + above
        }
    }

    #[test]
    fn only_cells_near_the_page_are_laid_out() {
        let mut page = Sample::new(10., &[30.; 100]);
        // They are taller than they looked, so these are more than enough.
        assert_eq!(page.settle(0., None), (0., 0..FEW));
        assert_eq!(page.settle(0., None), (0., 0..5));
        assert_eq!(page.seen, [0, 1, 2, 3, 4]);
        // Those above the page keep the others where they are.
        page.rows[..5].iter_mut().for_each(|row| row.size = 10.);
        let offset = -62.;
        let top = page.top(5, offset);
        let (offset, _) = page.settle(offset, None);
        assert_eq!(page.top(5, offset), top);
        assert_eq!(page.settle(offset, None), (offset, 3..10));
    }

    #[test]
    fn a_cell_comes_into_view_with_its_real_height() {
        let mut page = Sample::new(10., &[40.; 100]);
        let (offset, _) = page.settle(0., Some(Ask::Near(50)));
        assert_eq!(page.top(50, offset), 60.);
        // It is there already, also the one before it.
        assert_eq!(page.settle(offset, Some(Ask::Near(50))), (offset, 47..53));
        assert_eq!(page.settle(offset, Some(Ask::Near(49))).0, offset);
        let (offset, _) = page.settle(offset, Some(Ask::Near(48)));
        assert_eq!(page.top(48, offset), 0.);
        let (offset, _) = page.settle(offset, Some(Ask::Middle(20)));
        assert_eq!(page.top(20, offset), 30.);
        let (offset, _) = page.settle(offset, Some(Ask::At(70, -15.)));
        assert_eq!(page.top(70, offset), -15.);
        // A tall one shows its start.
        page.real[80] = 300.;
        let (offset, _) = page.settle(offset, Some(Ask::Near(80)));
        assert_eq!(page.top(80, offset), 0.);
    }

    #[test]
    fn cells_in_view_stay_when_the_list_changes() {
        let list = |handles: &[u64]| -> Vec<Row> {
            let mut top = 0.;
            let row = |&handle: &u64| {
                let size = 10. * handle as f64;
                top += size;
                Row {
                    handle,
                    top: top - size,
                    size,
                    ..Row::default()
                }
            };
            handles.iter().map(row).collect()
        };
        // 3, 4 and 5 are in view.
        let old = list(&[1, 2, 3, 4, 5, 6]);
        let by = |handles: &[u64]| moved(&old, &list(handles), 35., 80.);
        assert_eq!(by(&[1, 2, 3, 4, 5, 6]), 0.);
        assert_eq!(by(&[9, 1, 2, 3, 4, 5, 6]), 90.);
        assert_eq!(by(&[2, 3, 4, 5, 6]), -10.);
        assert_eq!(by(&[1, 2, 3, 9, 4, 5, 6]), 0.);
        // Another cell takes the place of one that is gone or has moved.
        assert_eq!(by(&[1, 2, 4, 5, 6]), 0.);
        assert_eq!(by(&[1, 2, 4, 3, 5, 6]), 0.);
        assert_eq!(by(&[5, 1, 2, 3, 4, 6]), 0.);
        assert_eq!(by(&[1, 3, 4, 5, 6, 2]), -20.);
        assert_eq!(by(&[1, 2, 6]), 0.);
        // Folded cells have no height.
        let mut folded = list(&[1, 2, 3, 4, 5, 6]);
        (folded[1].hidden, folded[1].size) = (true, 0.);
        assert_eq!(moved(&old, &folded, 35., 80.), -20.);
    }

    #[test]
    fn a_long_page_stays_where_it_is() {
        let heights: Vec<_> = (0..3000).map(|ix| 30. + f64::from(ix % 7) / 3.).collect();
        let mut page = Sample::new(30., &heights);
        page.rows
            .iter_mut()
            .zip(&heights)
            .for_each(|(row, size)| row.size = *size);
        let (start, _) = page.settle(0., Some(Ask::Near(2990)));
        let mut offset = start as f32;
        for _ in 0..200 {
            offset = page.settle(offset.into(), None).0 as f32;
        }
        assert_eq!(offset, start as f32);
        // Rounding doesn't make a cell look as if it were outside.
        assert_eq!(
            page.settle(offset.into(), Some(Ask::Near(2990))).0 as f32,
            offset
        );
    }

    #[test]
    fn a_cell_that_others_push_away_comes_back() {
        // It looks as if the third one was in view.
        let mut page = Sample::new(20., &[50.; 9]);
        let (offset, _) = page.settle(0., Some(Ask::Near(2)));
        assert_eq!(page.top(2, offset), 50.);
    }

    #[test]
    fn the_page_never_goes_beyond_its_ends() {
        let mut page = Sample::new(80., &[30.; 20]);
        let (offset, near) = page.settle(0., Some(Ask::End));
        // The space below the last one is in view too.
        assert_eq!((page.top(20, offset), near.end), (100. - EDGE, 20));
        let (offset, _) = page.settle(offset, Some(Ask::At(19, 0.)));
        assert_eq!(page.top(20, offset), 100. - EDGE);
        let (offset, near) = page.settle(0., Some(Ask::At(1, 90.)));
        assert_eq!((offset, near.start), (0., 0));
        // A short list is always at the start.
        let mut page = Sample::new(80., &[10., 20.]);
        for ask in [
            None,
            Some(Ask::End),
            Some(Ask::Middle(1)),
            Some(Ask::At(1, 0.)),
        ] {
            assert_eq!(page.settle(-40., ask), (0., 0..2));
        }
    }

    #[test]
    fn folded_cells_take_no_place() {
        let mut page = Sample::new(30., &[30.; 40]);
        for row in &mut page.rows[2..30] {
            (row.hidden, row.size) = (true, 0.);
        }
        let (offset, near) = page.settle(0., None);
        assert_eq!((offset, near), (0., 0..33));
        assert_eq!(page.seen, [0, 1, 30, 31, 32]);
        // The first one in view is one that is there.
        let (offset, _) = page.settle(-EDGE - 65., None);
        assert_eq!(page.top(30, offset), -5.);
    }
}
