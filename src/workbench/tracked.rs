//! Edit text without losing what belongs to it: every cursor, the folds, what
//! extensions have decorated and the place in the file.
use super::{
    auto_indent::{blank, pairs},
    *,
};
use document::{Ranges, Tracked};
use gpui::{App, EntityId, Global, Pixels, WeakEntity};
use gpui_kit::component::input::{FoldRange, InputEdit, InputEditsEvent, Rope, RopeExt};
use std::{collections::VecDeque, ops::Range};

/// Which part of the text stays where it is on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keep {
    /// None, but the cursor is visible afterwards, as after a command.
    Reveal,
    /// None, and nothing scrolls.
    Offset,
    /// The first visible line, as in the other views of a file.
    Top,
    /// The line with the cursor, as after formatting.
    Cursor,
    /// The line where the cursor was, as when a suggestion also adds an import.
    Line,
}

/// The latest change of an editor.
#[derive(Clone)]
struct Change {
    editor: EntityId,
    edits: Tracked,
    /// What the edits led to.
    text: Rope,
    /// A step was undone or redone.
    is_replayed: bool,
}

impl Change {
    /// Whether an event of the editor is about this change.
    fn led_to(&self, editor: &Entity<EditorState>, event: &InputEditsEvent) -> bool {
        let last = event.edits().last();
        self.editor == editor.entity_id() && last.is_some_and(|(_, text)| is_same(text, &self.text))
    }
}

/// It stays here until its document has it.
#[derive(Default)]
struct Trail(Option<Change>);
impl Global for Trail {}

/// The same change, until the next one.
#[derive(Default)]
struct Latest(Option<Change>);
impl Global for Latest {}

/// Say how the text of an editor just changed, before the editor reports it.
pub(super) fn note(editor: &Entity<EditorState>, edits: Tracked, cx: &mut App) {
    pairs::follow(editor, &edits, false, cx);
    leave(editor, edits, false, cx);
}

fn leave(editor: &Entity<EditorState>, edits: Tracked, is_replayed: bool, cx: &mut App) {
    let change = Change {
        editor: editor.entity_id(),
        edits,
        text: editor.read(cx).text().clone(),
        is_replayed,
    };
    cx.set_global(Latest(Some(change.clone())));
    cx.set_global(Trail(Some(change)));
}

/// Whether the change that a document has not taken yet comes from undoing or
/// redoing a step.
pub(super) fn is_replayed(editor: &Entity<EditorState>, cx: &mut App) -> bool {
    let trail = &cx.default_global::<Trail>().0;
    trail
        .as_ref()
        .is_some_and(|change| change.editor == editor.entity_id() && change.is_replayed)
}

/// Whether the edits that led to a text are known already. The editor reports
/// what lies between the first and the last of them as one edit.
fn is_noted(editor: &Entity<EditorState>, event: &InputEditsEvent, cx: &mut App) -> bool {
    let trail = &cx.default_global::<Trail>().0;
    trail
        .as_ref()
        .is_some_and(|change| change.led_to(editor, event))
}

/// The edits that the editor reports as one, even if the document has taken
/// them already.
pub(super) fn parts_of(
    editor: &Entity<EditorState>,
    event: &InputEditsEvent,
    cx: &mut App,
) -> Option<Tracked> {
    let change = cx.default_global::<Latest>().0.as_ref()?;
    let is_one = event.edits().len() == 1 && change.led_to(editor, event);
    (is_one && !change.is_replayed).then(|| change.edits.clone())
}

fn is_same(a: &Rope, b: &Rope) -> bool {
    a.len() == b.len() && a == b
}

/// What undoing or redoing a step can disturb. The editor then replaces
/// everything from the first to the last change of that step.
struct Before {
    editor: EntityId,
    text: Rope,
    /// The edits so far. The editor reports each cursor on its own.
    edits: Vec<(Range<usize>, usize)>,
    folds: Folds,
}

#[derive(Default)]
struct Step {
    before: Option<Before>,
    number: usize,
}
impl Global for Step {}

/// The cursors around the latest steps that the editor made in one piece. It
/// knows only one of them, and only from before such a step.
#[derive(Default)]
struct Memory(VecDeque<Placed>);
impl Global for Memory {}

struct Placed {
    editor: WeakEntity<EditorState>,
    before: (Rope, Ranges),
    after: (Rope, Ranges),
}

impl Memory {
    const STEPS: usize = 200;
    const BYTES: usize = 64 * 1024 * 1024;

    fn add(&mut self, placed: Placed) {
        self.0.retain(|step| step.editor.is_upgradable());
        self.0.push_front(placed);
        let mut bytes = 0;
        let fits = |step: &Placed| {
            bytes += step.before.0.len() + step.after.0.len();
            bytes <= Self::BYTES
        };
        let kept = self.0.iter().take(Self::STEPS).map(fits);
        let kept = kept.take_while(|fits| *fits).count();
        self.0.truncate(kept.max(1));
    }

    /// Where the cursors were when a step led from one text to the other.
    fn find(&self, editor: EntityId, old: &Rope, new: &Rope) -> Option<Ranges> {
        self.0.iter().find_map(|step| {
            let (a, b) = (&step.before, &step.after);
            if step.editor.entity_id() != editor {
                None
            } else if is_same(&b.0, old) && is_same(&a.0, new) {
                Some(a.1.clone())
            } else if is_same(&a.0, old) && is_same(&b.0, new) {
                Some(b.1.clone())
            } else {
                None
            }
        })
    }
}

/// Remember the cursors before and after a step, for undoing and redoing it.
pub(super) fn remember(
    editor: &Entity<EditorState>,
    before: (Rope, Ranges),
    after: Ranges,
    cx: &mut App,
) {
    let after = (editor.read(cx).text().clone(), after);
    let editor = editor.downgrade();
    cx.default_global::<Memory>().add(Placed {
        editor,
        before,
        after,
    });
}

/// Collect the edits of a step that is undone or redone. None if this is
/// something else, and whether that was the last one.
fn collect(editor: &Entity<EditorState>, event: &InputEditsEvent, cx: &mut App) -> Option<bool> {
    let text = editor.read(cx).text().clone();
    let step = cx.default_global::<Step>().before.as_mut();
    let step = step.filter(|step| step.editor == editor.entity_id())?;
    let edits = event.edits().iter().map(|(edit, _)| {
        let old = edit.start_byte..edit.old_end_byte;
        (old, edit.new_end_byte - edit.start_byte)
    });
    step.edits.extend(edits);
    let last = event.edits().last();
    Some(last.is_none_or(|(_, last)| is_same(last, &text)))
}

/// Put cursors and folds back after a step.
fn settle(editor: &Entity<EditorState>, cx: &mut App) {
    const MOST_EDITS: usize = 4000;
    let Some(before) = cx.default_global::<Step>().before.take() else {
        return;
    };
    let (old, new) = (before.text.to_string(), editor.read(cx).value());
    if old == *new {
        return;
    }
    let text = editor.read(cx).text().clone();
    let steps = cx.default_global::<Memory>();
    let ranges = steps.find(editor.entity_id(), &before.text, &text);
    let mut edits = Tracked::between(&old, &new);
    if before.edits.len() <= MOST_EDITS {
        // The editor knows each place, unless it has replaced all of them at
        // once.
        let reported = Tracked::sequence(before.edits);
        if reported.size() < edits.size() && reported.fits(&old, &new) {
            edits = reported;
        }
    }
    editor.update(cx, |state, cx| {
        if let Some(ranges) = ranges {
            state.set_selections(ranges, cx);
        }
        let caret = state.text().offset_to_point(state.cursor()).row;
        before.folds.restore(state, &edits, Some(caret), cx);
    });
    pairs::follow(editor, &edits, false, cx);
    leave(editor, edits, true, cx);
}

/// How the text of an editor changed.
pub(super) fn take(editor: &Entity<EditorState>, old: &str, new: &str, cx: &mut App) -> Tracked {
    let trail = cx.default_global::<Trail>().0.take();
    trail
        .filter(|change| change.editor == editor.entity_id() && change.edits.fits(old, new))
        .map(|change| change.edits)
        .unwrap_or_else(|| Tracked::between(old, new))
}

/// Several cursors edit from the last one to the first, or the other way
/// around. Anything else has to be compared.
fn reported(event: &InputEditsEvent) -> Option<Tracked> {
    // After an input method the editor reports all of the text, which says
    // nothing about the place.
    let is_all = |(edit, text): &(InputEdit, Rope)| {
        let is_replaced = edit.old_end_byte > 0 && edit.new_end_byte > 0;
        is_replaced && edit.start_byte == 0 && edit.new_end_byte == text.len()
    };
    if event.edits().iter().any(is_all) {
        return None;
    }
    let edits = event.edits().iter().map(|(edit, _)| edit);
    let falls = edits
        .clone()
        .zip(edits.clone().skip(1))
        .all(|(a, b)| b.old_end_byte <= a.start_byte);
    if falls {
        let edits = edits.rev().map(|edit| {
            let old = edit.start_byte..edit.old_end_byte;
            (old, edit.new_end_byte - edit.start_byte)
        });
        // Undoing a formatter replaces more than it changes.
        let mut edits = edits.collect::<Vec<_>>();
        edits.retain(|(old, length)| !old.is_empty() || *length > 0);
        let few = |(old, length): &(Range<usize>, usize)| old.len().min(*length) < 80;
        return edits.iter().all(few).then(|| Tracked::new(edits));
    }
    let rises = edits
        .clone()
        .zip(edits.clone().skip(1))
        .all(|(a, b)| b.start_byte >= a.new_end_byte);
    rises.then(|| {
        let mut shift = 0isize;
        Tracked::new(edits.map(|edit| {
            let start = edit.start_byte.saturating_add_signed(-shift);
            let old = start..start + edit.old_end_byte - edit.start_byte;
            let length = edit.new_end_byte - edit.start_byte;
            shift += length as isize - old.len() as isize;
            (old, length)
        }))
    })
}

/// The row that holds its place, and where the editor was scrolled to.
struct View {
    keep: Keep,
    offset: gpui::Point<Pixels>,
    y: f64,
    mark: Option<(usize, usize, f64)>,
}

impl View {
    fn capture(state: &EditorState, keep: Keep) -> Self {
        let y = state.scroll_y_f64();
        let line = state
            .line_height()
            .map_or(0., |line| f64::from(f32::from(line)));
        let at = match keep {
            Keep::Cursor => Some(state.cursor()),
            Keep::Line => {
                let line = state.text().offset_to_point(state.cursor()).row;
                Some(state.text().line_start_offset(line))
            }
            Keep::Top if line > 0. => {
                let row = (-y / line).max(0.) as usize;
                let map = state.display_map();
                Some(if map.wrap_row_count() > 0 {
                    map.display_row_column_to_offset(row, 0)
                } else {
                    let last = state.text().lines_len().saturating_sub(1);
                    state.text().line_start_offset(row.min(last))
                })
            }
            _ => None,
        };
        Self {
            keep,
            offset: state.scroll_offset(),
            y,
            mark: at
                .filter(|_| line > 0.)
                .map(|at| (at, scrolling::row(state, at), line)),
        }
    }

    fn restore(self, state: &mut EditorState, edits: &Tracked, cx: &mut Context<EditorState>) {
        if self.keep == Keep::Reveal {
            return;
        }
        let moved = self.mark.map_or(0., |(at, row, line)| {
            let at = match self.keep {
                Keep::Cursor => state.cursor(),
                _ => edits.place(at, false),
            };
            (scrolling::row(state, at) as f64 - row as f64) * line
        });
        state.set_scroll_offset(self.offset, cx);
        state.set_scroll_y_f64((self.y - moved).min(0.), cx);
    }
}

/// The lines that start and end what is folded. The editor opens every fold
/// that an edit touches.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Folds(Vec<(usize, usize)>);

impl Folds {
    pub(super) fn capture(state: &EditorState) -> Self {
        let last = state.text().lines_len().saturating_sub(1);
        let start = |line: usize| state.text().line_start_offset(line.min(last));
        Self(
            state
                .display_map()
                .folded_ranges()
                .iter()
                .map(|fold| (start(fold.start_line), start(fold.end_line)))
                .collect(),
        )
    }

    /// A fold with the caret in it stays open.
    pub(super) fn restore(
        self,
        state: &mut EditorState,
        edits: &Tracked,
        caret: Option<usize>,
        cx: &mut Context<EditorState>,
    ) {
        let row = |at| state.text().offset_to_point(edits.place(at, false)).row;
        let folds = self
            .0
            .into_iter()
            .map(|(start, end)| (row(start), row(end)))
            .filter(|(start, end)| {
                let hides = |row| *start < row && row <= *end;
                start < end && !caret.is_some_and(hides)
            })
            .collect::<Vec<_>>();
        let lost = |line: &usize| !state.display_map().is_folded_at(*line);
        if !folds.iter().any(|(start, _)| lost(start)) {
            return;
        }
        // The editor finds or asks for the other foldable lines again.
        let mut candidates = state
            .fold_candidates()
            .iter()
            .map(|fold| (fold.start_line, fold.end_line))
            .collect::<BTreeMap<_, _>>();
        candidates.extend(folds.iter().copied());
        let candidates = candidates
            .into_iter()
            .map(|(start, end)| FoldRange::new(start, end))
            .collect();
        state.apply_highlighter_fold_candidates(candidates, cx);
        for (start, _) in folds {
            state.set_folded(start, true, cx);
        }
    }
}

/// Make the edits as one step to undo. Undoing it returns the first cursor to
/// where it is now.
pub(super) fn apply(
    editor: &Entity<EditorState>,
    edits: &Tracked,
    new: &str,
    ranges: Ranges,
    keep: Keep,
    w: &mut Window,
    cx: &mut App,
) {
    let state = editor.read(cx);
    let before = (state.text().clone(), state.selections());
    let after = ranges.clone();
    editor.update(cx, |state, cx| {
        let Some((from, to)) = edits.cover() else {
            state.set_selections(ranges, cx);
            return;
        };
        let locked = !state.is_editable();
        state.set_readonly(false, cx);
        let (view, folds) = (View::capture(state, keep), Folds::capture(state));
        // What was typed before has its own step.
        if let Some((range, reversed)) = state.selections().first().cloned() {
            state.set_selected_range_with_direction(range, reversed, cx);
        }
        let [start, end] = [from.start, from.end].map(|at| state.text().offset_to_position(at));
        let edit = lsp_types::TextEdit {
            range: lsp_types::Range { start, end },
            new_text: new[to].to_owned(),
        };
        state.apply_lsp_edits(&vec![edit], w, cx);
        folds.restore(state, edits, None, cx);
        state.set_selections(ranges, cx);
        view.restore(state, edits, cx);
        state.set_readonly(locked, cx);
    });
    remember(editor, before, after, cx);
    note(editor, edits.clone(), cx);
}

impl Workbench {
    /// Call this before the editor undoes or redoes a step.
    pub(super) fn before_replay(
        &self,
        editor: &Entity<EditorState>,
        undo: bool,
        w: &mut Window,
        cx: &mut App,
    ) {
        let state = editor.read(cx);
        let before = Before {
            editor: editor.entity_id(),
            text: state.text().clone(),
            edits: Vec::new(),
            folds: Folds::capture(state),
        };
        let step = cx.default_global::<Step>();
        let number = step.number + 1;
        *step = Step {
            before: Some(before),
            number,
        };
        // There can be nothing to undo. Events of the editor come first.
        cx.defer(move |cx| {
            cx.defer(move |cx| {
                let step = cx.default_global::<Step>();
                step.before.take_if(|_| step.number == number);
            });
        });
        blank::replay(editor, undo, w, cx);
        self.replay_names(editor, undo, w, cx);
    }

    /// The same as a key handler, which leaves the key to the editor.
    pub(super) fn undoes(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.undoes_cells(editor, true, w, cx) {
            return true;
        }
        self.before_replay(editor, true, w, cx);
        false
    }

    pub(super) fn redoes(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.undoes_cells(editor, false, w, cx) {
            return true;
        }
        self.before_replay(editor, false, w, cx);
        false
    }

    /// Hear from the editor what it changed itself.
    pub(super) fn note_edits(
        &mut self,
        editor: &Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut App,
    ) {
        if let Some(is_last) = collect(editor, event, cx) {
            if is_last {
                settle(editor, cx);
            }
            return;
        }
        let last = event.edits().last().map(|(_, text)| text);
        let is_followed = last.is_some_and(|text| pairs::is_followed(editor, text, cx));
        if is_followed || is_noted(editor, event, cx) {
            return;
        }
        if let Some(edits) = reported(event) {
            pairs::follow(editor, &edits, true, cx);
            leave(editor, edits, false, cx);
        } else {
            // What is known is about an earlier change.
            cx.set_global(Trail(None));
            cx.set_global(Latest(None));
            pairs::forget(editor, cx);
        }
    }

    /// Edit a document. The caller publishes the change.
    #[expect(clippy::too_many_arguments)]
    pub(super) fn edit_text(
        &mut self,
        editor: &Entity<EditorState>,
        edits: &Tracked,
        new: &str,
        ranges: Ranges,
        keep: Keep,
        w: &mut Window,
        cx: &mut App,
    ) {
        apply(editor, edits, new, ranges, keep, w, cx);
    }

    /// Edit a document for an extension, which leaves the cursors to us.
    pub(super) fn edit_for_extension(
        &mut self,
        ix: usize,
        text: &str,
        spans: &[document::Span],
        keep: Option<Keep>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let Some(editor) = self.tabs[ix].text_editor().cloned() else {
            return;
        };
        let state = editor.read(cx);
        let old = state.value();
        let edits =
            Tracked::from_spans(&old, text, spans).unwrap_or_else(|| Tracked::between(&old, text));
        let ranges = edits.follow(&state.selections());
        let keep = keep.unwrap_or_else(|| self.keep(ix, w, cx));
        self.edit_text(&editor, &edits, text, ranges, keep, w, cx);
    }

    /// While a file has several views, the ones without the focus keep the
    /// lines they show.
    fn keep(&self, ix: usize, w: &Window, cx: &App) -> Keep {
        let focused = self.tabs[ix]
            .text_editor()
            .is_some_and(|editor| editor.focus_handle(cx).is_focused(w));
        if focused || self.sibling_view(ix).is_none() {
            Keep::Offset
        } else {
            Keep::Top
        }
    }
}
