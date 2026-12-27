//! Selecting text in the sides of a comparison, with the mouse and by
//! commands that also work in texts that nobody can change.
use super::*;
use crate::workbench::cursor_motion::{Reader, columns};
use gpui::{App, Bounds, MouseButton, MouseMoveEvent, MouseUpEvent, canvas, point};
use gpui_kit::component::input::{Rope, RopeExt};
use std::time::{Duration, Instant};

mod boxes;
mod commands;
pub(super) mod middle;
use boxes::Corners;
pub(in crate::workbench) use commands::COPY;
#[cfg(feature = "smoke")]
mod probe;

pub(super) type Ranges = Vec<(Range<usize>, bool)>;

/// How long the mouse is outside before the text scrolls again.
const TICK: Duration = Duration::from_millis(50);

/// What the user is selecting in a comparison.
#[derive(Default)]
pub(super) struct Selecting {
    drag: RefCell<Option<Drag>>,
    /// The mouse is busy in a side that gets an editor afterwards.
    held: Cell<bool>,
    pull: Cell<Option<middle::Pull>>,
    /// The mouse selected something, so its release is no click.
    moved: Cell<bool>,
    ticks: Cell<bool>,
    /// The cursor went somewhere and has to come into sight.
    follows: Cell<bool>,
    /// The rows of the selected text.
    pub rows: RefCell<Option<Range<usize>>>,
    /// The part of the window where the text scrolls.
    pub frame: Cell<Bounds<Pixels>>,
    reader: RefCell<Reader>,
    columns: RefCell<Option<boxes::Last>>,
}

impl Selecting {
    pub(super) fn drags(&self) -> bool {
        self.drag.borrow().is_some()
    }

    /// The mouse goes down in a text without an editor.
    pub(super) fn hold(&self) {
        self.held.set(true);
    }

    /// Whether an editor has to wait for the mouse.
    pub(super) fn holds(&self) -> bool {
        self.held.get() || self.drags()
    }

    /// The mouse goes down on the number of a line beside an editor.
    pub fn drag_lines(&self, side: Side, from: Range<usize>, at: Point<Pixels>) {
        self.drag.replace(Some(Drag {
            side,
            from,
            by: Unit::Line,
            button: MouseButton::Left,
            at,
            grows: Grows::Beside(Vec::new()),
        }));
    }

    /// The mouse does something else until its button is up.
    pub fn stop(&self) {
        self.drag.take();
    }

    /// The release of the mouse is no click.
    pub fn take_click(&self) {
        self.moved.set(true);
    }

    /// Scroll to the side for the cursor in the next frame.
    pub fn bring_across(&self) {
        self.follows.set(true);
    }

    /// Whether this release of the mouse ends a selection.
    pub fn took_click(&self) -> bool {
        self.moved.take()
    }
}

/// How much a click selects, and what the selection grows by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Letter,
    Word,
    Line,
    All,
}

#[derive(Clone)]
struct Drag {
    side: Side,
    /// What the click selected. It stays selected.
    from: Range<usize>,
    by: Unit,
    /// The one that is down.
    button: MouseButton,
    at: Point<Pixels>,
    grows: Grows,
}

/// What a selection does with the others while it grows.
#[derive(Clone)]
enum Grows {
    /// These stay as they are.
    Beside(Ranges),
    /// It becomes one selection in each line, with the same columns.
    Columns,
}

/// What a click in a text does besides moving the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Click {
    Plain,
    /// Adds a cursor, or takes the one away that is there.
    Adds,
    /// Selects the same columns in all lines down or up to this one.
    Columns,
}

impl Click {
    /// `swapped` is whether Ctrl or Cmd adds cursors and Alt opens links.
    pub fn of(held: gpui::Modifiers, swapped: bool, cx: &App) -> Self {
        let (own, other) = match swapped {
            true => (held.secondary(cx), held.alt),
            false => (held.alt, held.secondary(cx)),
        };
        match (own && !other, held.shift) {
            (true, false) => Self::Adds,
            (true, true) => Self::Columns,
            _ => Self::Plain,
        }
    }
}

impl Unit {
    fn of(clicks: usize) -> Self {
        match clicks {
            0 | 1 => Self::Letter,
            2 => Self::Word,
            3 => Self::Line,
            _ => Self::All,
        }
    }

    fn around(self, text: &Rope, at: usize, separators: &str) -> Range<usize> {
        let row = text.offset_to_point(at).row;
        let start = text.line_start_offset(row);
        match self {
            Self::Letter => at..at,
            Self::Word => {
                let line = text.slice(start..text.line_end_offset(row)).to_string();
                let word = word(&line, at - start, separators);
                start + word.start..start + word.end
            }
            Self::Line => start..next_line(text, row),
            Self::All => 0..text.len(),
        }
    }
}

pub(super) fn next_line(text: &Rope, row: usize) -> usize {
    match row + 1 < text.lines_len() {
        true => text.line_start_offset(row + 1),
        false => text.len(),
    }
}

/// The word that touches a place in a line, or the signs around it, or else
/// the blanks.
fn word(line: &str, at: usize, separators: &str) -> Range<usize> {
    let kind = |c: char| match c {
        c if c.is_whitespace() => 0,
        c if separators.contains(c) => 1,
        _ => 2,
    };
    let before = line[..at].chars().next_back().map(kind);
    let after = line[at..].chars().next().map(kind);
    let wanted = match (before, after) {
        (Some(2), _) => 2,
        (_, after) => after.unwrap_or(0),
    };
    let same = |c: char| kind(c) == wanted;
    let start = line[..at].trim_end_matches(same).len();
    let end = line.len() - line[at..].trim_start_matches(same).len();
    start..end
}

/// Both parts and what is between them, and whether it goes back.
pub(super) fn joined(from: &Range<usize>, to: &Range<usize>) -> (Range<usize>, bool) {
    let range = from.start.min(to.start)..from.end.max(to.end);
    (range, to.start < from.start)
}

/// Whether a cursor at this place is a part of a selection.
fn touches(range: &Range<usize>, at: usize) -> bool {
    (range.start..=range.end).contains(&at)
}

/// The same columns in each line between two places. The line that the mouse is
/// in comes first.
fn columns_between(text: &Rope, from: usize, to: usize, tab: usize) -> (Corners, Ranges) {
    let corners = Corners::between(text, from, to, tab);
    let mut ranges = corners.ranges(text, tab, |_| true);
    ranges.reverse();
    (corners, ranges)
}

/// The first and the last line of a selection.
pub(super) fn lines(text: &Rope, range: &Range<usize>) -> [usize; 2] {
    let first = text.offset_to_point(range.start).row;
    let end = text.offset_to_point(range.end);
    // Not the line after whole lines.
    let last = end.row - usize::from(end.column == 0 && end.row > first);
    [first, last]
}

/// Where a selection began, and where its cursor is.
pub(super) fn ends((range, reversed): &(Range<usize>, bool)) -> (usize, usize) {
    match reversed {
        true => (range.end, range.start),
        false => (range.start, range.end),
    }
}

impl State {
    /// The text of a side as an editor would have it.
    pub(super) fn text(&self, side: Side) -> Rope {
        let source = self.source(side);
        let mut colors = self.colors[side.index()].borrow_mut();
        colors.text(|| sides::plain(&source.text))
    }

    /// The place in a text that is nearest to one in the window.
    fn nearest(&self, side: Side, at: Point<Pixels>) -> Option<(usize, usize)> {
        let strips = self.strips.borrow();
        let far = |strip: &strips::Strip| {
            let (top, bottom) = (strip.area.top(), strip.area.bottom());
            f32::from((top - at.y).max(at.y - bottom).max(px(0.)))
        };
        let mine = strips.iter().filter(|strip| strip.side == side);
        let strip = mine.min_by(|a, b| far(a).total_cmp(&far(b)))?;
        Some((strip.line, strip.cursor(self.source(side), at.x)))
    }

    /// The line whose number is under the mouse.
    pub(super) fn numbered(&self, at: Point<Pixels>) -> Option<(Side, usize)> {
        let side = self.half(at);
        let strips = self.strips.borrow();
        let strip = strips.iter().find(|strip| {
            (strip.area.top()..strip.area.bottom()).contains(&at.y)
                && side.is_none_or(|side| side == strip.side)
        })?;
        let left = self.area(strip.side).left();
        (left..strip.area.left())
            .contains(&at.x)
            .then_some((strip.side, strip.line))
    }

    /// The line of the modified text beside a line of the original that did
    /// not change.
    fn twin(&self, line: usize) -> Option<usize> {
        let regions = self.regions.borrow();
        let mine = |region: &&Region| (region.old..region.old + region.len).contains(&line);
        let region = regions.list.iter().find(mine)?;
        Some(line - region.old + region.new)
    }

    /// The line of the modified text that is beside this one or near it.
    pub(super) fn twin_of(&self, side: Side, line: usize) -> usize {
        let (model, layout) = (self.model(), Layout::Split);
        let row = match side {
            Side::New => return line,
            Side::Old => model.original_row(line, layout),
        };
        let new = row.and_then(|row| model.row(row, layout).new);
        new.unwrap_or_else(|| model.new.len().saturating_sub(1))
    }

    /// The place in the other text that is beside this one. A place where that
    /// has no lines is at the end of the change.
    pub(super) fn across(&self, side: Side, at: Pos) -> Option<Pos> {
        let (model, layout) = (self.model(), Layout::Split);
        let other = side.other();
        let row = model.side_row(side, at.line, layout)?;
        let beside = line::sides(layout, &model.row(row, layout))[other.index()];
        let line = beside.or_else(|| {
            let lines = model.changes[model.change_at(row, layout)?].on(other);
            Some(lines.end - usize::from(!lines.is_empty()))
        })?;
        Some(Pos { line, ..at })
    }

    /// The line of the modified text beside a line that can be hidden.
    pub(super) fn modified_beside(&self, side: Side, line: usize) -> Option<usize> {
        match side {
            Side::Old => self.twin(line),
            Side::New => Some(line),
        }
    }

    /// The next line in this direction that is in the list.
    fn past_hidden(&self, side: Side, line: usize, down: bool) -> usize {
        let Some(new) = self.modified_beside(side, line) else {
            return line;
        };
        let regions = self.regions.borrow();
        let hidden = regions.list.iter().map(Region::hidden);
        let Some(hidden) = { hidden }.find(|lines| lines.contains(&new)) else {
            return line;
        };
        let count = self.source(side).len();
        match down {
            true => (line + hidden.end - new).min(count.saturating_sub(1)),
            false => (line + hidden.start).saturating_sub(new + 1),
        }
    }

    /// The row of a line, which can be hidden until the next frame.
    fn row_of(&self, side: Side, line: usize) -> Option<usize> {
        let (model, layout) = (self.model(), self.layout());
        let line = line.min(self.source(side).len().checked_sub(1)?);
        if let Some(twin) = self.modified_beside(side, line) {
            regions::reveal(&mut self.regions.borrow_mut().list, [twin; 2]);
        }
        model.side_row(side, line, layout)
    }

    /// Commands of Git are about these lines of a text.
    pub(super) fn choose_lines(&self, side: Side, [first, last]: [usize; 2]) {
        let (model, layout) = (self.model(), self.layout());
        let row = |line: usize| {
            let last = model.side(side).len().checked_sub(1)?;
            model.side_row(side, line.min(last), layout)
        };
        if let (Some(first), Some(last)) = (row(first), row(last)) {
            self.choose_rows(first..last + 1);
        }
    }
}

impl DiffEditor {
    fn text_is_plain(&self, side: Side) -> bool {
        self.text(side).is_some() && !self.state.viewer.is_open()
    }

    /// Select in one of the texts. The first range has the main cursor.
    pub(super) fn select(&self, side: Side, ranges: Ranges, cx: &mut App) {
        if let Some(doc) = self.text(side) {
            doc.editor
                .update(cx, |state, cx| state.set_selections(ranges, cx));
        }
    }

    pub(super) fn selections(&self, side: Side, cx: &App) -> Ranges {
        self.text(side)
            .map_or_else(Vec::new, |doc| doc.editor.read(cx).selections())
    }

    /// Whether a place is in a selection, so that a menu is about it.
    pub(super) fn has_selected(&self, side: Side, at: usize, cx: &App) -> bool {
        let selections = self.selections(side, cx);
        let mut ranges = selections.iter().map(|(range, _)| range);
        ranges.any(|range| !range.is_empty() && (range.start..=range.end).contains(&at))
    }

    /// A double click beside a bracket or a quote selects what is inside.
    pub(super) fn select_block(&self, side: Side, at: usize, cx: &mut App) -> bool {
        let brackets = self.state.brackets[side.index()].borrow().clone();
        let (Some(brackets), Some(doc)) = (brackets, self.text(side)) else {
            return false;
        };
        let text = doc.editor.read(cx).text().to_string();
        let Some(range) = brackets.inside(&text, at) else {
            return false;
        };
        self.state.select.drag.take();
        self.select(side, vec![(range, false)], cx);
        self.note_cursor(side, cx);
        true
    }

    /// The mouse goes down in a text, or on the number of its line.
    pub(super) fn start_selecting(
        &self,
        (side, at): (Side, usize),
        event: &gpui::MouseDownEvent,
        (whole_line, click): (bool, Click),
        separators: &str,
        cx: &mut App,
    ) {
        let Some(doc) = self.text(side) else { return };
        let select = &self.state.select;
        select.moved.set(false);
        let text = doc.editor.read(cx).text().clone();
        let before = self.selections(side, cx);
        let extends = event.modifiers.shift && !before.is_empty();
        let button = event.button;
        if click == Click::Columns && !whole_line {
            let anchor = if extends { ends(&before[0]).0 } else { at };
            select.drag.replace(Some(Drag {
                side,
                from: anchor..anchor,
                by: Unit::Letter,
                button,
                at: event.position,
                grows: Grows::Columns,
            }));
            let tab = self.state.options.get().tab;
            let (corners, ranges) = columns_between(&text, anchor, at, tab);
            self.select_box(side, corners, ranges, cx);
            return self.note_cursor(side, cx);
        }
        let by = match whole_line {
            true => Unit::Line,
            false => Unit::of(event.click_count),
        };
        let mut from = by.around(&text, at, separators);
        let to = from.clone();
        if extends {
            let (anchor, _) = ends(&before[0]);
            from = anchor..anchor;
        }
        let range = joined(&from, &to);
        let mut others = match click {
            Click::Adds if !extends && by != Unit::All => before,
            _ => Vec::new(),
        };
        if event.click_count > 1 && !others.is_empty() {
            // The first click has added it.
            others.remove(0);
        } else if by == Unit::Letter
            && others.len() > 1
            && let Some(there) = others.iter().position(|(range, _)| touches(range, at))
        {
            others.remove(there);
            self.select(side, others, cx);
            return self.note_cursor(side, cx);
        }
        let mut ranges = vec![range];
        ranges.extend(others.iter().cloned());
        self.select(side, ranges, cx);
        self.note_cursor(side, cx);
        if by != Unit::All {
            select.drag.replace(Some(Drag {
                side,
                from,
                by,
                button,
                at: event.position,
                grows: Grows::Beside(others),
            }));
        }
    }

    /// The mouse is somewhere else, or the text below it.
    fn select_to(&self, at: Point<Pixels>, separators: &str, cx: &mut App) -> bool {
        let state = &self.state;
        let mut drag = state.select.drag.borrow_mut();
        let Some(drag) = &mut *drag else { return false };
        drag.at = at;
        let side = drag.side;
        if let Some(right) = self.right_on(side) {
            let line = state.line_near(side, at.y);
            return line.is_some_and(|line| right.select_lines(&drag.from, line, cx));
        }
        let (Some(doc), Some((line, byte))) = (self.text(side), state.nearest(side, at)) else {
            return false;
        };
        let text = doc.editor.read(cx).text().clone();
        if line >= text.lines_len() {
            return false;
        }
        let offset = text.line_start_offset(line) + byte;
        let (corners, next) = match &drag.grows {
            Grows::Columns => {
                let tab = state.options.get().tab;
                let (corners, ranges) = columns_between(&text, drag.from.start, offset, tab);
                (Some(corners), ranges)
            }
            Grows::Beside(others) => {
                let range = joined(&drag.from, &drag.by.around(&text, offset, separators));
                (None, [&[range], others.as_slice()].concat())
            }
        };
        if self.selections(side, cx) == next {
            return false;
        }
        state.select.moved.set(true);
        match corners {
            Some(corners) => self.select_box(side, corners, next, cx),
            None => self.select(side, next, cx),
        }
        self.note_cursor(side, cx);
        true
    }

    /// The comparison knows where the cursor is, so it stays where it is.
    pub(super) fn note_cursor(&self, side: Side, cx: &App) {
        let Some(doc) = self.text(side) else { return };
        let at = doc.current_selection(cx).1;
        self.state.cursors[side.index()].set(Some(at));
        self.choose_lines(side, cx);
    }

    /// Commands of Git are about the lines with selected text.
    fn choose_lines(&self, side: Side, cx: &App) {
        let (Some(_), Some(doc)) = (&self.partial, self.text(side)) else {
            return;
        };
        let state = &self.state;
        let editor = doc.editor.read(cx);
        let (range, text) = (editor.selected_range(), editor.text());
        if range.is_empty() {
            state.select.rows.take();
            return;
        }
        state.choose_lines(side, lines(text, &range));
    }

    /// The cursor goes to the line that is chosen for Git.
    pub(in crate::workbench) fn follow_chosen(&self, cx: &mut App) {
        let state = &self.state;
        let Some(row) = state.selected.get() else {
            return;
        };
        let row = state.model().row(row, state.layout());
        let places = [(Side::New, row.new), (Side::Old, row.old)];
        let mut places = places
            .into_iter()
            .filter_map(|(side, line)| Some((side, line?)));
        let place = match self.is_live() {
            // The keyboard stays where it is.
            true => places.find(|(side, _)| *side == state.side.get()),
            false => places.next(),
        };
        if let Some((side, line)) = place {
            state.side.set(side);
            self.go_to_line(side, line, cx);
        }
    }

    /// Whether something else moved the cursor of the side with the keyboard.
    pub(super) fn follow_cursor(&self, cx: &App) -> Option<(Side, Pos)> {
        let side = self.state.side.get();
        let doc = self.text(side)?;
        let at = doc.current_selection(cx).1;
        let last = self.state.cursors[side.index()].replace(Some(at));
        let moved = last != Some(at);
        if moved {
            self.choose_lines(side, cx);
        }
        moved.then_some((side, at))
    }

    /// Bring a line of a side into sight: at an edge if it is near.
    pub(super) fn bring(&self, side: Side, at: Pos) {
        let state = &self.state;
        state.select.follows.set(true);
        let Some(row) = state.row_of(side, at.line) else {
            return;
        };
        let layout = state.layout();
        let Some(view) = self.viewport().filter(|view| view.layout == layout) else {
            return state.scroll_to(row, ScrollStrategy::Center);
        };
        let page = view.end.saturating_sub(view.first);
        let is_near = row + page > view.first && row < view.end + page;
        let around = state.options.get().space.map_or(0, |space| space.lines);
        if let Some((row, strategy)) = self.edge(row, around).filter(|_| is_near) {
            return state.scroll_to(row, strategy);
        }
        if (view.first..view.end).contains(&row) {
            return;
        }
        let strategy = match row < view.first {
            true if view.first - row < page => ScrollStrategy::Top,
            false if row - view.end < page => ScrollStrategy::Bottom,
            _ => ScrollStrategy::Center,
        };
        state.scroll_to(row, strategy);
    }

    /// The row that has to come into sight so that some rows around this one are
    /// visible, and at which edge.
    fn edge(&self, row: usize, around: usize) -> Option<(usize, ScrollStrategy)> {
        let state = &self.state;
        let height = f32::from(state.height.get()) / state.tall();
        let around = (around as f32).min((height - 1.) / 2.).max(0.) as usize;
        let last = state.model().rows(state.layout()).checked_sub(1)?;
        let (above, below) = (row.saturating_sub(around), (row + around).min(last));
        let (rows, top) = (state.rows.borrow(), state.top());
        if around == 0 {
            None
        } else if (rows.display(above) as f32) < top {
            Some((above, ScrollStrategy::Top))
        } else if rows.below(below) as f32 > top + height {
            Some((below, ScrollStrategy::Bottom))
        } else {
            None
        }
    }

    /// Scroll to the side for the cursor once its line has its place. Returns
    /// whether that needs another frame.
    pub(super) fn bring_across(state: &State, style: &Style) -> bool {
        if !state.select.follows.take() || style.wrap {
            return false;
        }
        let side = state.side.get();
        let Some(at) = state.cursors[side.index()].get() else {
            return false;
        };
        let source = state.source(side);
        if at.line >= source.len() {
            return false;
        }
        let byte = byte_of(source.line(at.line).0, at.character);
        let Some(place) = state.place(side, at.line, byte) else {
            return false;
        };
        let (left, width) = style.text_area(side, state);
        let x = state.horizontal.get();
        // The text of a letter or two beside the cursor stays in sight.
        let (from, to) = (left + px(1.), left + width - px(16.));
        let next = if place.x < from {
            x - (from - place.x) - px(24.)
        } else if place.x > to {
            x + (place.x - to) + px(24.)
        } else {
            return false;
        };
        let next = next.clamp(px(0.), style.max_x(state));
        state.horizontal.replace(next) != next
    }

    /// Follows the mouse until its button is up. That can be before the next
    /// frame.
    pub(super) fn track_drag(&self, cx: &mut Context<Workbench>) -> impl IntoElement + use<> {
        let (state, version, owner) = (self.state.clone(), self.version, cx.weak_entity());
        let track = canvas(
            |_, _, _| (),
            move |_, (), w, cx| {
                middle::watch(&state, owner.clone(), w);
                middle::paint(&state, w, cx);
                let (last, mine) = (state.clone(), owner.clone());
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    let button = last.select.drag.borrow().as_ref().map(|drag| drag.button);
                    if !phase.bubble() {
                        return;
                    }
                    // A menu can take the release of the button.
                    if event.pressed_button.is_none() && last.select.held.take() {
                        let _ = mine.update(cx, |_, cx| cx.notify());
                    }
                    if button.is_none() {
                        return;
                    }
                    if event.pressed_button != button {
                        last.select.drag.take();
                        return;
                    }
                    let at = event.position;
                    let _ = mine.update(cx, |app, cx| app.drag_selection(version, at, cx));
                });
                w.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let select = &state.select;
                    let rests = event.button != MouseButton::Right && select.held.take();
                    if select.drag.take().is_some() || rests {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    }
                });
            },
        );
        track.absolute().inset_0()
    }
}

/// The byte of a UTF-16 character in a line.
fn byte_of(line: &str, character: usize) -> usize {
    let mut units = 0;
    let mut past = line.char_indices().skip_while(|(_, c)| {
        let is_before = units < character;
        units += c.len_utf16();
        is_before
    });
    past.next().map_or(line.len(), |(at, _)| at)
}

impl Workbench {
    /// The characters that end words in a comparison.
    pub(super) fn compared_separators(&self, diff: &DiffEditor) -> String {
        let (path, language) = self.comparison_language(&diff.modified);
        let own = self
            .settings
            .at(path.as_deref(), "editor.wordSeparators", language);
        let usual = crate::workbench::cursor_motion::words::DEFAULT_SEPARATORS;
        own.as_str().unwrap_or(usual).to_owned()
    }

    /// Whether a double click beside a bracket selects what is inside.
    pub(super) fn selects_blocks(&self, diff: &DiffEditor) -> bool {
        let (path, language) = self.comparison_language(&diff.modified);
        let name = "editor.doubleClickSelectsBlock";
        self.settings.at(path.as_deref(), name, language) != false
    }

    /// Find other places with the text that is selected in a side. Returns
    /// whether its selections are round.
    pub(super) fn same_text(&self, diff: &DiffEditor, side: Side, cx: &mut Context<Self>) -> bool {
        let (path, language) = self.comparison_language(match side {
            Side::Old => &diff.original,
            Side::New => &diff.modified,
        });
        let style = self.settings.selection_style(path.as_deref(), language);
        if let Some(doc) = diff.text(side) {
            self.echoes.sync(&doc.editor, style.echo, None, cx);
        }
        style.rounded
    }

    fn drag_selection(&mut self, version: u64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let separators = self.compared_separators(diff);
        if diff.select_to(at, &separators, cx) {
            cx.notify();
        }
        let select = &diff.state.select;
        if past(select.frame.get(), at) != 0. && !select.ticks.replace(true) {
            self.scroll_while_dragging(version, cx);
        }
    }

    /// The text goes on below a mouse that is above or below it.
    fn scroll_while_dragging(&self, version: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes_on = this.update(cx, |app, cx| {
                    let Some(diff) = app.comparison(version) else {
                        return false;
                    };
                    let state = diff.state.clone();
                    let at = state.select.drag.borrow().as_ref().map(|drag| drag.at);
                    let outside = at.map(|at| (at, past(state.select.frame.get(), at)));
                    let Some((at, by)) = outside.filter(|(_, by)| *by != 0.) else {
                        state.select.ticks.set(false);
                        return false;
                    };
                    let tall = state.tall();
                    let lines = (by / tall).abs().ceil().min(8.) * by.signum();
                    app.scroll_comparison(version, lines * tall);
                    app.drag_selection(version, at, cx);
                    cx.notify();
                    true
                });
                if !matches!(goes_on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Scroll a comparison down by this much, alone or in a list of files.
    pub(super) fn scroll_comparison(&self, version: u64, by: f32) {
        for tab in &self.tabs {
            match tab {
                crate::workbench::Tab::Diff(diff, _) if diff.version == version => {
                    let scroll = diff.state.scroll.0.borrow();
                    let handle = &scroll.base_handle;
                    let last = handle.max_offset().y;
                    let y = (handle.offset().y - px(by)).clamp(-last, px(0.));
                    handle.set_offset(point(handle.offset().x, y));
                }
                crate::workbench::Tab::Changes(page) if page.list.comparison(version).is_some() => {
                    page.list.scroll(f64::from(by));
                }
                _ => {}
            }
        }
    }
}

/// How far a place is below a part of the window, or above it.
fn past(frame: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    if at.y < frame.top() {
        f32::from(at.y - frame.top())
    } else {
        f32::from((at.y - frame.bottom()).max(px(0.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNS: &str = "`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?";

    #[test]
    fn a_double_click_takes_the_word_that_it_touches() {
        let line = "let größe_1 = f(a) + 2;";
        let read = |at: usize| &line[word(line, at, SIGNS)];
        assert_eq!(read(0), "let");
        assert_eq!(read(3), "let");
        assert_eq!(read(4), "größe_1");
        let end = line.find(" =").unwrap();
        assert_eq!(read(end), "größe_1");
        assert_eq!(read(line.find("f(").unwrap() + 1), "f");
        assert_eq!(read(line.find("(a").unwrap() + 1), "a");
        assert_eq!(read(line.find("(a").unwrap()), "f");
        assert_eq!(read(line.find(" + ").unwrap()), " ");
        assert_eq!(read(line.len()), "");
        assert_eq!(&"a != b"[word("a != b", 3, SIGNS)], "!=");
        assert_eq!(&"  a"[word("  a", 0, SIGNS)], "  ");
        assert_eq!(word("", 0, SIGNS), 0..0);
        assert_eq!(&"a   b"[word("a   b", 2, SIGNS)], "   ");
    }

    #[test]
    fn a_line_belongs_to_a_selection_if_some_of_it_is_selected() {
        let text = Rope::from("one\ntwo\n\nfour");
        let of = |range| lines(&text, &range);
        assert_eq!(of(5..5), [1, 1]);
        assert_eq!(of(4..4), [1, 1]);
        assert_eq!(of(0..8), [0, 1]);
        assert_eq!(of(0..9), [0, 2]);
        assert_eq!(of(2..10), [0, 3]);
    }

    #[test]
    fn clicks_take_letters_words_lines_and_everything() {
        let text = Rope::from("one two\nthree\nfour");
        let around = |clicks, at| Unit::of(clicks).around(&text, at, SIGNS);
        assert_eq!(around(1, 5), 5..5);
        assert_eq!(around(2, 5), 4..7);
        assert_eq!(around(3, 5), 0..8);
        assert_eq!(around(3, 15), 14..18);
        assert_eq!(around(4, 5), 0..18);
        assert_eq!(around(9, 5), 0..18);
    }

    #[test]
    fn a_selection_keeps_what_was_clicked() {
        assert_eq!(joined(&(4..7), &(10..12)), (4..12, false));
        assert_eq!(joined(&(4..7), &(0..3)), (0..7, true));
        assert_eq!(joined(&(4..7), &(5..5)), (4..7, false));
        assert_eq!(ends(&(4..7, false)), (4, 7));
        assert_eq!(ends(&(4..7, true)), (7, 4));
    }

    #[test]
    fn the_mouse_selects_columns_in_all_lines() {
        let text = Rope::from("one two\n\nthree\n\tfour");
        let at = |from, to| columns_between(&text, from, to, 4).1;
        // From "ne" in the first line to "hr" in the third one.
        assert_eq!(at(1, 12), [(10..12, false), (1..3, false)]);
        assert_eq!(at(12, 1), [(1..3, true), (10..12, true)]);
        // A cursor in each line, and the tab is four columns wide.
        assert_eq!(
            at(4, 16),
            [
                (16..16, false),
                (13..13, false),
                (8..8, false),
                (4..4, false)
            ]
        );
        assert_eq!(at(8, 8), [(8..8, false)]);
    }

    #[test]
    fn characters_of_a_line_have_their_bytes() {
        assert_eq!(byte_of("a🦀b", 0), 0);
        assert_eq!(byte_of("a🦀b", 1), 1);
        assert_eq!(byte_of("a🦀b", 3), 5);
        assert_eq!(byte_of("a🦀b", 9), 6);
    }

    fn sample(hide: bool) -> DiffEditor {
        let line = |i: usize| format!("line {i}\n");
        let old: String = (0..40).map(line).collect();
        let new = format!("first\n{}", old.replace("line 30\n", "other\n"));
        let diff = DiffEditor::new("".into(), "".into(), "".into(), Prepared::new(old, new));
        if hide {
            let mut options = Options::FIXED;
            options.hide = Some(options::Hide {
                context: 3,
                minimum: 3,
                reveal: 20,
            });
            diff.state.options.set(options);
            diff.state.sync_regions();
        }
        diff
    }

    #[test]
    fn the_cursor_goes_past_hidden_lines() {
        let diff = sample(true);
        let state = &diff.state;
        let hidden = state.regions.borrow().list[0].hidden();
        let (first, last) = (hidden.start, hidden.end);
        assert!(hidden.len() > 10);
        assert_eq!(state.past_hidden(Side::New, first, true), last);
        assert_eq!(state.past_hidden(Side::New, last - 1, false), first - 1);
        assert_eq!(state.past_hidden(Side::New, first - 1, true), first - 1);
        // The original has one line less above them.
        assert_eq!(state.past_hidden(Side::Old, first - 1, true), last - 1);
        assert_eq!(state.past_hidden(Side::Old, last - 2, false), first - 2);
        // Going there shows them.
        assert!(state.row_of(Side::Old, first + 2).is_some());
        let shown = state.regions.borrow().list[0].hidden();
        assert!(!shown.contains(&(first + 3)));
        let all = sample(false);
        assert_eq!(all.state.past_hidden(Side::New, 9, true), 9);
    }

    #[test]
    fn a_drag_outside_scrolls_up_or_down() {
        let frame = Bounds::new(point(px(0.), px(100.)), gpui::size(px(50.), px(200.)));
        let past = |y| past(frame, point(px(500.), px(y)));
        assert_eq!((past(100.), past(200.), past(300.)), (0., 0., 0.));
        assert_eq!((past(70.), past(340.)), (-30., 40.));
    }
}
