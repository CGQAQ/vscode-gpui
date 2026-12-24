//! Cursors in several cells at once. The cell with the keyboard is the anchor.
//! The others repeat what the user types there, and Undo takes all of it back
//! in one step.
use super::*;
use crate::workbench::cursor_motion::words::DEFAULT_SEPARATORS;
use crate::workbench::view::selection_layer::Needle;
use document::Ranges;
use replays::Goal;
use std::ops::Range;
use stroke::{Shift, Stroke};

pub(super) const ENABLED: &str = "notebook.multiCursor.enabled";
pub(super) const NEXT: &str = "notebook.addFindMatchToSelection";
pub(super) const ALL: &str = "notebook.selectAllFindMatches";
pub(super) const EXIT: &str = "noteMultiCursor.exit";
pub(super) const DELETE_LEFT: &str = "noteMultiCursor.deleteLeft";
pub(super) const DELETE_RIGHT: &str = "noteMultiCursor.deleteRight";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, NEXT | ALL | EXIT | DELETE_LEFT | DELETE_RIGHT)
}

type Match = (u64, Range<usize>);

/// A cell with cursors of the session.
struct Held {
    handle: u64,
    /// The cursor that it has when the session ends.
    initial: (Range<usize>, bool),
    matches: Vec<Range<usize>>,
}

/// The text and the cursors of a cell at some moment.
type Moment = (SharedString, Ranges);

pub(super) struct Session {
    anchor: u64,
    word: String,
    /// How often the word was in the notebook at first.
    total: usize,
    last: Option<Match>,
    is_editing: bool,
    cells: Vec<Held>,
    /// The cursors of the anchor after the last change that was handled.
    at: Ranges,
    /// The anchor before an input method began to show its text.
    composed: Option<Moment>,
    /// All cells after each edit, as long as undo can bring them back.
    trail: Vec<Vec<Moment>>,
    now: usize,
    undoing: bool,
}

impl Session {
    fn new(anchor: u64, word: String, total: usize) -> Box<Self> {
        Box::new(Self {
            anchor,
            word,
            total,
            last: None,
            is_editing: false,
            cells: vec![],
            at: vec![],
            composed: None,
            trail: vec![],
            now: 0,
            undoing: false,
        })
    }

    /// Track matches of a cell in place of those that it had.
    fn hold(&mut self, cell: &Cell, matches: Vec<Range<usize>>, cx: &App) {
        match self
            .cells
            .iter_mut()
            .find(|held| held.handle == cell.handle)
        {
            Some(held) => held.matches = matches,
            None => self.cells.push(Held {
                handle: cell.handle,
                initial: first(&cell.editor, cx),
                matches,
            }),
        }
    }

    fn is_held(&self, found: &Match) -> bool {
        let mut cells = self.cells.iter();
        cells.any(|held| held.handle == found.0 && held.matches.contains(&found.1))
    }

    fn is_anchor(&self, handle: u64) -> bool {
        self.anchor == handle
    }

    /// Whether a cell has cursors but not the keyboard.
    fn follows(&self, handle: u64) -> bool {
        !self.is_anchor(handle) && self.cells.iter().any(|held| held.handle == handle)
    }

    /// 1 while matches are selected, and 2 after the first edit.
    pub(super) fn state(&self) -> u8 {
        1 + u8::from(self.is_editing)
    }
}

fn first(editor: &Entity<EditorState>, cx: &App) -> (Range<usize>, bool) {
    let found = editor.read(cx).selections().into_iter().next();
    found.unwrap_or((0..0, false))
}

/// Where a word is in the cells, in their order.
fn places<'c>(cells: impl Iterator<Item = (u64, &'c str)>, word: &str) -> Vec<Match> {
    let needle = Needle {
        text: word.to_owned(),
        case: true,
        whole: Some(DEFAULT_SEPARATORS.into()),
    };
    let found = cells.flat_map(|(handle, text)| {
        let hits: Vec<_> = needle.find(text, 0..text.len()).collect();
        hits.into_iter().map(move |hit| (handle, hit))
    });
    found.collect()
}

/// The next match after one, around the end, that isn't held yet.
fn next(all: &[Match], last: Option<&Match>, is_held: impl Fn(&Match) -> bool) -> Option<Match> {
    let at = last.and_then(|last| all.iter().position(|found| found == last));
    let at = at.map_or(0, |at| at + 1);
    let (before, after) = all.split_at(at);
    let mut order = after.iter().chain(before);
    order.find(|found| !is_held(found)).cloned()
}

/// The moment that undoing or redoing a step of the anchor leads to.
fn moment(
    trail: &[Vec<Moment>],
    now: usize,
    undo: bool,
    is: impl Fn(&[Moment]) -> bool,
) -> Option<usize> {
    if undo {
        trail[..now].iter().rposition(|cells| is(cells))
    } else {
        let later = trail.get(now + 1..)?.iter().position(|cells| is(cells));
        later.map(|index| now + 1 + index)
    }
}

impl Notebook {
    fn held_cell(&self, handle: u64) -> Option<&Cell> {
        self.cells.iter().find(|cell| cell.handle == handle)
    }

    fn sent_texts(&self) -> impl Iterator<Item = (u64, &str)> {
        let cells = self.cells.iter();
        cells.map(|cell| (cell.handle, cell.sent.as_ref()))
    }

    /// Whether a cell has cursors that another cell types for.
    pub(super) fn follows_cursors(&self, handle: u64) -> bool {
        (self.session.as_deref()).is_some_and(|session| session.follows(handle))
    }

    /// The cell with this editor, if it has cursors of the session.
    fn held_by(&self, editor: &Entity<EditorState>) -> Option<(u64, &Session)> {
        let session = self.session.as_deref()?;
        let cell = self.cells.iter().find(|cell| cell.editor == *editor)?;
        let held = session.cells.iter().any(|held| held.handle == cell.handle);
        held.then_some((cell.handle, session))
    }

    fn moments(&self, session: &Session, cx: &App) -> Vec<Moment> {
        let cells = session.cells.iter().map(|held| {
            self.held_cell(held.handle)
                .map_or_else(Moment::default, |cell| {
                    let editor = cell.editor.read(cx);
                    (editor.value(), editor.selections())
                })
        });
        cells.collect()
    }
}

impl Workbench {
    pub(super) fn has_cell_cursors(&self) -> bool {
        self.settings.get(ENABLED, "") == true
    }

    pub(super) fn cursors_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.has_cell_cursors() && id != EXIT {
            return;
        }
        let Some(book) = self.book() else { return };
        if book.is_interactive() {
            return;
        }
        let state = book.session.as_deref().map(Session::state);
        match (id, state) {
            (NEXT, None) => self.begin_cursors(false, w, cx),
            (NEXT, Some(1)) => self.next_cursor(w, cx),
            (ALL, None) if book.in_find_box(w, cx) => self.take_hits(w, cx),
            (ALL, None) => self.begin_cursors(true, w, cx),
            (ALL, Some(1)) => self.all_cursors(cx),
            (EXIT, Some(_)) => self.end_cursors(self.active, true, cx),
            (DELETE_LEFT, Some(_)) => {
                self.editor_command("deleteLeft", &Value::Null, false, w, cx);
            }
            (DELETE_RIGHT, Some(_)) => {
                self.editor_command("deleteRight", &Value::Null, false, w, cx);
            }
            _ => {}
        }
    }

    /// Select the word at the cursor, or that word in all cells.
    fn begin_cursors(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book().filter(|book| book.in_text) else {
            return;
        };
        let Some(cell) = book.cells.get(book.selection.focus) else {
            return;
        };
        let word = multi_cursor::word(&cell.sent, first(&cell.editor, cx).0.start);
        if word.is_empty() || cell.editor.read(cx).is_composing() {
            return;
        }
        let (handle, editor) = (cell.handle, cell.editor.clone());
        let text = cell.sent[word.clone()].to_owned();
        let total = places(book.sent_texts(), &text).len();
        let mut session = Session::new(handle, text, total);
        if !all {
            let cursors = vec![(word.clone(), false)];
            editor.update(cx, |state, cx| state.set_selections(cursors.clone(), cx));
            session.at = cursors;
            session.hold(cell, vec![word.clone()], cx);
            session.last = Some((handle, word));
        }
        book.session = Some(session);
        if all {
            self.all_cursors(cx);
        }
        w.focus(&editor.focus_handle(cx), cx);
        cx.notify();
    }

    /// Select the next match too. It can be in another cell, which becomes the
    /// anchor.
    fn next_cursor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let Some(session) = book.session.as_deref() else {
            return;
        };
        let held: usize = session.cells.iter().map(|held| held.matches.len()).sum();
        if held >= session.total {
            return;
        }
        let all = places(book.sent_texts(), &session.word);
        let Some(found) = next(&all, session.last.as_ref(), |found| session.is_held(found)) else {
            return;
        };
        let (handle, range) = found.clone();
        let Some(index) = book.cells.iter().position(|cell| cell.handle == handle) else {
            return;
        };
        let moves = !session.is_anchor(handle);
        let held = session.cells.iter().find(|held| held.handle == handle);
        let old = held.map(|held| held.matches.clone()).unwrap_or_default();
        let matches: Vec<_> = std::iter::once(range).chain(old).collect();
        let cursors: Ranges = matches.iter().map(|range| (range.clone(), false)).collect();
        let cell = &book.cells[index];
        let editor = cell.editor.clone();
        if let Some(mut session) = book.session.take() {
            session.hold(&book.cells[index], matches, cx);
            session.anchor = handle;
            session.last = Some(found);
            session.at = cursors.clone();
            book.session = Some(session);
        }
        if moves {
            let place = {
                let text = editor.read(cx).text();
                let (range, _) = &cursors[0];
                (Pos::at(text, range.start), Pos::at(text, range.end))
            };
            self.edit_cell_at(index, place, w, cx);
        }
        editor.update(cx, |state, cx| state.set_selections(cursors, cx));
        cx.notify();
    }

    /// Select the word in all cells. The keyboard stays where it is.
    fn all_cursors(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let Some(session) = book.session.as_deref() else {
            return;
        };
        // The matches of the find box have no word.
        if !session.word.is_empty() {
            let all = places(book.sent_texts(), &session.word);
            self.hold_all(all, cx);
        }
    }

    fn hold_all(&mut self, all: Vec<Match>, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let Some(mut session) = book.session.take() else {
            return;
        };
        for cell in &book.cells {
            let own = all.iter().filter(|(handle, _)| *handle == cell.handle);
            let matches: Vec<_> = own.map(|(_, range)| range.clone()).collect();
            if matches.is_empty() {
                continue;
            }
            let cursors: Ranges = matches.iter().map(|range| (range.clone(), false)).collect();
            session.hold(cell, matches, cx);
            if session.is_anchor(cell.handle) {
                session.at = cursors.clone();
            }
            let editor = &cell.editor;
            editor.update(cx, |state, cx| state.set_selections(cursors, cx));
        }
        session.last = all.last().cloned();
        book.session = Some(session);
        cx.notify();
    }

    /// Select what the find box has found in the texts of the cells.
    fn take_hits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let hits = book.find.as_deref().map(find::Find::in_texts);
        let hits = hits.unwrap_or_default();
        let Some((handle, range)) = hits.first().cloned() else {
            return;
        };
        let Some(index) = book.cells.iter().position(|cell| cell.handle == handle) else {
            return;
        };
        let text = book.cells[index].editor.read(cx).text();
        let place = (Pos::at(text, range.start), Pos::at(text, range.end));
        // Cells remember the cursor from before the session.
        book.session = Some(Session::new(handle, String::new(), 0));
        self.hold_all(hits.clone(), cx);
        self.edit_cell_at(index, place, w, cx);
        self.hold_all(hits, cx);
    }

    /// Give each cell one cursor again, and make one step of all edits.
    pub(super) fn end_cursors(&mut self, ix: usize, restores: bool, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let Some(session) = book.session.take() else {
            return;
        };
        let mut typed = Vec::new();
        for (index, held) in session.cells.iter().enumerate() {
            let Some(cell) = book.held_cell(held.handle) else {
                continue;
            };
            if let Some((before, _)) = session.trail.first().and_then(|cells| cells.get(index))
                && *before != cell.sent
            {
                typed.push(arrange::Typed {
                    handle: held.handle,
                    before: before.clone(),
                    after: cell.sent.clone(),
                });
            }
            if restores || !session.is_anchor(held.handle) {
                let cursors = vec![held.initial.clone()];
                let editor = &cell.editor;
                editor.update(cx, |state, cx| state.set_selections(cursors, cx));
            }
        }
        if !typed.is_empty() {
            book.record_typed(typed);
        }
        cx.notify();
    }

    /// The text of a cell changed. The other cells follow the anchor.
    pub(in crate::workbench) fn cells_edited(
        &mut self,
        ix: usize,
        old: &SharedString,
        is_replayed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let Some(doc) = book.text() else { return };
        let (editor, new) = (doc.editor.clone(), doc.text.clone());
        self.note_run(ix, (old, &new), is_replayed);
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let anchor = book.held_by(&editor);
        if !anchor.is_some_and(|(handle, session)| session.is_anchor(handle)) {
            return;
        }
        let Some(mut session) = book.session.take() else {
            return;
        };
        let (after, is_composing) = {
            let state = editor.read(cx);
            (state.selections(), state.is_composing())
        };
        let before = std::mem::replace(&mut session.at, after.clone());
        if is_composing {
            // Only the first cursor shows this text for now.
            session.composed.get_or_insert((old.clone(), before));
            book.session = Some(session);
            return;
        }
        let (old, before) = (session.composed.take()).unwrap_or_else(|| (old.clone(), before));
        if is_replayed {
            let undo = session.undoing;
            let place = session
                .cells
                .iter()
                .position(|held| session.is_anchor(held.handle));
            let is = |cells: &[Moment]| {
                place
                    .and_then(|place| cells.get(place))
                    .is_some_and(|(text, _)| *text == new)
            };
            let found = moment(&session.trail, session.now, undo, is);
            let Some(found) = found else {
                book.session = Some(session);
                return self.end_cursors(ix, false, cx);
            };
            session.now = found;
            for (held, (_, cursors)) in session.cells.iter_mut().zip(&session.trail[found]) {
                held.initial = cursors.first().cloned().unwrap_or((0..0, false));
            }
            let cells = session.cells.iter().zip(&session.trail[found]);
            let goals = cells
                .filter(|(held, _)| !session.is_anchor(held.handle))
                .filter_map(|(held, (text, cursors))| {
                    Some(Goal {
                        editor: book.held_cell(held.handle)?.editor.clone(),
                        text: text.clone(),
                        cursors: Some(cursors.clone()),
                        look: None,
                    })
                });
            let (goals, id) = (goals.collect(), book.id.clone());
            book.session = Some(session);
            return self.replay_texts(&id, goals, undo, w, cx);
        }
        if old == new {
            book.session = Some(session);
            return;
        }
        if session.trail.is_empty() {
            let mut cells = book.moments(&session, cx);
            let place = session
                .cells
                .iter()
                .position(|held| session.is_anchor(held.handle));
            if let Some(cell) = place.and_then(|place| cells.get_mut(place)) {
                *cell = (old.clone(), before.clone());
            }
            session.trail.push(cells);
        }
        session.is_editing = true;
        for held in &mut session.cells {
            held.matches.clear();
        }
        let stroke = Stroke::between(&old, &before, &new, &after);
        let others = session
            .cells
            .iter()
            .filter(|held| !session.is_anchor(held.handle));
        let others = others.filter_map(|held| book.held_cell(held.handle));
        let others: Vec<_> = others.map(|cell| cell.editor.clone()).collect();
        book.session = Some(session);
        if let Some(stroke) = stroke {
            for editor in &others {
                if !editor.read(cx).is_editable() {
                    continue;
                }
                let (text, cursors) = (editor.read(cx).value(), editor.read(cx).selections());
                let (edits, text, cursors) = stroke.apply(&text, &cursors);
                let keep = tracked::Keep::Offset;
                self.edit_text(editor, &edits, &text, cursors, keep, w, cx);
                self.in_text_of(editor, |app| app.changed(ix, w, cx));
            }
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let Some(mut session) = book.session.take() else {
            return;
        };
        let cells = book.moments(&session, cx);
        for (held, (_, cursors)) in session.cells.iter_mut().zip(&cells) {
            held.initial = cursors.first().cloned().unwrap_or((0..0, false));
        }
        session.trail.truncate(session.now + 1);
        session.trail.push(cells);
        session.now += 1;
        book.session = Some(session);
    }

    /// Whether a cell changes without having the keyboard, because another one
    /// types for it or a step is taken back.
    pub(in crate::workbench) fn follows_cell(
        &self,
        ix: usize,
        editor: &Entity<EditorState>,
        w: &Window,
        cx: &App,
    ) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return false;
        };
        let held = book.held_by(editor);
        held.is_some_and(|(handle, session)| !session.is_anchor(handle))
            || book.replaying > 0 && !editor.focus_handle(cx).is_focused(w)
    }

    /// The cursors of a cell moved without an edit. Returns whether it only
    /// follows another cell.
    pub(in crate::workbench) fn cells_moved(
        &mut self,
        ix: usize,
        editor: &Entity<EditorState>,
        source: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.follows_cell(ix, editor, w, cx) {
            return true;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return false;
        };
        let Some((_, session)) = book.held_by(editor) else {
            return false;
        };
        let state = editor.read(cx);
        let at = state.selections();
        let is_edited = book.text().is_some_and(|doc| doc.text != state.value());
        if is_edited || state.is_composing() || at == session.at || book.replaying > 0 {
            return false;
        }
        if source == "mouse" {
            self.end_cursors(ix, false, cx);
            return false;
        }
        let (Some((from, _)), Some(to)) = (session.at.first(), at.first()) else {
            return false;
        };
        let shift = Shift::between(state.text(), from, to);
        let others = book
            .cells
            .iter()
            .filter(|cell| session.follows(cell.handle));
        for cell in others {
            cell.editor.update(cx, |state, cx| {
                let cursors = shift.apply(state.text(), &state.selections());
                state.set_selections(cursors, cx);
            });
        }
        if let Some(session) = &mut book.session {
            session.at = at;
        }
        false
    }

    /// End this when a command has left the cell. A window only reports that a
    /// text lost the keyboard while it is in front.
    pub(super) fn check_cursors(&mut self, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(book) = self.book() else { return };
        let Some(session) = book.session.as_deref() else {
            return;
        };
        let cell = book.chosen().filter(|_| book.in_text);
        if !cell.is_some_and(|cell| session.is_anchor(cell.handle)) {
            self.end_cursors(ix, true, cx);
        }
    }

    /// The text of a cell lost the keyboard.
    pub(in crate::workbench) fn cell_left(
        &mut self,
        ix: usize,
        editor: &Entity<EditorState>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return;
        };
        let held = book.held_by(editor);
        // Another program can be in front for a while.
        let is_left = held.is_some_and(|(handle, session)| session.is_anchor(handle))
            && !editor.focus_handle(cx).is_focused(w);
        if is_left {
            self.end_cursors(ix, true, cx);
        }
    }

    /// Undo or redo while several cells have cursors. The anchor goes first.
    /// Without a step of its own, the session ends.
    pub(super) fn replays_cursors(
        &mut self,
        editor: &Entity<EditorState>,
        undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let ix = self.active;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return false;
        };
        let held = book.held_by(editor);
        if !held.is_some_and(|(handle, session)| session.is_anchor(handle)) {
            return false;
        }
        let Some(session) = &mut book.session else {
            return false;
        };
        let has_step = match undo {
            true => session.now > 0,
            false => session.now + 1 < session.trail.len(),
        };
        if has_step {
            session.undoing = undo;
        } else {
            self.end_cursors(ix, true, cx);
        }
        has_step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_come_in_the_order_of_the_cells() {
        let cells = [(7, "ab = 1\nabc = ab"), (3, "Ab"), (5, "print(ab)")];
        let all = places(cells.into_iter(), "ab");
        assert_eq!(all, [(7, 0..2), (7, 13..15), (5, 6..8)]);
        let mut held = vec![all[1].clone()];
        let mut order = Vec::new();
        while let Some(found) = next(&all, held.last(), |found| held.contains(found)) {
            order.push(found.clone());
            held.push(found);
        }
        // It goes on at the start of the notebook.
        assert_eq!(order, [all[2].clone(), all[0].clone()]);
        assert_eq!(next(&[], None, |_| false), None);
    }

    #[test]
    fn a_step_of_the_anchor_can_be_several_moments() {
        let trail = ["a", "ab", "abc", "ab", "abd"].map(|text| vec![(text.into(), vec![])]);
        let find = |now, undo, text: &str| {
            moment(&trail, now, undo, |cells: &[Moment]| cells[0].0 == *text)
        };
        assert_eq!(find(4, true, "a"), Some(0));
        assert_eq!(find(4, true, "ab"), Some(3));
        assert_eq!(find(2, true, "ab"), Some(1));
        assert_eq!(find(0, false, "ab"), Some(1));
        assert_eq!(find(1, false, "abd"), Some(4));
        assert_eq!(find(4, false, "a"), None);
        assert_eq!(find(4, true, "x"), None);
    }
}
