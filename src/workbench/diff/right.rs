//! A text of a comparison in a real editor, if it is a file: usually the
//! modified one, and the original while the user works there. The list of the
//! comparison draws everything beside and behind the text. The editor lies on
//! top of it, and empty rows keep its lines where they belong. It is a tab like
//! any other, inside of the tab of the comparison.
use super::*;
use crate::{
    document::{self, Document, Encoding},
    workbench::{EditorState, Tab, bound::Here as _},
};
use gpui::{
    AnyElement, App, Entity, HighlightStyle, MouseDownEvent, UnderlineStyle, Window, canvas, rgba,
};
use gpui_kit::{
    base::Scrollbar,
    component::input::{
        Rope, RopeExt, Spacer, SpacerProvider, TextDecoration, TextDecorationCollection,
    },
};
use rows::Extra;
use std::{collections::HashMap, path::PathBuf, time::Duration};

/// How long a frame waits for the comparison of a changed text.
const PATIENCE: Duration = Duration::from_millis(12);
/// Beside the text are the scroll bar and buttons.
const ROOM: [f32; 2] = [22., 36.];
const EMPTY: f32 = 3.;
/// What the editor needs left of its text for a cursor.
const EDGE: f32 = 2.;

/// How far a text is scrolled, across and down.
type Place = (Pixels, f64);
/// The version of a text, and whether it was saved.
type Compared = (u64, bool);
/// The length of a text, and what is selected there.
type Chosen = (usize, Vec<(Range<usize>, bool)>);

pub(in crate::workbench) struct Right {
    pub(super) editor: Entity<EditorState>,
    /// Whose text it has.
    pub(super) side: Side,
    /// Whether an extension keeps the file.
    supplied: bool,
    words: TextDecorationCollection,
    /// Where only the other side has text.
    lost: RefCell<Rc<[usize]>>,
    spacers: RefCell<Option<Rc<Spacers>>>,
    /// Rows that the editor has below a line for something else.
    spaces: RefCell<Vec<(usize, usize)>>,
    /// The rows of each wrapped line, and what the editor was like then.
    heights: RefCell<Option<Rc<[usize]>>>,
    laid_out: Cell<Option<usize>>,
    /// The version of the text that was compared, and whether it was saved.
    pub(super) compared: Cell<Option<(u64, bool)>>,
    /// The same for the other side, if its file is open.
    beside: Cell<Option<(u64, bool)>>,
    source: RefCell<Option<Arc<Source>>>,
    busy: Cell<bool>,
    /// The comparison whose words are marked, and the colors for that.
    marked: RefCell<Option<(Arc<Model>, [u32; 2])>>,
    /// Where the editor and the list were.
    seen: Cell<[Place; 2]>,
    /// The editor keeps its place, and the list follows.
    leads: Cell<bool>,
    /// The list goes to another change, and the editor follows.
    trails: Cell<bool>,
    /// The list has told the editor where to go, which happens in its layout.
    told: Cell<bool>,
    /// How wide the editor was. A wider one goes back to the left.
    wide: Cell<Pixels>,
    /// From the edge of the editor to its text.
    gutter: Cell<Pixels>,
    /// The line with the cursor, and the first and the last selected one.
    lines: Cell<Option<(usize, [usize; 2])>>,
    /// The version of the text that Git was asked about.
    reviewed: Cell<Option<u64>>,
    pub(super) hiding: hiding::Hiding,
    /// The editor is out of sight in its list of files.
    pub(super) parked: Cell<bool>,
    /// The line of the cursor that a list of files knows.
    known: Cell<Option<usize>>,
    /// The version of the text and its cursor in the last frame.
    heard: Cell<Option<(u64, usize)>>,
}

/// Where a comparison with an editor is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::workbench) enum Seat {
    /// In a tab of its own.
    Tab(u64),
    /// In a list of files. Only one file of a list has an editor.
    List(u64),
}

/// The editors of all comparisons.
#[derive(Default)]
pub(in crate::workbench) struct Rights(
    HashMap<Seat, Rc<Right>>,
    /// Workflows can have comparisons without an editor.
    #[cfg(feature = "smoke")]
    pub(super) bool,
);

/// How the editor looks, so that its lines fit to those of the list.
#[derive(Clone)]
pub(in crate::workbench) struct Fit {
    pub font: gpui::Font,
    pub size: f32,
    pub line: f32,
    pub wrap: bool,
    pub lenses: bool,
    /// The empty rows after the last line.
    pub after: usize,
}

#[derive(PartialEq, Debug)]
struct Spacers {
    above: Vec<(usize, usize)>,
    below: Vec<(usize, usize)>,
}

impl Spacers {
    fn new(rows: &Rows, spaces: &[(usize, usize)], lines: usize) -> Self {
        let folded = rows.folded();
        let shows = |line: usize| {
            let at = folded.partition_point(|lines| lines.end <= line);
            !folded.get(at).is_some_and(|lines| lines.contains(&line))
        };
        // The rows that the editor has for itself are right below their line.
        let mut below: Vec<_> = (spaces.iter())
            .copied()
            .filter(|(line, rows)| *line < lines && *rows > 0 && shows(*line))
            .collect();
        let (mut above, rest) = rows.above();
        if rest > 0 {
            let end = rows.lines();
            if end < lines && shows(end) {
                above.push((end, rest));
            } else {
                // No line is there that they could be above.
                let last = folded.last().filter(|lines| lines.end >= end);
                let last = last.map_or(end, |lines| lines.start).saturating_sub(1);
                below.push((last, rest));
            }
        }
        Self { above, below }
    }
}

impl SpacerProvider for Spacers {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let part = |list: &[(usize, usize)], make: fn(usize, usize) -> Spacer| {
            let start = list.partition_point(|(line, _)| *line < lines.start);
            let own = list[start..]
                .iter()
                .take_while(|(line, _)| *line < lines.end);
            own.map(|&(line, rows)| make(line, rows))
                .collect::<Vec<_>>()
        };
        let mut spacers = part(&self.above, Spacer::above);
        spacers.extend(part(&self.below, Spacer::below));
        spacers
    }
}

fn differ(a: Place, b: Place) -> bool {
    (a.0 - b.0).abs() > px(0.5) || (a.1 - b.1).abs() > 0.5
}

impl Right {
    fn new(
        editor: Entity<EditorState>,
        (side, supplied): (Side, bool),
        w: &mut Window,
        cx: &mut App,
    ) -> Self {
        let words = editor.update(cx, |state, cx| {
            // Hidden lines are folded away.
            state.set_folding(true, w, cx);
            state.create_decorations_collection(Vec::new(), cx)
        });
        Self {
            editor,
            side,
            supplied,
            words,
            lost: RefCell::new(Rc::from([])),
            spacers: Default::default(),
            spaces: Default::default(),
            heights: Default::default(),
            laid_out: Default::default(),
            compared: Default::default(),
            beside: Default::default(),
            source: Default::default(),
            busy: Default::default(),
            marked: Default::default(),
            seen: Cell::new([(px(0.), -1.); 2]),
            leads: Default::default(),
            trails: Default::default(),
            told: Default::default(),
            wide: Default::default(),
            gutter: Cell::new(px(28.)),
            lines: Default::default(),
            reviewed: Default::default(),
            hiding: Default::default(),
            parked: Default::default(),
            known: Default::default(),
            heard: Default::default(),
        }
    }

    /// Another tab shows this editor now.
    fn leave(&self, w: &mut Window, cx: &mut App) {
        self.words.clear(cx);
        self.editor.update(cx, |state, cx| {
            state.set_spacer_provider(None, cx);
            state.set_folding(false, w, cx);
            state.refresh(cx);
        });
    }

    /// What the rows of the list need to know about the editor.
    pub(super) fn extra(&self, model: &Model, extra: Extra) -> Extra {
        let spaces = self.spaces.borrow();
        let count = model.side(self.side).len();
        let extra = Extra {
            typed: self.side,
            ..extra
        };
        let own = spaces.iter().find(|space| space.0 == count);
        let own = own.map_or(0, |space| space.1);
        Extra {
            tail: tail(model, &extra).map_or(0, |line| line + own),
            heights: extra
                .wrap
                .is_some()
                .then(|| self.heights.borrow().clone())
                .flatten(),
            spaces: spaces
                .iter()
                .filter(|space| space.0 < count)
                .copied()
                .collect(),
            ..extra
        }
    }

    /// Lines have other rows than before.
    pub(super) fn estimate(&self, heights: Option<Rc<[usize]>>) {
        *self.heights.borrow_mut() = heights;
        self.laid_out.set(None);
    }

    /// The line of the cursor, if it is another one than the last time.
    pub(super) fn moved(&self, cx: &App) -> Option<usize> {
        let line = Some(self.cursor_line(cx));
        line.filter(|_| self.known.replace(line) != line)
    }

    pub(super) fn leads(&self) -> bool {
        self.leads.get()
    }

    /// The list has its place, and the editor goes there.
    pub(super) fn follow_list(&self) {
        self.leads.set(false);
        self.trails.set(true);
    }

    /// Put the cursor at the start of a line that the list goes to.
    pub(super) fn go_to(&self, line: usize, cx: &mut App) {
        self.editor.update(cx, |state, cx| {
            let text = state.text();
            let last = text.lines_len().saturating_sub(1);
            let at = text.line_start_offset(line.min(last));
            state.set_selected_range_with_direction(at..at, false, cx);
        });
        self.trails.set(true);
    }

    pub(super) fn cursor_line(&self, cx: &App) -> usize {
        self.place(cx).line
    }

    /// Where the cursor is.
    fn place(&self, cx: &App) -> Pos {
        let editor = self.editor.read(cx);
        Pos::at(editor.text(), editor.cursor())
    }

    fn put(&self, at: Pos, cx: &mut App) {
        self.editor.update(cx, |state, cx| {
            let at = at.byte(state.text());
            state.set_selected_range_with_direction(at..at, false, cx);
        });
    }

    /// The line with the cursor, and all lines with selected text.
    fn chosen_lines(&self, cx: &App) -> (usize, [usize; 2]) {
        let editor = self.editor.read(cx);
        let [first, last] = select::lines(editor.text(), &editor.selected_range());
        (self.cursor_line(cx).clamp(first, last), [first, last])
    }

    /// The mouse goes down beside the text. A line is selected by its number.
    pub(super) fn number_pressed(&self, state: &State, event: &MouseDownEvent, cx: &mut App) {
        let at = event.position;
        let editor = self.editor.read(cx);
        let text = editor.input_bounds().left() + editor.line_number_width();
        let numbers = state.area(self.side).left()..text;
        let line = state.line_at(self.side, at.y);
        let Some(line) = line.filter(|_| numbers.contains(&at.x)) else {
            return;
        };
        state.select.take_click();
        let last = editor.selections().first().map(|last| select::ends(last).0);
        let from = match last.filter(|_| event.modifiers.shift) {
            Some(anchor) => anchor..anchor,
            None => whole_line(editor.text(), line),
        };
        state.select.drag_lines(self.side, from.clone(), at);
        self.select_lines(&from, line, cx);
    }

    /// Select a line and all of them up to the first one. Returns whether that
    /// changes something.
    pub(super) fn select_lines(&self, from: &Range<usize>, line: usize, cx: &mut App) -> bool {
        self.editor.update(cx, |editor, cx| {
            let next = select::joined(from, &whole_line(editor.text(), line));
            let is_new = editor.selections().as_slice() != [next.clone()];
            if is_new {
                editor.set_selections(vec![next], cx);
            }
            is_new
        })
    }

    fn set_spacers(&self, rows: &Rows, cx: &mut App) {
        let lines = self.editor.read(cx).text().lines_len();
        let next = Spacers::new(rows, &self.spaces.borrow(), lines);
        let mut spacers = self.spacers.borrow_mut();
        if spacers.as_deref() == Some(&next) {
            return;
        }
        let next = Rc::new(next);
        *spacers = Some(next.clone());
        self.editor
            .update(cx, |state, cx| state.set_spacer_provider(Some(next), cx));
    }

    /// Mark the words that changed.
    fn mark(&self, model: &Arc<Model>, empty: bool, ink: Ink, cx: &mut App) {
        let mut marked = self.marked.borrow_mut();
        let colors = [ink.text, ink.edge];
        let same = |last: &(Arc<Model>, _)| Arc::ptr_eq(&last.0, model) && last.1 == colors;
        if marked.as_ref().is_some_and(same) {
            return;
        }
        *marked = Some((model.clone(), colors));
        let text = self.editor.read(cx).text().clone();
        let offset = |spot: Spot| {
            if spot.line >= text.lines_len() {
                return text.len();
            }
            let start = text.line_start_offset(spot.line);
            text.floor_char_boundary((start + spot.column).min(text.len()))
        };
        let words = model.words(self.side).into_iter();
        let words: Vec<_> = words
            .map(|word| offset(word.start)..offset(word.end))
            .collect();
        let style = HighlightStyle {
            background_color: Some(rgba(ink.text).into()),
            underline: (ink.edge != 0).then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(rgba(ink.edge).into()),
                wavy: false,
            }),
            ..Default::default()
        };
        let full = words.iter().filter(|word| !word.is_empty());
        self.words.set(
            full.map(|word| TextDecoration::new(word.clone(), style))
                .collect(),
            cx,
        );
        let lost = words.iter().filter(|word| empty && word.is_empty());
        *self.lost.borrow_mut() = lost.map(|word| word.start).collect();
    }

    fn places(&self, state: &State, cx: &App) -> [Place; 2] {
        let editor = self.editor.read(cx);
        [
            (-editor.scroll_offset().x, -editor.scroll_y_f64()),
            (state.horizontal.get(), state.down()),
        ]
    }

    /// The list and the editor scroll together. Tells whether the list has to
    /// move, which it does in the next frame.
    pub(super) fn settle(&self, state: &State, cx: &mut App) -> bool {
        if self.parked.get() {
            return false;
        }
        let [own, list] = self.places(state, cx);
        let [own_seen, list_seen] = self.seen.get();
        let trails = self.trails.get();
        let waits = trails || self.told.get();
        if self.leads.take() || !waits && differ(own, own_seen) {
            self.seen.set([own, own]);
            if !differ(own, list) {
                return false;
            }
            state.horizontal.set(own.0);
            state.reach.set(own.0);
            state.go_down(own.1);
            return true;
        }
        if trails || differ(list, list_seen) {
            self.seen.set([list, list]);
            self.told.set(true);
            self.editor.update(cx, |state, cx| {
                state.set_scroll_offset(gpui::point(-list.0, px(-list.1 as f32)), cx);
                state.set_scroll_y_f64(-list.1, cx);
            });
        }
        false
    }

    /// The editor has its place in this frame. Tells whether something else
    /// has to follow in the next one.
    fn laid_out(
        &self,
        state: &State,
        area: gpui::Bounds<Pixels>,
        wrap: bool,
        cx: &mut App,
    ) -> bool {
        let editor = self.editor.read(cx);
        let bounds = editor.input_bounds();
        let gutter = bounds.left() - area.left() + editor.line_number_width();
        let resized = self.wide.replace(bounds.size.width) != bounds.size.width;
        let mut again = (self.gutter.replace(gutter) - gutter).abs() > px(0.25);
        if wrap {
            let map = editor.display_map();
            let lines = editor.text().lines_len();
            if map.wrap_row_count() > 0
                && self.laid_out.replace(Some(map.version())) != Some(map.version())
            {
                let rows = |line| {
                    map.buffer_line_to_display_row_range(line)
                        .map_or(1, |rows| rows.len())
                };
                let heights: Rc<[usize]> = (0..lines).map(rows).collect();
                let mut last = self.heights.borrow_mut();
                if last.as_ref() != Some(&heights) {
                    *last = Some(heights);
                    again = true;
                }
            }
        }
        if self.parked.get() {
            return again;
        }
        let own = self.places(state, cx)[0];
        if self.trails.take() {
            self.seen.set([own; 2]);
        }
        if self.told.take() || resized {
            // Its lines can be shorter than those of the other side, which goes on.
            let [mut own_seen, list] = self.seen.get();
            own_seen.0 = own_seen.0.min(own.0);
            self.seen.set([own_seen, list]);
        }
        self.settle(state, cx) || again
    }
}

/// The empty line after the last line end has a row, too, for somebody can
/// type in it.
pub(super) fn tail(model: &Model, extra: &Extra) -> Option<usize> {
    let ends = model.side(extra.typed).ends_line();
    (ends && !hiding::hides_end(model, extra)).then_some(1)
}

impl State {
    /// How much of the lines is above the upper edge of the editor.
    pub(super) fn down(&self) -> f64 {
        match &*self.outer.borrow() {
            Some(outer) => outer.down,
            None => f64::from(f32::from(-self.scroll.0.borrow().base_handle.offset().y)),
        }
    }

    pub(super) fn go_down(&self, down: f64) {
        if let Some(outer) = &*self.outer.borrow() {
            return (outer.scroll)(down - outer.down);
        }
        let scroll = self.scroll.0.borrow();
        let x = scroll.base_handle.offset().x;
        let to = gpui::point(x, px(-down as f32));
        scroll.base_handle.set_offset(to);
    }

    /// Go on from a line of a side.
    fn aim(&self, side: Side, line: usize, next: bool) {
        let model = self.model();
        let changes = &model.changes;
        let count = changes.len();
        if count == 0 {
            return;
        }
        let current = if next {
            changes.partition_point(|change| change.on(side).start <= line) + count - 1
        } else {
            changes.partition_point(|change| {
                let lines = change.on(side);
                lines.end.max(lines.start + 1) <= line
            })
        };
        self.current.set(current % count);
    }

    /// The cursor of the editor went to another line.
    fn enter(&self, side: Side, line: usize, chooses: bool) {
        let layout = self.layout();
        let model = self.model();
        let row = model.side_row(side, line, layout);
        let change = row.and_then(|row| Some((row, model.change_at(row, layout)?)));
        if let Some((_, change)) = change {
            self.current.set(change);
        }
        self.selected
            .set(change.map(|(row, _)| row).filter(|_| chooses));
        self.select.rows.take();
    }

    /// The line of a side at a height in the window.
    fn line_at(&self, side: Side, y: Pixels) -> Option<usize> {
        let index = self.index_at(y);
        let rows = self.rows.borrow();
        let index = (index >= 0. && (index as usize) < rows.len()).then_some(index as usize)?;
        self.line_of(side, &rows, index)
    }

    fn index_at(&self, y: Pixels) -> f32 {
        let scrolled = self.scroll.0.borrow().base_handle.offset().y;
        ((y - self.origin.get().y - scrolled) / px(self.tall())).floor()
    }

    /// The last line of a side down to this place, or the first one.
    pub(super) fn line_near(&self, side: Side, y: Pixels) -> Option<usize> {
        let rows = self.rows.borrow();
        let last = rows.len().checked_sub(1)?;
        let index = (self.index_at(y).max(0.) as usize).min(last);
        let mut near = (0..=index).rev().chain(index + 1..=last);
        near.find_map(|index| self.line_of(side, &rows, index))
    }

    fn line_of(&self, side: Side, rows: &Rows, index: usize) -> Option<usize> {
        let (model, layout) = (self.model(), self.layout());
        match rows.item(index) {
            rows::Item::Line { row, .. } => {
                line::sides(layout, &model.row(row, layout))[side.index()]
            }
            rows::Item::Tail(_) => Some(model.side(side).len()),
            _ => None,
        }
    }
}

impl DiffEditor {
    /// Whether an editor shows one of the texts.
    pub(in crate::workbench) fn is_live(&self) -> bool {
        self.right.is_some()
    }

    /// The side with the editor.
    pub(super) fn typed_side(&self) -> Option<Side> {
        self.right.as_ref().map(|right| right.side)
    }

    pub(super) fn right_on(&self, side: Side) -> Option<&Rc<Right>> {
        self.right.as_ref().filter(|right| right.side == side)
    }

    /// Whether an extension keeps the modified file, and its text has an
    /// editor here.
    pub(super) fn is_supplied(&self) -> bool {
        self.right_on(Side::New).is_some_and(|right| right.supplied)
    }

    /// Whether the modified text has an editor.
    pub(in crate::workbench) fn types_modified(&self) -> bool {
        self.right_on(Side::New).is_some()
    }

    /// An editor has no room for words of the original in its lines.
    pub(super) fn fitting(&self, mut options: Options) -> Options {
        options.rules.inline &= !self.is_live();
        options
    }

    /// The editor stays with another comparison of the same file, and so does
    /// what is known about the other side.
    pub(super) fn pass_right(&mut self, next: &mut Self) {
        let Some(right) = self.right.take() else {
            return;
        };
        let other = right.side.other();
        if same_text(&self.state, &next.state, other) {
            next.known = std::mem::take(&mut self.known);
            next.subjects = std::mem::take(&mut self.subjects);
            next.texts = self.texts.take();
            let other = other.index();
            next.state.colors[other].swap(&self.state.colors[other]);
            next.state.brackets[other].swap(&self.state.brackets[other]);
        }
        right.estimate(None);
        right.lines.set(None);
        right.leads.set(true);
        next.right = Some(right);
    }

    /// The place of the first change for a cursor.
    fn first_place(&self, side: Side) -> Pos {
        if let Some(at) = self.state.cursors[side.index()].get() {
            return at;
        }
        let model = self.state.model();
        let change = model.changes.get(self.state.current.get());
        Pos {
            line: change.map_or(0, |change| change.on(side).start),
            character: 0,
        }
    }

    /// Moved code asks the comparison where the cursor is.
    pub(super) fn follow_editor(&self, cx: &App) {
        if let Some(right) = &self.right {
            self.state.cursors[right.side.index()].set(Some(right.place(cx)));
        }
    }

    /// The cursor of the other side goes beside the one of this side.
    pub(super) fn meet(&self, side: Side, cx: &mut App) {
        let (state, other) = (&self.state, side.other());
        let at = match self.right_on(side) {
            Some(right) => Some(right.place(cx)),
            None => state.cursors[side.index()].get(),
        };
        let Some(at) = at.and_then(|at| state.across(side, at)) else {
            return;
        };
        state.cursors[other.index()].set(Some(at));
        if let Some(right) = self.right_on(other) {
            right.put(at, cx);
        } else if let Some(doc) = self.text(other) {
            let offset = at.byte(doc.editor.read(cx).text());
            self.set_cursor(other, offset, cx);
        }
    }

    /// The change that a command goes to depends on the cursor.
    pub(super) fn aim(&self, next: bool, cx: &App) {
        let side = self.state.side.get();
        if let Some(right) = self.right_on(side) {
            self.state.aim(side, right.cursor_line(cx), next);
        }
    }

    /// Put the editor beside the lines of the list, as they are now.
    pub(super) fn fit_right(&self, rows: &Rows, style: &Style, cx: &mut App) {
        let Some(right) = &self.right else { return };
        right.set_folds(rows, cx);
        right.set_spacers(rows, cx);
        let model = self.state.model();
        right.mark(&model, style.empty_marks, style.inks.of(right.side), cx);
    }

    /// The editor for a text, on top of the list.
    pub(super) fn right_layer(
        &self,
        workbench: &Workbench,
        listed: bool,
        style: &Style,
        cx: &mut Context<Workbench>,
    ) -> Option<AnyElement> {
        let right = self.right.clone()?;
        let split = style.layout == Layout::Split;
        let room = ROOM[usize::from(!split)];
        let side = right.side;
        let width = style.text_widths(self.state.width.get())[side.index()].into();
        // The buttons of extensions are at the end of the original.
        let tools = match side {
            Side::Old => self.state.tools.get(),
            Side::New => style.tools,
        };
        let numbers = match split {
            true => style.gutter,
            false => style.old_gutter + style.gutter,
        };
        // Its own gutter would be in the way of the buttons beside the text.
        let gutter = right.gutter.get();
        let edge = gutter.min(px(EDGE));
        let layer = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(numbers + px(line::SIGN) - edge)
            .right(px(room) + tools);
        let (before, after, target) = (right.clone(), right.clone(), right.editor.clone());
        let states = [self.state.clone(), self.state.clone(), self.state.clone()];
        let [first, last, rows] = states;
        let (wrap, version) = (style.wrap, self.version);
        let lost = right.clone();
        let ink = style.inks.of(side);
        let color = if ink.text == 0 { ink.edge } else { ink.text };
        // The list has the scroll bar, so there is no track in the editor.
        let text = div().absolute().inset_0().right(-Scrollbar::width());
        let text = text.child(workbench.right_text(&right.editor, width, cx)?);
        let layer = workbench.keys_over_hidden(&right.editor, layer, cx);
        let layer = layer
            .overflow_hidden()
            // A click has to know whose text it hits before the editor.
            .capture_any_mouse_down(cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                if rows.hit(event.position).is_some() {
                    // The removed lines in one column.
                    app.comparison_pressed(version, event, w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                } else {
                    app.right_pressed(version, w, cx);
                }
            }))
            // The comparison leaves this click alone.
            .on_any_mouse_down(move |_, w, cx| {
                w.prevent_default();
                if listed {
                    cx.stop_propagation();
                }
            })
            .capture_any_mouse_up(cx.listener(move |app, _, w, cx| {
                app.right_released(&target, w, cx);
            }));
        let inner = div().absolute().inset_0().left(edge - gutter);
        let inner = inner
            .child(
                canvas(
                    move |_, _, cx| {
                        before.fold(cx);
                        before.settle(&first, cx);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_0(),
            )
            .child(text)
            .child(
                canvas(
                    move |area, w, cx| {
                        if after.laid_out(&last, area, wrap, cx) {
                            w.request_animation_frame();
                        }
                    },
                    move |area, _, w, cx| lost.paint_lost(area, color, w, cx),
                )
                .absolute()
                .inset_0(),
            );
        let layer = layer.child(inner);
        let pane = |layer| div().relative().h_full().child(layer);
        let layer = match (split, side) {
            (true, Side::Old) => style.over(pane(layer), div(), div()),
            (true, Side::New) => style.over(div(), div(), pane(layer)),
            (false, _) => layer,
        };
        Some(layer.into_any_element())
    }
}

/// A line with its end. There is none after the last one.
fn whole_line(text: &Rope, line: usize) -> Range<usize> {
    let line = line.min(text.lines_len().saturating_sub(1));
    text.line_start_offset(line)..select::next_line(text, line)
}

impl Right {
    /// Thin lines where only the other side has something.
    fn paint_lost(&self, area: gpui::Bounds<Pixels>, color: u32, w: &mut Window, cx: &App) {
        let lost = self.lost.borrow();
        let state = self.editor.read(cx);
        let Some(shown) = state.visible_row_range().filter(|_| !lost.is_empty()) else {
            return;
        };
        let map = state.display_map();
        let line = |row| {
            state
                .text()
                .line_start_offset(map.display_row_to_buffer_line(row))
        };
        let start = lost.partition_point(|at| *at < line(shown.start));
        let mask = gpui::ContentMask { bounds: area };
        w.with_content_mask(Some(mask), |w| {
            for &at in &lost[start..] {
                let Some(letter) = state.range_to_bounds(&(at..at)) else {
                    break;
                };
                let size = gpui::size(px(EMPTY), letter.size.height - px(4.));
                let origin = letter.origin + gpui::point(px(-1.), px(2.));
                let bar = gpui::Bounds::new(origin, size);
                w.paint_quad(gpui::fill(bar, rgba(color)));
            }
        });
    }
}

impl Workbench {
    /// The tab that the strip shows as the active one. The user can be in an
    /// editor inside of it.
    pub(in crate::workbench) fn front_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.front_index())
    }

    pub(in crate::workbench) fn front_index(&self) -> usize {
        self.groups.outer(self.active)
    }

    /// Whether a tab or the editor inside of it has unsaved changes.
    pub(in crate::workbench) fn has_changes(&self, ix: usize) -> bool {
        let listed = |tab: &Tab| matches!(tab, Tab::Changes(page) if self.list_unsaved(page));
        self.has_own_changes(ix) || listed(&self.tabs[ix])
    }

    /// The same without the other files of a list, which stay when it closes.
    pub(in crate::workbench) fn has_own_changes(&self, ix: usize) -> bool {
        let mut inside = self.groups.inside(ix);
        self.tabs[ix].dirty() || inside.any(|ix| self.tabs[ix].dirty())
    }

    /// The text would be gone with its comparison.
    pub(in crate::workbench) fn unsaved_inside(&self, inner: usize) -> bool {
        self.tabs[inner].dirty() && self.sibling_view(inner).is_none()
    }

    fn seat(&self, ix: usize) -> Option<Seat> {
        match self.tabs.get(ix)? {
            Tab::Diff(_, id) => Some(Seat::Tab(*id)),
            Tab::Changes(page) => Some(Seat::List(page.id)),
            _ => None,
        }
    }

    pub(super) fn seat_index(&self, seat: Seat) -> Option<usize> {
        (0..self.tabs.len()).find(|&ix| self.seat(ix) == Some(seat))
    }

    /// The comparison of a tab that has an editor, or that can get one.
    pub(super) fn seated(&self, ix: usize) -> Option<&DiffEditor> {
        match self.tabs.get(ix)? {
            Tab::Diff(diff, _) => Some(diff),
            Tab::Changes(page) => page.list.live(),
            _ => None,
        }
    }

    fn seated_mut(&mut self, ix: usize) -> Option<&mut DiffEditor> {
        match self.tabs.get_mut(ix)? {
            Tab::Diff(diff, _) => Some(diff),
            Tab::Changes(page) => page.list.live_mut(),
            _ => None,
        }
    }

    /// Whether the user works with the side of a tab that has an editor.
    fn types_in(&self, ix: usize) -> bool {
        match self.tabs.get(ix) {
            Some(Tab::Diff(diff, _)) => {
                let typed = self.typed_in(diff).map_or(Side::New, |(side, _)| side);
                diff.state.side.get() == typed
            }
            Some(Tab::Changes(page)) => page.list.types(),
            _ => false,
        }
    }

    /// The comparison around an editor.
    pub(super) fn around(&self, editor: &Entity<EditorState>) -> Option<&DiffEditor> {
        let mut rights = self.rights.0.iter();
        let (seat, _) = rights.find(|(_, right)| right.editor == *editor)?;
        self.seated(self.seat_index(*seat)?)
    }

    /// The modified text of a comparison, also if it is in an editor.
    pub(in crate::workbench) fn modified_doc<'a>(
        &'a self,
        diff: &'a DiffEditor,
    ) -> Option<&'a Document> {
        self.side_doc(diff, Side::New)
    }

    /// The same for each side.
    pub(super) fn side_doc<'a>(&'a self, diff: &'a DiffEditor, side: Side) -> Option<&'a Document> {
        let Some(right) = diff.right_on(side) else {
            return diff.text(side);
        };
        let mut tabs = self.tabs.iter();
        self.text_of(tabs.position(|tab| tab.editor() == Some(&right.editor))?)
    }

    /// How an editor inside of a comparison has to look.
    pub(in crate::workbench) fn fit_of(&self, editor: &Entity<EditorState>) -> Option<Fit> {
        let state = &self.around(editor)?.state;
        let options = state.options.get();
        Some(Fit {
            font: state.font.borrow().clone(),
            size: options.size,
            line: options.tall,
            wrap: options.wrap,
            lenses: options.lenses,
            after: state.after.get(),
        })
    }

    /// Whether the line of the cursor has the color of a change already.
    pub(in crate::workbench) fn in_change(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        let Some(diff) = self.around(editor) else {
            return false;
        };
        let editor = editor.read(cx);
        let line = Pos::at(editor.text(), editor.cursor()).line;
        let (model, layout) = (diff.state.model(), diff.state.layout());
        let side = diff.typed_side().unwrap_or_default();
        let row = model.side_row(side, line, layout);
        row.is_some_and(|row| model.change_at(row, layout).is_some())
    }

    /// The file whose text can be edited in this comparison.
    pub(super) fn edited_path(&self, diff: &DiffEditor) -> Option<PathBuf> {
        self.typed_in(diff).map(|(_, path)| path)
    }

    /// The side that has an editor, or gets one, and its file. It is the one
    /// where the user is, if its text can change, and else the other one.
    pub(super) fn typed_in(&self, diff: &DiffEditor) -> Option<(Side, PathBuf)> {
        #[cfg(feature = "smoke")]
        if self.rights.1 {
            return None;
        }
        // The cells of a notebook, or its text beside them, cannot change here.
        if diff.cells.is_some()
            || diff.as_text
            || diff.state.model.borrow().limited
            || self.compared_type(diff).is_some()
        {
            return None;
        }
        let (state, now) = (&diff.state, diff.typed_side());
        // The mouse finishes what it does before an editor takes the place of
        // the text, and the viewer has a line of its own.
        let waits = state.select.holds() || state.viewer.is_open();
        let chosen = (!waits).then(|| state.side.get());
        let sides = [chosen, now, Some(Side::New)].into_iter().flatten();
        let mut sides = sides.map(|side| Some((side, self.side_file(diff, side)?)));
        sides.find_map(|side| side)
    }

    /// The file of a side whose text can change here.
    fn side_file(&self, diff: &DiffEditor, side: Side) -> Option<PathBuf> {
        if diff.state.stuck[side.index()].get() {
            return None;
        }
        if side == Side::New && self.has_supplied(diff) {
            return Some(PathBuf::from(&diff.modified));
        }
        let writable = match side {
            // One column has no place for its editor, and neither has a list.
            Side::Old => {
                diff.original_writable()
                    && diff.state.layout() == Layout::Split
                    && self.listed(diff.version).is_none()
            }
            Side::New => diff.writable(),
        };
        let path = diff.side_path(side).filter(|_| writable)?;
        // Its cells can have changes that the text of the file doesn't have.
        if self.notebook_index(&path).is_some() {
            return None;
        }
        let is_text = |ix: usize| matches!(self.tabs[ix], Tab::Doc(_));
        self.index(&path).is_none_or(is_text).then_some(path)
    }

    /// Whether the right side is a text of an extension that has its editor in
    /// here, or gets it. Such a text has only one editor.
    fn has_supplied(&self, diff: &DiffEditor) -> bool {
        match self.supplied_index(&diff.modified) {
            Some(ix) => {
                let around = &self.tabs[self.groups.outer(ix)];
                matches!(around, Tab::Diff(around, _) if around.version == diff.version)
            }
            None => diff.lent.borrow().is_some(),
        }
    }

    pub(super) fn supplied_index(&self, uri: &str) -> Option<usize> {
        let is_it = |tab: &Tab| matches!(tab, Tab::Virtual(doc) if doc.uri == uri);
        self.tabs.iter().position(is_it)
    }

    /// The editor goes into a comparison in the background at once, since the
    /// extension can change its text from now on.
    pub(in crate::workbench) fn settle_lent(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(seat) = self.seat(ix) {
            self.sync_right(seat, w, cx);
        }
        if let Some(diff) = self.seated(ix) {
            diff.lent.take();
        }
    }

    /// The text of an extension leaves the comparison that it is in, if any.
    /// Returns its place among the tabs.
    pub(in crate::workbench) fn take_supplied_out(
        &mut self,
        inner: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let outer = self.groups.outer(inner);
        if outer != inner && matches!(self.tabs[outer], Tab::Diff(..)) {
            let seat = self.seat(outer);
            self.groups.take_outside(inner);
            if let Some(seat) = seat {
                self.renew_sides(seat, w, cx);
            }
        }
        inner
    }

    /// The path of the editor inside of a comparison, or its address.
    fn key_inside(&self, inner: usize) -> Option<&Path> {
        let tab = &self.tabs[inner];
        tab.path().or_else(|| match tab {
            Tab::Virtual(doc) => Some(Path::new(&doc.uri)),
            _ => None,
        })
    }

    /// The text of the editor inside of a comparison.
    fn text_inside(&self, inner: usize) -> Option<&Document> {
        match &self.tabs[inner] {
            Tab::Virtual(doc) => Some(doc),
            _ => self.tabs[self.model_index(inner)?].doc(),
        }
    }

    /// Where the user goes with this tab: into the editor of a comparison,
    /// unless they work with its other side.
    pub(in crate::workbench) fn entrance(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Some(seat) = self.seat(ix) else {
            return self.page_entrance(ix).unwrap_or(ix);
        };
        let types = self.types_in(ix);
        self.groups.position_new(ix, self.tabs.len());
        self.groups.sync_background(self.tabs.len());
        self.sync_right(seat, w, cx);
        let Some(ix) = self.seat_index(seat) else {
            return ix;
        };
        let inner = self.groups.inner(ix).filter(|_| types);
        // The editor can be for another file of the list.
        inner.filter(|_| self.types_in(ix)).unwrap_or(ix)
    }

    /// The user is in the editor of a comparison, wherever they come from.
    pub(in crate::workbench) fn choose_side(&self, ix: usize) {
        let outer = self.groups.outer(ix);
        if outer == ix {
            return;
        }
        self.choose_custom_side(ix);
        if let Some(diff) = self.seated(outer) {
            diff.state.side.set(self.side_inside(diff, ix));
        }
        if let Some(Tab::Changes(page)) = self.tabs.get(outer) {
            page.list.enter_live();
        }
    }

    /// Which side of a comparison this editor inside of it has.
    fn side_inside(&self, diff: &DiffEditor, inner: usize) -> Side {
        let path = self.tabs[inner].path();
        let is_original = path.is_some()
            && diff.original_writable()
            && path == diff.side_path(Side::Old).as_deref();
        if is_original { Side::Old } else { Side::New }
    }

    /// The editor of a comparison goes to its modified side. Returns the
    /// version that it has now.
    pub(super) fn type_modified(
        &mut self,
        version: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        let ix = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Diff(diff, _) if diff.version == version));
        let is_original = |diff: &DiffEditor| diff.right_on(Side::Old).is_some();
        let (Some(ix), Some(seat)) = (ix, ix.and_then(|ix| self.seat(ix))) else {
            return version;
        };
        let Some(diff) = self.seated(ix).filter(|diff| is_original(diff)) else {
            return version;
        };
        if self.side_file(diff, Side::New).is_none() {
            return version;
        }
        diff.state.side.set(Side::New);
        self.sync_right(seat, w, cx);
        let ix = self.seat_index(seat);
        let diff = ix.and_then(|ix| self.seated(ix));
        diff.map_or(version, |diff| diff.version)
    }

    /// What the editors of comparisons have between their lines.
    pub(in crate::workbench) fn sync_right_spaces(&self, cx: &App) {
        for right in self.rights.0.values() {
            let next = self.editor_gaps(&right.editor, cx);
            right.spaces.replace(next);
        }
    }

    pub(super) fn diff_index(&self, id: u64) -> Option<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|tab| matches!(tab, Tab::Diff(_, own) if *own == id))
    }

    /// Another editor is in front, and a list of files that has the keyboard
    /// keeps it.
    fn activate_below_list(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let list = self.focused_contents(w);
        let list = list.map(|page| page.contents.focus.clone());
        self.activate(ix, w, cx);
        if let Some(list) = list {
            w.focus(&list, cx);
        }
    }

    /// Keep the editors of the comparisons on the screen in line with them.
    pub(in crate::workbench) fn sync_right_sides(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.groups.sync_background(self.tabs.len());
        let shown = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        let shown = shown.filter_map(|ix| self.seat(ix));
        for seat in shown.collect::<Vec<_>>() {
            self.sync_right(seat, w, cx);
        }
        if self.misses_editor() {
            // The editor came after the tab.
            cx.defer_here(w, |app, w, cx| {
                if app.misses_editor() {
                    app.activate_below_list(app.front_index(), w, cx);
                }
            });
        }
        let mut rights = std::mem::take(&mut self.rights.0);
        rights.retain(|seat, right| {
            let inner = self.seat_index(*seat).and_then(|ix| self.groups.inner(ix));
            let editor = inner.and_then(|inner| self.tabs[inner].editor());
            let stays = editor == Some(&right.editor);
            if !stays {
                right.leave(w, cx);
            }
            stays
        });
        self.rights.0 = rights;
    }

    /// Whether the user is not where the keyboard goes in the tab in front.
    pub(super) fn misses_editor(&self) -> bool {
        let front = self.front_index();
        let Some(inner) = self.groups.inner(front) else {
            return false;
        };
        let types = self.types_in(front);
        let leaves = matches!(self.tabs[front], Tab::Changes(_)) && !types;
        types && self.active == front || leaves && self.active == inner
    }

    pub(super) fn sync_right(&mut self, seat: Seat, w: &mut Window, cx: &mut Context<Self>) {
        if let Seat::List(id) = seat {
            self.sync_live(id, w, cx);
        }
        let Some(mut ix) = self.seat_index(seat) else {
            return;
        };
        if let Tab::Diff(diff, id) = &self.tabs[ix]
            && diff.is_waiting()
        {
            return self.read_kept(*id, w, cx);
        }
        let typed = self.seated(ix).and_then(|diff| self.typed_in(diff));
        let path = typed.as_ref().map(|(_, path)| path.as_path());
        if let Some(inner) = self.groups.inner(ix)
            && (path.is_none() || self.key_inside(inner) != path)
        {
            match typed.clone().filter(|_| self.turns(ix, inner)) {
                Some(to) => self.turn_right(seat, to, w, cx),
                None => self.release_right(seat, w, cx),
            }
            let Some(now) = self.seat_index(seat) else {
                return;
            };
            ix = now;
        }
        if self.groups.inner(ix).is_none()
            && let Some(to) = typed
            && self.seated(ix).is_some()
        {
            self.attach_right(ix, to, w, cx);
        }
        self.follow_right(ix, w, cx);
    }

    /// Whether the editor inside of a tab has the other side of the same
    /// comparison.
    fn turns(&self, ix: usize, inner: usize) -> bool {
        let Some(Tab::Diff(diff, _)) = self.tabs.get(ix) else {
            return false;
        };
        let key = self.key_inside(inner);
        let is_mine = |side| diff.side_path(side).as_deref() == key;
        let is_supplied = key == Some(Path::new(&diff.modified));
        let is_one = is_supplied || Side::BOTH.into_iter().any(is_mine);
        key.is_some() && diff.original_writable() && is_one
    }

    /// The user goes to the other side. The editor that they leave stays
    /// inside with its changes and their Undo.
    fn turn_right(
        &mut self,
        seat: Seat,
        (side, path): (Side, PathBuf),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.seat_index(seat) else {
            return;
        };
        let was_active = self.groups.inner(ix) == Some(self.active);
        if let Some(diff) = self.seated(ix)
            && was_active
            && diff.state.side.get() != side
        {
            // One column has no place for the editor that somebody was in.
            diff.meet(side.other(), cx);
            diff.state.side.set(side);
        }
        let mut inside = self.groups.inside(ix);
        let known = inside.find(|&own| self.key_inside(own) == Some(&*path));
        drop(inside);
        match known {
            Some(own) => {
                let (at, chosen) = self.chosen_on(ix, side, cx);
                self.groups.lead_inside(own);
                self.choose_again(own, at, chosen, cx);
            }
            None => self.attach_right(ix, (side, path), w, cx),
        }
        if was_active {
            self.active = ix;
        }
        self.renew_sides(seat, w, cx);
    }

    /// The place of a cursor in a side, and what was chosen while its text was
    /// only to be read.
    fn chosen_on(&self, ix: usize, side: Side, cx: &App) -> (Pos, Option<Chosen>) {
        let Some(diff) = self.seated(ix) else {
            return Default::default();
        };
        let chosen = diff.text(side).map(|doc| {
            let last = doc.editor.read(cx);
            (last.text().len(), last.selections())
        });
        (diff.first_place(side), chosen)
    }

    fn choose_again(
        &mut self,
        own: usize,
        at: Pos,
        chosen: Option<Chosen>,
        cx: &mut Context<Self>,
    ) {
        self.set_selection(own, at, at, cx);
        if let Some((length, chosen)) = chosen
            && let Some(editor) = self.tabs[own].editor()
            && editor.read(cx).text().len() == length
        {
            editor.update(cx, |state, cx| state.set_selections(chosen, cx));
        }
    }

    /// Open the file inside of its comparison. A side whose file can't be read
    /// is only to be read.
    fn attach_right(
        &mut self,
        ix: usize,
        (side, path): (Side, PathBuf),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (at, chosen) = self.chosen_on(ix, side, cx);
        let Some(diff) = self.seated(ix) else {
            return;
        };
        let lent = diff.lent.take().filter(|_| side == Side::New);
        let own = match (lent, self.index(&path)) {
            (Some(text), _) => self.add_provider_tab(*text, w, cx),
            (None, Some(open)) => self.add_linked_view(open, w, cx),
            (None, None) => {
                // It has to be the text that is on the screen already.
                let known = match side {
                    Side::Old => self.comparison_encoding(&path),
                    Side::New => diff.encoding.fallback(),
                };
                let fallback = match known {
                    Encoding::Utf8 => self.settings.default_encoding(Some(&path)).encoding,
                    known => known,
                };
                let Ok(file) = document::read_as(&path, None, fallback) else {
                    return diff.state.stuck[side.index()].set(true);
                };
                let own = self.add_doc(Some(path), file, w, cx);
                if let Some(doc) = self.tabs[own].doc() {
                    self.send(doc.snapshot(false));
                }
                own
            }
        };
        // Another one can be there with the text of the other side.
        self.groups.put_side(own, ix, true);
        self.choose_again(own, at, chosen, cx);
    }

    /// The comparison is only to be read from now on. Changes that are not
    /// saved get a tab of their own.
    pub(in crate::workbench) fn release_right(
        &mut self,
        seat: Seat,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut was_active = false;
        // There are two after the user has typed in both sides.
        while let Some(ix) = self.seat_index(seat)
            && let Some(inner) = self.groups.inner(ix)
        {
            let sides = self.seated(ix).map(|diff| {
                let original = diff.original_writable().then(|| diff.side_path(Side::Old));
                [diff.modified_path(), original.flatten()]
            });
            let path = self.tabs[inner].path();
            let is_mine = |side: &Option<PathBuf>| side.as_deref() == path;
            // A file can leave a list.
            let same =
                matches!(seat, Seat::List(_)) || sides.is_some_and(|s| s.iter().any(is_mine));
            was_active |= self.active == inner;
            if self.unsaved_inside(inner) || !same {
                self.groups.take_outside(inner);
            } else {
                self.discard_tab(inner, w, cx);
                if self.active != super::super::NO_EDITOR && self.active > inner {
                    self.active -= 1;
                }
            }
        }
        self.renew_sides(seat, w, cx);
        if was_active && let Some(ix) = self.seat_index(seat) {
            self.active = ix;
            cx.defer_here(w, move |app, w, cx| {
                if let Some(ix) = app.seat_index(seat).filter(|ix| *ix == app.active) {
                    app.activate_below_list(ix, w, cx);
                }
            });
        }
    }

    /// Another side can be typed in, or none.
    fn renew_sides(&mut self, seat: Seat, w: &mut Window, cx: &mut Context<Self>) {
        self.version += 1;
        let version = self.version;
        let Some(ix) = self.seat_index(seat) else {
            return;
        };
        if let Some(diff) = self.seated_mut(ix) {
            // A version always means the same text to extensions.
            diff.version = version;
            diff.right = None;
            diff.texts = None;
            diff.known = [None, None];
        }
        if let Tab::Changes(page) = &self.tabs[ix] {
            page.list.live.set(None);
        }
        if self.has_side_reviews(version, false) || self.has_side_reviews(version, true) {
            // Its discussions stay where they are.
            self.make_compared_texts(version, w, cx);
        }
    }

    /// Compare the text again when it has changed.
    fn follow_right(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(inner) = self.groups.inner(ix) else {
            return;
        };
        let (Some(seat), Some(diff)) = (self.seat(ix), self.seated(ix)) else {
            return;
        };
        let version = diff.version;
        let side = self.side_inside(diff, inner);
        let Some(editor) = self.tabs[inner].editor().cloned() else {
            return;
        };
        let right = match self.rights.0.get(&seat) {
            Some(right) if right.editor == editor && right.side == side => right.clone(),
            last => {
                // A list of files stays where it is, and so do both sides when
                // the editor goes to the other one.
                let stays = last.is_some() || side == Side::Old || matches!(seat, Seat::List(_));
                if let Some(last) = last {
                    last.leave(w, cx);
                }
                let supplied = matches!(self.tabs[inner], Tab::Virtual(_));
                let right = Rc::new(Right::new(editor, (side, supplied), w, cx));
                right.trails.set(stays);
                self.rights.0.insert(seat, right.clone());
                right
            }
        };
        if let Some(diff) = self.seated_mut(ix)
            && diff.right.replace(right.clone()).is_none()
            && right.compared.get().is_some()
        {
            // Another comparison of the same file goes on at the same place.
            right.leads.set(true);
        }
        let is_front = self.active == inner;
        let Some(doc) = self.text_inside(inner) else {
            return;
        };
        let Some(diff) = self.seated(ix) else {
            return;
        };
        let state = &diff.state;
        let now = (doc.version, !doc.dirty());
        let known = right.source.borrow().clone();
        let is_known = known.is_some_and(|source| Arc::ptr_eq(&source, state.shared(side)));
        // The other side follows its file, too, while that is open.
        let beside = self.doc_beside(diff, side);
        let beside_now = beside.map(|doc| (doc.version, !doc.dirty()));
        let is_known = is_known && (beside.is_none() || right.beside.get() == beside_now);
        if !(is_known && right.compared.get() == Some(now)) {
            let mut texts = [None, None];
            let other = side.other();
            for (side, doc) in [(side, Some(doc)), (other, beside)] {
                let text = doc.map(current_text);
                let text = text.filter(|text| state.source(side).text != *text);
                texts[side.index()] = text.map(str::to_owned);
            }
            if texts.iter().all(Option::is_none) {
                right.compared.set(Some(now));
                right.beside.set(beside_now);
                *right.source.borrow_mut() = Some(state.shared(side).clone());
            } else if !right.busy.get() {
                self.compare_right(seat, version, (now, beside_now), texts, &right, cx);
            }
        } else if is_front && !state.viewer.is_open() {
            // The viewer has its own line.
            let chosen = right.chosen_lines(cx);
            if right.lines.replace(Some(chosen)) != Some(chosen) {
                let (line, lines) = chosen;
                let has_git = diff.has_parts();
                state.enter(side, line, has_git);
                if has_git && lines[0] < lines[1] {
                    state.choose_lines(side, lines);
                }
            }
        }
        if !is_front {
            // The lines of the other side can be chosen by now.
            right.lines.set(None);
        }
        let heard = Some((now.0, right.editor.read(cx).cursor()));
        let last = right.heard.replace(heard);
        if right.parked.get() && is_front && last.is_some() && last != heard {
            // Nobody types where they can't see it.
            self.bring_cursor(version, side, Pos::default());
        }
        self.reveal_cursors(ix, &right, now, cx);
        self.review_right(ix, cx);
    }

    /// The document of the side without an editor. Its text can change in
    /// another tab, or in the editor that the user has left.
    fn doc_beside(&self, diff: &DiffEditor, side: Side) -> Option<&Document> {
        if !diff.original_writable() || self.listed(diff.version).is_some() {
            return None;
        }
        let ix = self.index(&diff.side_path(side.other())?)?;
        self.tabs[ix].doc()
    }

    fn compare_right(
        &mut self,
        seat: Seat,
        version: u64,
        (now, beside): (Compared, Option<Compared>),
        texts: [Option<String>; 2],
        right: &Rc<Right>,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let options = diff.fitting(self.diff_options(&diff.modified));
        let (state, rules) = (&diff.state, options.rules);
        let sides = [state.old.clone(), state.new.clone()];
        let work = cx.background_spawn(async move {
            let mut sides = sides.into_iter().zip(texts);
            let mut next = || {
                let (last, text) = sides.next()?;
                Some(text.map_or(last, |text| Arc::new(Source::new(text))))
            };
            let (old, new) = (next()?, next()?);
            Some(Model::with(old, new, rules))
        });
        right.beside.set(beside);
        match cx.foreground_executor().block_with_timeout(PATIENCE, work) {
            Ok(model) => self.right_compared(seat, now, model, right),
            Err(work) => {
                right.busy.set(true);
                let right = right.clone();
                cx.spawn(async move |this, cx| {
                    let model = work.await;
                    right.busy.set(false);
                    let _ = this.update(cx, |app, cx| {
                        let ix = app.seat_index(seat);
                        let inner = ix.and_then(|ix| app.groups.inner(ix));
                        let inner =
                            inner.filter(|&ix| app.tabs[ix].editor() == Some(&right.editor));
                        let doc = inner.and_then(|ix| app.text_inside(ix));
                        // The next frame starts again if the text went on.
                        if doc.is_some_and(|doc| (doc.version, !doc.dirty()) == now) {
                            app.right_compared(seat, now, model, &right);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn right_compared(
        &mut self,
        seat: Seat,
        now: Compared,
        model: Option<Model>,
        right: &Rc<Right>,
    ) {
        let newer = self.version + 1;
        let ix = self.seat_index(seat);
        let diff = ix.and_then(|ix| self.seated_mut(ix));
        let (Some(diff), Some(model)) = (diff, model) else {
            return;
        };
        let mut next = diff.renewed(Prepared(model));
        let other = right.side.other();
        // A version always means the same text to extensions.
        let same = same_text(&diff.state, &next.state, other);
        next.version = if same { diff.version } else { newer };
        next.unsaved = !now.1 && diff.has_parts();
        diff.pass_right(&mut next);
        right.compared.set(Some(now));
        *right.source.borrow_mut() = Some(next.state.shared(right.side).clone());
        *diff = next;
        if !same {
            self.version = newer;
        }
    }

    /// A comparison gets the staged text again. Its other side stays.
    pub(in crate::workbench) fn staged_again(
        &mut self,
        version: u64,
        staged: String,
        cx: &mut Context<Self>,
    ) {
        let is_it = |tab: &Tab| matches!(tab, Tab::Diff(diff, _) if diff.version == version);
        let ix = self.tabs.iter().position(is_it);
        let seat = ix.and_then(|ix| self.seat(ix));
        let right = seat.and_then(|seat| self.rights.0.get(&seat)).cloned();
        let (Some(seat), Some(right)) = (seat, right) else {
            return;
        };
        let (Some(now), Some(diff)) = (right.compared.get(), self.comparison(version)) else {
            return;
        };
        let state = &diff.state;
        let rules = state.options.get().rules;
        let model = Model::with(Arc::new(Source::new(staged)), state.new.clone(), rules);
        self.right_compared(seat, now, Some(model), &right);
        cx.notify();
    }

    /// Git can stage parts of the text. It looks at the file again after that
    /// was saved, and until then it takes the text from the editor.
    fn review_right(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(Tab::Diff(diff, _)) = self.tabs.get_mut(ix) else {
            return;
        };
        let compared = diff.right.as_ref().and_then(|right| right.compared.get());
        if let Some((_, false)) = compared {
            diff.unsaved |= diff.partial.take().is_some();
            return;
        }
        let Some(Tab::Diff(diff, id)) = self.tabs.get(ix) else {
            return;
        };
        let (Some(right), Some((path, false)), None) = (&diff.right, &diff.git, &diff.partial)
        else {
            return;
        };
        let Some((version, true)) = right.compared.get() else {
            return;
        };
        let doc = self.groups.inner(ix).and_then(|ix| self.model_index(ix));
        let doc = doc.and_then(|ix| self.tabs[ix].doc());
        let is_plain = doc.is_some_and(|doc| doc.saved.encoding == Encoding::Utf8);
        if !is_plain || !self.git_may_run() || right.reviewed.get() == Some(version) {
            return;
        }
        let mut changes = self.git.changes.iter();
        let Some(change) = changes.find(|change| !change.staged && change.path == *path) else {
            return;
        };
        right.reviewed.set(Some(version));
        let (change, root) = (change.clone(), self.git_root().to_owned());
        let (id, right) = (*id, right.clone());
        let review = cx.background_spawn(async move { change.partial_review(&root).ok() });
        cx.spawn(async move |this, cx| {
            let review = review.await;
            let _ = this.update(cx, |app, cx| {
                let ix = app.diff_index(id);
                if let Some(Tab::Diff(diff, _)) = ix.map(|ix| &mut app.tabs[ix])
                    && right.compared.get() == Some((version, true))
                    && diff.partial.is_none()
                {
                    diff.enable_partial(review);
                    right.lines.set(None);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The mouse goes down in the editor of a comparison.
    fn right_pressed(&mut self, version: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        diff.state.side.set(diff.typed_side().unwrap_or_default());
        let is_mine = |tab: &Tab| match tab {
            Tab::Diff(diff, _) => diff.version == version,
            Tab::Changes(page) => page.list.comparison(version).is_some(),
            _ => false,
        };
        let Some(ix) = self.tabs.iter().position(is_mine) else {
            return;
        };
        if let Tab::Changes(page) = &self.tabs[ix] {
            page.list.enter(version);
        }
        // A linked view takes over after the mouse went up.
        if let Some(inner) = self.groups.inner(ix)
            && inner != self.active
            && !matches!(self.tabs[inner], Tab::Linked(_))
        {
            self.activate(ix, w, cx);
        }
    }

    /// A linked view takes over after the mouse went up, so that a selection
    /// ends where it began.
    fn right_released(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = editor.clone();
        cx.defer_here(w, move |app, w, cx| {
            let ix = app
                .tabs
                .iter()
                .position(|tab| tab.editor() == Some(&editor));
            if let Some(ix) = ix.filter(|&ix| ix != app.active)
                && matches!(app.tabs[ix], Tab::Linked(_))
                && app.groups.is_inner(ix)
            {
                app.activate(ix, w, cx);
            }
        });
    }

    /// Go to a place in the editor of the comparison in front.
    pub(super) fn reveal_right(&mut self, at: Pos, cx: &mut Context<Self>) -> bool {
        let ix = self.front_index();
        let Some(inner) = self.groups.inner(ix) else {
            return false;
        };
        if let Some(diff) = self.seated(ix) {
            let side = self.side_inside(diff, inner);
            diff.state.side.set(side);
            diff.reveal_in(side == Side::New, at, at, 2);
        }
        self.set_selection(inner, at, at, cx);
        cx.notify();
        true
    }
}

fn same_text(last: &State, next: &State, side: Side) -> bool {
    let (last, next) = (last.shared(side), next.shared(side));
    Arc::ptr_eq(last, next) || last.text == next.text
}

/// The text as Git and the disk have it, if it is saved. All line ends of a
/// comparison count the same.
fn current_text(doc: &Document) -> &str {
    // An extension keeps its files itself.
    if doc.dirty() || doc.path.is_none() {
        return &doc.text;
    }
    let text: &str = &doc.saved.original;
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUTS: [Layout; 2] = [Layout::Split, Layout::Unified];

    fn editor(old: &str, new: &str) -> DiffEditor {
        let prepared = Prepared::new(old.into(), new.into());
        DiffEditor::new("".into(), "a:/a".into(), "b:/a".into(), prepared)
    }

    /// Line 2 is new, two lines are gone before line 4, and line 8 is new.
    fn sample() -> DiffEditor {
        editor(
            "0\n1\n2\nx\ny\n3\n4\n5\n6\n7\n",
            "0\n1\nn\n2\n3\n4\n5\n6\nlast\n7\n",
        )
    }

    #[test]
    fn the_other_side_has_a_place_beside_each_one() {
        let state = editor("a\nb\ngone\ngone\nc\n", "a\nB\nc\nnew\n").state;
        let old = [0, 1, 2, 3, 4].map(|line| state.across(Side::Old, Pos { line, character: 1 }));
        let old = old.map(|at| at.map(|at| (at.line, at.character)));
        assert_eq!(old, [0, 1, 1, 1, 2].map(|line| Some((line, 1))));
        let new = [0, 1, 2, 3].map(|line| state.across(Side::New, Pos { line, character: 0 }));
        assert_eq!(new.map(|at| at.map(|at| at.line)), [0, 1, 4, 5].map(Some));
    }

    #[test]
    fn commands_go_on_from_the_line_of_the_cursor() {
        let sample = sample();
        let state = &sample.state;
        assert_eq!(state.model().changes.len(), 3);
        for (line, next, previous) in [(0, 0, 2), (2, 1, 2), (3, 1, 0), (5, 2, 1), (9, 0, 2)] {
            state.aim(Side::New, line, true);
            assert_eq!((state.current.get() + 1) % 3, next, "after {line}");
            state.aim(Side::New, line, false);
            assert_eq!((state.current.get() + 2) % 3, previous, "before {line}");
        }
        // Two equal texts have nothing to go to.
        editor("a\n", "a\n").state.aim(Side::New, 0, true);
    }

    #[test]
    fn the_cursor_chooses_a_changed_line() {
        let editor = sample();
        let state = &editor.state;
        for layout in LAYOUTS {
            state
                .width
                .set(px(if layout == Layout::Split { 2000. } else { 400. }));
            assert!(state.layout() == layout);
            let row = state.model().modified_row(8, layout);
            state.choose_lines(Side::New, [0, 8]);
            assert_eq!(state.chosen_rows(), row.map(|row| 0..row + 1));
            state.enter(Side::New, 8, true);
            assert_eq!(state.chosen_rows(), row.map(|row| row..row + 1));
            assert_eq!((state.current.get(), state.selected.get()), (2, row));
            // The last change stays the current one between two of them.
            state.enter(Side::New, 5, true);
            assert_eq!((state.current.get(), state.selected.get()), (2, None));
            state.enter(Side::New, 2, false);
            assert_eq!((state.current.get(), state.selected.get()), (0, None));
        }
    }

    #[test]
    fn empty_rows_keep_lines_beside_each_other() {
        let spacers = |old: &str, new: &str, spaces: &[(usize, usize)]| {
            let model = editor(old, new).state.model();
            let extra = Extra {
                spaces: spaces.to_vec(),
                ..Default::default()
            };
            let rows = Rows::new(model, Layout::Split, extra, |_| 1);
            let made = Spacers::new(&rows, spaces, new.split('\n').count());
            (made.above, made.below)
        };
        let old = "a\nx\ny\nb\n";
        assert_eq!(spacers(old, "a\nb\n", &[]), (vec![(1, 2)], vec![]));
        // What the editor has below a line itself is not added again.
        let own = [(0, 3)];
        assert_eq!(spacers(old, "a\nb\n", &own), (vec![(1, 2)], own.to_vec()));
        // Code lenses of both sides need room, too.
        let model = editor("a\nb\nc\n", "a\nb\nc\n").state.model();
        let extra = Extra {
            lenses: [Some([0, 2].into()), Some([1, 2].into())],
            ..Default::default()
        };
        let rows = Rows::new(model, Layout::Split, extra, |_| 1);
        let made = Spacers::new(&rows, &[], 4);
        assert_eq!(made.above, [(0, 1), (1, 1), (2, 1)]);
        // At the end there may be no line that they could be above.
        assert_eq!(spacers("a\nx\n", "a\n", &[]), (vec![(1, 1)], vec![]));
        assert_eq!(spacers("a\nx", "a", &[]), (vec![], vec![(0, 1)]));
        // The control in place of the last lines is below the one before them.
        let model = editor("x\nb\nc\nd\n", "a\nb\nc\nd\n").state.model();
        let extra = Extra {
            hidden: vec![(0, 2..4)],
            spaces: vec![(1, 1), (3, 1)],
            ..Default::default()
        };
        let spaces = extra.spaces.clone();
        let rows = Rows::new(model, Layout::Split, extra, |_| 1);
        let made = Spacers::new(&rows, &spaces, 5);
        assert_eq!((made.above, made.below), (vec![], vec![(1, 1), (1, 1)]));
    }

    #[test]
    fn only_the_rows_of_the_lines_in_view_are_made() {
        let spacers = Spacers {
            above: vec![(1, 2), (5, 1), (9, 4)],
            below: vec![(4, 1), (6, 3)],
        };
        let count = |lines: Range<usize>| {
            let part = |list: &[(usize, usize)]| {
                list.iter().filter(|(line, _)| lines.contains(line)).count()
            };
            part(&spacers.above) + part(&spacers.below)
        };
        assert_eq!([count(0..10), count(4..6), count(7..9)], [5, 2, 0]);
    }
}
