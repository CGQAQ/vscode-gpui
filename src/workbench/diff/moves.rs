//! Code that was moved: a frame around each block, an arrow to its new place,
//! and the comparison of one block alone.
use super::{
    advanced::moves::Move,
    line::{SIGN, Style},
    *,
};
use gpui::{
    BorderStyle, Bounds, ContentMask, Edges, Hsla, IntoElement, PathBuilder, Styled, Window,
    canvas, fill, point, quad, rgba, size, transparent_black,
};

/// The most arrows beside each other.
const TRACKS: usize = 6;
const TRACK: f32 = 10.;
/// The width and the height of the head of an arrow.
const HEAD: f32 = 15.;
/// The space between a block and its frame.
const FRAME: f32 = 4.;

/// What a comparison knows about its moved blocks.
#[derive(Default)]
pub(super) struct Moving {
    /// All changes, while only those in one block are shown.
    whole: RefCell<Option<(Arc<Model>, Regions)>>,
    /// The block with the cursor.
    active: Cell<Option<usize>>,
    hold: Cell<Option<Hold>>,
    /// Other rows are shown since the last frame.
    turned: Cell<bool>,
    arrows: RefCell<Option<(Arc<Model>, Rc<Arrows>)>>,
}

/// A line that stays where it is on the screen.
#[derive(Clone, Copy)]
struct Hold {
    side: Side,
    line: usize,
    /// How many rows are above it.
    below: f32,
}

/// The place between the sides for the arrow of each block.
#[derive(Default, PartialEq, Debug)]
struct Arrows {
    /// The blocks in the order in which they are drawn.
    list: Vec<(usize, usize)>,
    tracks: usize,
}

impl Arrows {
    /// `ends` has the middle of each block in both sides.
    fn new(ends: &[(f32, f32)]) -> Self {
        let mut order: Vec<_> = (0..ends.len()).collect();
        order.sort_by(|&a, &b| {
            let key = |ix: usize| {
                let (from, to) = ends[ix];
                (from > to, if from > to { from } else { -to })
            };
            let (a, b) = (key(a), key(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        let mut tracks: Vec<Vec<Range<f32>>> = Vec::new();
        let list = order.into_iter().map(|ix| {
            let (from, to) = ends[ix];
            let range = from.min(to)..from.max(to);
            let crosses = |other: &Range<f32>| range.start < other.end && other.start < range.end;
            let free = tracks.iter().position(|track| !track.iter().any(crosses));
            let track = free.unwrap_or_else(|| {
                if tracks.len() < TRACKS {
                    tracks.push(Vec::new());
                    return tracks.len() - 1;
                }
                // VS Code also takes the one with the most in common.
                let common = |track: &Vec<Range<f32>>| covered(track, &range);
                let most = tracks.iter().map(common).fold(0., f32::max);
                let place = tracks.iter().position(|track| common(track) >= most);
                place.unwrap_or(0)
            });
            tracks[track].push(range);
            (ix, track)
        });
        let list = list.collect();
        Self {
            list,
            tracks: tracks.len(),
        }
    }

    /// The space that they need between the sides.
    fn width(&self) -> Pixels {
        match self.tracks {
            0 => px(0.),
            count => px((count + 1) as f32 * TRACK),
        }
    }
}

/// How much of a range the others cover together.
fn covered(others: &[Range<f32>], range: &Range<f32>) -> f32 {
    let inside = others.iter().map(|other| {
        let start = other.start.max(range.start);
        start..other.end.min(range.end).max(start)
    });
    let mut parts: Vec<_> = inside.collect();
    parts.sort_by(|a, b| a.start.total_cmp(&b.start));
    let (mut total, mut end) = (0., f32::MIN);
    for part in parts {
        total += (part.end - part.start.max(end)).max(0.);
        end = end.max(part.end);
    }
    total
}

impl Move {
    pub(super) fn lines(&self, side: Side) -> &Range<usize> {
        match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        }
    }
}

impl Model {
    fn row_on(&self, side: Side, line: usize) -> Option<usize> {
        match side {
            Side::Old => self.original_row(line, Layout::Split),
            Side::New => self.modified_row(line, Layout::Split),
        }
    }

    /// The first and the last row of a block.
    fn block(&self, block: &Move, side: Side) -> Option<(usize, usize)> {
        let lines = block.lines(side);
        let first = self.row_on(side, lines.start)?;
        Some((first, self.row_on(side, lines.end.checked_sub(1)?)?))
    }
}

impl Moving {
    /// The block with the cursor.
    #[cfg(feature = "smoke")]
    pub fn active(&self) -> Option<usize> {
        self.active.get()
    }

    /// The texts are compared in another way.
    pub fn forget(&self) {
        self.whole.take();
    }
}

impl State {
    fn arrows(&self, model: &Arc<Model>) -> Rc<Arrows> {
        let mut last = self.moving.arrows.borrow_mut();
        if let Some((of, arrows)) = &*last
            && Arc::ptr_eq(of, model)
        {
            return arrows.clone();
        }
        let middle = |block, side| {
            let (first, last) = model.block(block, side).unwrap_or_default();
            (first + last + 1) as f32 / 2.
        };
        let ends = model.moves.iter();
        let ends = ends.map(|block| (middle(block, Side::Old), middle(block, Side::New)));
        let arrows = Rc::new(Arrows::new(&Vec::from_iter(ends)));
        *last = Some((model.clone(), arrows.clone()));
        arrows
    }

    /// The space for arrows between the sides.
    pub(super) fn lanes(&self, model: &Arc<Model>, layout: Layout) -> Pixels {
        match layout {
            Layout::Split => self.arrows(model).width(),
            Layout::Unified => px(0.),
        }
    }

    /// The line with the cursor of the side that was used last.
    fn cursor_line(&self) -> Option<(Side, usize)> {
        let side = self.side.get();
        Some((side, self.cursors[side.index()].get()?.line))
    }

    /// Only the block with the cursor can be compared alone. Returns whether
    /// other rows are shown than in the last frame.
    pub(super) fn sync_moves(&self) -> bool {
        let model = self.model();
        let at = self.cursor_line();
        let at = at.filter(|_| self.layout() == Layout::Split);
        let active = at.and_then(|(side, line)| {
            let mut blocks = model.moves.iter();
            blocks.position(|block| block.lines(side).contains(&line))
        });
        self.moving.active.set(active);
        if model.compared.is_some() && model.compared != active {
            self.leave_move();
        }
        self.moving.turned.take()
    }

    /// Show all changes again. Returns whether only a block was compared.
    pub(super) fn leave_move(&self) -> bool {
        let Some((whole, regions)) = self.moving.whole.take() else {
            return false;
        };
        self.turn(whole, regions);
        true
    }

    /// What is hidden while all changes are shown.
    pub(super) fn all_regions(&self) -> Regions {
        let whole = self.moving.whole.borrow();
        let regions = whole.as_ref().map(|(_, regions)| regions.clone());
        regions.unwrap_or_else(|| self.regions.borrow().clone())
    }

    fn compare_move(&self, block: usize) {
        self.leave_move();
        let whole = self.model();
        let Some(part) = whole.of_move(block) else {
            return;
        };
        let regions = self.regions.take();
        self.turn(Arc::new(part), Regions::default());
        self.moving.whole.replace(Some((whole, regions)));
    }

    /// Show another part of the comparison. The line with the cursor stays
    /// where it is.
    fn turn(&self, next: Arc<Model>, regions: Regions) {
        let at = self.cursor_line().unwrap_or((Side::New, 0));
        let (side, line) = at;
        self.moving.turned.set(true);
        if self.measured.get() {
            // A second step before the next frame knows the first place.
            let hold = self.moving.hold.get().unwrap_or_else(|| {
                let rows = self.rows.borrow();
                let page = self.height.get() / px(self.tall());
                let row = self.model().row_on(side, line);
                let below = row.map(|row| rows.display(row) as f32 - self.top());
                let below = below.filter(|below| (0. ..page - 1.).contains(below));
                Hold {
                    side,
                    line,
                    below: below.unwrap_or(page / 2.),
                }
            });
            self.moving.hold.set(Some(hold));
        }
        let row = next.row_on(side, line);
        self.replace(next.clone());
        self.regions.replace(regions);
        let near = |row| {
            let changes = &next.changes;
            let after = changes.partition_point(|change| change.start(Layout::Split) <= row);
            after.saturating_sub(1)
        };
        self.current.set(row.map_or(0, near));
        if !self.measured.get() {
            // A list of files goes there by itself.
            self.goal.set(row.map(|row| (row, Layout::Split)));
        }
    }

    /// The row with the cursor.
    pub(super) fn cursor_row(&self) -> Option<usize> {
        let (side, line) = self.cursor_line()?;
        self.model().row_on(side, line)
    }

    /// How many rows are above the view.
    pub(super) fn top(&self) -> f32 {
        self.down() as f32 / self.tall()
    }

    /// Scroll so that the line is where it was. Returns whether there is one.
    pub(super) fn keep_line(&self, rows: &Rows) -> bool {
        let Some(hold) = self.moving.hold.take() else {
            return false;
        };
        let Some(row) = self.model().row_on(hold.side, hold.line) else {
            return false;
        };
        let top = (rows.display(row) as f32 - hold.below).max(0.);
        let handle = &self.scroll.0.borrow().base_handle;
        handle.set_offset(point(handle.offset().x, px(-top * self.tall())));
        true
    }
}

/// Paints the frames and the arrows over the rows.
struct Painter {
    state: Rc<State>,
    model: Arc<Model>,
    rows: Rc<Rows>,
    style: Style,
}

impl Painter {
    /// The top and the bottom of a block below the first row.
    fn span(&self, block: &Move, side: Side) -> Option<(Pixels, Pixels)> {
        let (first, last) = self.model.block(block, side)?;
        let y = |row: usize| px(self.style.tall) * row as f32;
        Some((y(self.rows.display(first)), y(self.rows.below(last))))
    }

    fn color(&self, block: usize) -> Hsla {
        let inks = &self.style.inks;
        let active = self.state.moving.active.get() == Some(block);
        rgba(if active { inks.moving } else { inks.moved }).into()
    }

    fn paint(&self, area: Bounds<Pixels>, top: Pixels, w: &mut Window) {
        let style = &self.style;
        let [old, _] = style.halves(area.size.width);
        let seen = w.content_mask().bounds;
        let numbers = style.gutter + px(SIGN - FRAME);
        let start = area.left() + old - style.lanes;
        let head = area.left() + style.modified_left(area.size.width) + px(SIGN - FRAME);
        let frame =
            |left: Pixels, right: Pixels, (from, to): (Pixels, Pixels), color, w: &mut Window| {
                let frame = Bounds::from_corners(
                    point(left, top + from - px(FRAME)),
                    point(right, top + to + px(FRAME)),
                );
                if frame.bottom() > seen.top() && frame.top() < seen.bottom() {
                    let (clear, solid) = (transparent_black(), BorderStyle::Solid);
                    w.paint_quad(quad(frame, px(0.), clear, Edges::all(px(2.)), color, solid));
                }
            };
        let arrows = self.state.arrows(&self.model);
        for &(ix, track) in &arrows.list {
            let block = &self.model.moves[ix];
            let color = self.color(ix);
            let (Some(from), Some(to)) = (self.span(block, Side::Old), self.span(block, Side::New))
            else {
                continue;
            };
            frame(area.left() + numbers, start, from, color, w);
            frame(head, area.right() - px(12.), to, color, w);
            let middle = |(from, to): (Pixels, Pixels)| top + (from + to) / 2.;
            let (from, to) = (middle(from), middle(to));
            if from.max(to) < seen.top() - px(HEAD) || from.min(to) > seen.bottom() + px(HEAD) {
                continue;
            }
            // Nothing is so far away that the corners get lost.
            let near = |y: Pixels| y.clamp(seen.top() - px(1000.), seen.bottom() + px(1000.));
            let (from, to) = (near(from), near(to));
            // The head covers the number of its line.
            let left = area.left() + old + px(1.);
            let back = Bounds::new(point(left, to - px(9.)), size(head - left, px(18.)));
            w.paint_quad(fill(back, gpui::rgb(style.colors.editor)));
            let x = start + px((track + 1) as f32 * TRACK);
            let mut line = PathBuilder::stroke(px(2.));
            line.move_to(point(start, from));
            line.line_to(point(x, from));
            line.line_to(point(x, to));
            line.line_to(point(head - px(HEAD), to));
            let mut tip = PathBuilder::fill();
            tip.move_to(point(head - px(HEAD), to - px(HEAD / 2.)));
            tip.line_to(point(head, to));
            tip.line_to(point(head - px(HEAD), to + px(HEAD / 2.)));
            tip.close();
            for path in [line.build(), tip.build()].into_iter().flatten() {
                w.paint_path(path, color);
            }
        }
    }
}

/// The frames and the arrows, for a layer over all rows. A comparison of its
/// own scrolls them with its lines.
pub(super) fn layer(
    state: &Rc<State>,
    model: &Arc<Model>,
    rows: &Rc<Rows>,
    style: Style,
    scrolls: bool,
) -> Option<impl IntoElement + Styled + use<>> {
    if style.lanes <= px(0.) {
        return None;
    }
    let painter = Painter {
        state: state.clone(),
        model: model.clone(),
        rows: rows.clone(),
        style,
    };
    let layer = canvas(
        |_, _, _| (),
        move |area, (), w, _| {
            let above = if scrolls { painter.state.top() } else { 0. };
            // The header is above it.
            let mask = ContentMask { bounds: area };
            w.with_content_mask(Some(mask), |w| {
                painter.paint(area, area.top() - px(style.tall) * above, w);
            });
        },
    );
    Some(layer.absolute().top_0().left_0().size_full())
}

impl Workbench {
    /// Compare a moved block alone, or everything again.
    pub(super) fn compare_moved(
        &mut self,
        version: u64,
        (block, side): (usize, Side),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.make_compared_texts(version, w, cx);
        let Some(diff) = self.comparison(version) else {
            return;
        };
        diff.follow_editor(cx);
        let state = diff.state.clone();
        let model = state.model();
        let Some(moved) = model.moves.get(block) else {
            return;
        };
        let lines = moved.lines(side);
        state.side.set(side);
        let at = state.cursors[side.index()].get();
        if at.is_none_or(|at| !lines.contains(&at.line)) {
            diff.go_to_line(side, lines.start, cx);
        }
        if model.compared == Some(block) {
            state.leave_move();
        } else {
            state.compare_move(block);
        }
        match self.active_multi_diff() {
            Some(page) if page.list.comparison(version).is_some() => {
                let focus = page.focus.clone();
                page.list.enter(version);
                w.focus(&focus, cx);
            }
            _ => self.focus_comparison(version, w, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        Rules {
            advanced: true,
            moves: true,
            ..Rules::EXACT
        }
    }

    /// The first twelve lines go to the end. One of them changes, and there is a
    /// new one.
    fn model() -> Model {
        let calls = (1..=10).map(|i| format!("    call_number_{i}();\n"));
        let block = format!("fn moved() {{\n{}}}\n", calls.collect::<String>());
        let rest = (0..12).map(|i| format!("statement number {i};\n"));
        let rest = rest.collect::<String>();
        let edited = block.replace("number_2", "other_2");
        let edited = edited.replace("number_5();", "number_5();\n    x();");
        let source = |text| Arc::new(Source::new(text));
        let (old, new) = (format!("{block}{rest}"), format!("{rest}{edited}"));
        Model::with(source(old), source(new), rules())
    }

    #[test]
    fn a_block_alone_has_its_lines_side_by_side() {
        let whole = model();
        assert_eq!(whole.moves.len(), 1);
        let moved = &whole.moves[0];
        assert_eq!((&moved.old, &moved.new), (&(0..12), &(12..25)));
        let part = whole.of_move(0).unwrap();
        assert_eq!(part.compared, Some(0));
        assert!(!part.actionable() && whole.actionable());
        let layout = Layout::Split;
        let row = |index| {
            let row = part.row(index, layout);
            (row.old, row.new, row.changed)
        };
        // The lines before the block have nothing beside them.
        assert_eq!(row(0), (None, Some(0), false));
        assert_eq!(row(12), (Some(0), Some(12), false));
        assert_eq!(row(13), (Some(1), Some(13), false));
        assert_eq!(row(14), (Some(2), Some(14), true));
        assert_eq!(row(17), (Some(5), Some(17), false));
        assert_eq!(row(18), (None, Some(18), true));
        assert_eq!(row(19), (Some(6), Some(19), false));
        assert_eq!(row(25), (Some(12), None, false));
        assert_eq!(part.rows(layout), 25 + 12);
        for index in 0..part.rows(layout) {
            let row = part.row(index, layout);
            assert!(row.old.is_some() || row.new.is_some());
            for (side, line) in [(Side::Old, row.old), (Side::New, row.new)] {
                if let Some(line) = line {
                    assert_eq!(part.row_on(side, line), Some(index));
                }
            }
        }
        assert_eq!((part.added, part.removed), (2, 1));
        assert!(whole.of_move(1).is_none());
        // A line of the block finds itself in the other comparison.
        let at = whole.modified_row(13, layout).unwrap();
        assert_eq!(whole.carry(at, layout, &part, layout), 13);
        assert_eq!(part.carry(13, layout, &whole, layout), at);
    }

    #[test]
    fn arrows_that_cross_are_beside_each_other() {
        let arrows = |ends: &[(f32, f32)]| {
            let arrows = Arrows::new(ends);
            (arrows.list, arrows.tracks)
        };
        assert_eq!(arrows(&[]), (vec![], 0));
        assert_eq!(Arrows::new(&[]).width(), px(0.));
        assert_eq!(Arrows::new(&[(1., 9.)]).width(), px(20.));
        // Those that go down come first, with the lowest one before the others.
        let two = arrows(&[(0., 5.), (2., 8.), (20., 10.)]);
        assert_eq!(two, (vec![(1, 0), (0, 1), (2, 0)], 2));
        let apart = arrows(&[(0., 5.), (5., 8.)]);
        assert_eq!(apart, (vec![(1, 0), (0, 0)], 1));
        let many: Vec<_> = (0..9).map(|i| (i as f32, 100. - i as f32)).collect();
        assert_eq!(arrows(&many).1, TRACKS);
    }

    #[test]
    fn parts_that_overlap_count_once() {
        assert_eq!(covered(&[0. ..4., 2. ..6., 8. ..9.], &(1. ..10.)), 6.);
        assert_eq!(covered(&[0. ..4.], &(5. ..10.)), 0.);
        assert_eq!(covered(&[], &(5. ..10.)), 0.);
    }

    #[test]
    fn the_cursor_decides_which_block_is_compared() {
        let model = model();
        let (old, new) = (model.old.text.clone(), model.new.text.clone());
        let diff = DiffEditor::new(
            "Example".into(),
            "old:/a".into(),
            "new:/a".into(),
            Prepared::with(old, new, rules()),
        );
        let state = &diff.state;
        let go = |side: Side, line| {
            state.side.set(side);
            let character = 0;
            state.cursors[side.index()].set(Some(Pos { line, character }));
        };
        let whole = state.model();
        state.sync_moves();
        assert_eq!(state.moving.active.get(), None);
        go(Side::Old, 2);
        state.sync_moves();
        assert_eq!(state.moving.active.get(), Some(0));
        state.compare_move(0);
        assert_eq!(state.model().compared, Some(0));
        assert!(state.sync_moves(), "the rows are others");
        assert!(!state.sync_moves());
        assert_eq!(state.cursor_row(), Some(14));
        go(Side::New, 14);
        state.sync_moves();
        assert!(state.model().compared.is_some());
        // Outside of the block everything comes back.
        go(Side::New, 3);
        assert!(state.sync_moves());
        assert!(Arc::ptr_eq(&state.model(), &whole));
        assert!(!state.leave_move());
        // So it does with other rules.
        go(Side::Old, 2);
        state.compare_move(0);
        state.replace(Arc::new(self::model()));
        assert!(!state.leave_move());
    }
}
