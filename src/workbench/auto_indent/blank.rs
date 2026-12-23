//! Lines that hold nothing but the indentation the editor gave them. The next
//! edit elsewhere empties them, as in the text model of VS Code.
use super::*;
use document::{Before, Tracked};
use gpui::{EntityId, Focusable, Global, WeakEntity};
use gpui_kit::component::input::{Redo, Rope, RopeExt, Undo};
use std::collections::{HashMap, VecDeque};
use unicode_segmentation::UnicodeSegmentation;

/// The lines in one editor, as long as it holds this text.
struct Pending {
    editor: WeakEntity<EditorState>,
    text: Rope,
    rows: Vec<usize>,
}

/// A step that did nothing but empty such lines. It belongs to the step after
/// it, which the editor makes itself.
struct Step {
    editor: WeakEntity<EditorState>,
    before: Rope,
    after: Rope,
}

#[derive(Default)]
struct Memory {
    pending: HashMap<EntityId, Pending>,
    steps: VecDeque<Step>,
    /// What an editor held before the character that is typed right after such
    /// a step.
    before: Option<(EntityId, Before)>,
}

impl Global for Memory {}

const STEPS: usize = 200;

fn is_same(a: &Rope, b: &Rope) -> bool {
    a.len() == b.len() && a == b
}

fn is_blank(line: &str) -> bool {
    leading(line).len() == line.len()
}

/// The text of a line, without what ends it.
fn line_span(text: &Rope, row: usize) -> Range<usize> {
    let start = text.line_start_offset(row);
    let next = row + 1;
    let end = match next < text.lines_len() {
        true => text.line_start_offset(next) - 1,
        false => text.len(),
    };
    start..end
}

fn rows_of(text: &Rope, range: &Range<usize>) -> Range<usize> {
    let row = |at| text.offset_to_point(at).row;
    row(range.start)..row(range.end) + 1
}

fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The lines among these that some edits leave alone, if there is an edit at
/// every cursor.
fn left_over(
    text: &Rope,
    rows: &[usize],
    edits: &[(Range<usize>, &str)],
    carets: &Ranges,
) -> Vec<Range<usize>> {
    let edited = edits.iter().map(|(range, _)| rows_of(text, range));
    let edited = edited.collect::<Vec<_>>();
    let is_near = |(caret, _): &(Range<usize>, bool)| {
        let caret = rows_of(text, caret);
        edited.iter().any(|rows| overlap(rows, &caret))
    };
    if !carets.iter().all(is_near) {
        return Vec::new();
    }
    let spans = rows.iter().filter_map(|&row| {
        let span = line_span(text, row);
        let is_kept = edits.iter().zip(&edited).any(|((range, new), rows)| {
            // Lines that are added above or below do not count.
            let below = range.start == span.end && new.starts_with('\n');
            let above = range.start == span.start && new.ends_with('\n');
            rows.contains(&row) && !(range.is_empty() && (below || above))
        });
        (!is_kept && !span.is_empty()).then_some(span)
    });
    spans.collect()
}

/// The lines that hold only what these edits have added to them.
fn added(old: &Rope, new: &Rope, edits: &[(Range<usize>, String)]) -> Vec<usize> {
    let mut rows = Vec::new();
    let mut shift = 0isize;
    for (range, text) in edits {
        let start = range.start.strict_add_signed(shift);
        shift += text.len() as isize - range.len() as isize;
        if !range.is_empty() {
            continue;
        }
        let first = new.offset_to_point(start).row;
        for row in rows_of(new, &(start..start + text.len())) {
            let line = new.slice(line_span(new, row)).to_string();
            let is_known = row == first && {
                let row = old.offset_to_point(range.start).row;
                let before = old.slice(line_span(old, row)).to_string();
                !is_blank(&before) || before == line
            };
            if !is_known && !line.is_empty() && is_blank(&line) && !rows.contains(&row) {
                rows.push(row);
            }
        }
    }
    rows
}

/// Empty some lines in the same change.
fn merge(mut change: Change, spans: Vec<Range<usize>>) -> Change {
    for span in spans {
        let edits = &change.edits;
        let is_before =
            |(range, _): &(Range<usize>, String)| (range.start, range.end) < (span.start, span.end);
        let at = edits.partition_point(is_before);
        let growth =
            |(range, text): &(Range<usize>, String)| text.len() as isize - range.len() as isize;
        let shift = edits[..at].iter().map(growth).sum::<isize>();
        let start = span.start.strict_add_signed(shift);
        let end = start + span.len();
        for (range, _) in &mut change.ranges {
            for place in [&mut range.start, &mut range.end] {
                if *place >= end {
                    *place -= span.len();
                } else if *place > start {
                    *place = start;
                }
            }
        }
        change.edits.insert(at, (span, String::new()));
    }
    change
}

/// Whether an editor has such lines.
pub(in crate::workbench) fn is_pending(editor: &Entity<EditorState>, cx: &App) -> bool {
    let memory = cx.try_global::<Memory>();
    let pending = memory.and_then(|memory| memory.pending.get(&editor.entity_id()));
    pending.is_some_and(|pending| {
        let state = editor.read(cx);
        // What an input method shows is taken back before its text is typed.
        state.is_composing() || is_same(&pending.text, state.text())
    })
}

fn take(editor: &Entity<EditorState>, cx: &mut App) -> Option<Pending> {
    let text = editor.read(cx).text().clone();
    let pending = cx
        .default_global::<Memory>()
        .pending
        .remove(&editor.entity_id());
    pending.filter(|pending| is_same(&pending.text, &text))
}

/// Add to a change what it leaves behind.
pub(in crate::workbench) fn join(
    editor: &Entity<EditorState>,
    change: Change,
    cx: &mut App,
) -> Change {
    if change.edits.is_empty() {
        return change;
    }
    let Some(pending) = take(editor, cx) else {
        return change;
    };
    let edits = change
        .edits
        .iter()
        .map(|(range, text)| (range.clone(), text.as_str()));
    let edits = edits.collect::<Vec<_>>();
    let carets = editor.read(cx).selections();
    let spans = left_over(&pending.text, &pending.rows, &edits, &carets);
    merge(change, spans)
}

/// The same for a change that is known by the text it leads to.
pub(in crate::workbench) fn join_text(
    editor: &Entity<EditorState>,
    old: &str,
    new: String,
    ranges: Ranges,
    cx: &mut App,
) -> (String, Ranges) {
    if !is_pending(editor, cx) {
        return (new, ranges);
    }
    let edits = Tracked::between(old, &new);
    let edits = edits
        .iter()
        .map(|edit| (edit.old.clone(), new[edit.new.clone()].to_owned()));
    let edits = edits.collect();
    join(editor, Change { edits, ranges }, cx).apply(old)
}

/// Remember the lines that hold only what these edits have added.
fn remember(
    editor: &Entity<EditorState>,
    old: &Rope,
    edits: &[(Range<usize>, String)],
    cx: &mut App,
) {
    let text = editor.read(cx).text().clone();
    let rows = added(old, &text, edits);
    let all = &mut cx.default_global::<Memory>().pending;
    all.retain(|_, pending| pending.editor.is_upgradable());
    if !rows.is_empty() {
        let editor_id = editor.entity_id();
        let editor = editor.downgrade();
        all.insert(editor_id, Pending { editor, text, rows });
    }
}

/// What an editor itself is about to change around a cursor.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::workbench) enum Reach {
    Typed,
    Before,
    After,
}

impl Reach {
    pub(super) fn around(self, text: &str, at: usize) -> Range<usize> {
        let length = |letter: Option<&str>| letter.map_or(0, str::len);
        match self {
            Self::Typed => at..at,
            Self::Before => at - length(text[..at].graphemes(true).next_back())..at,
            Self::After => at..at + length(text[at..].graphemes(true).next()),
        }
    }
}

/// Empty the lines that the editor's next edit leaves behind. Undoing that edit
/// brings them back.
pub(in crate::workbench) fn clear(
    editor: &Entity<EditorState>,
    reach: Reach,
    w: &mut Window,
    cx: &mut App,
) {
    if !is_pending(editor, cx) || !editor.read(cx).is_editable() {
        return;
    }
    let Some(pending) = take(editor, cx) else {
        return;
    };
    let state = editor.read(cx);
    let (text, carets) = (state.value(), state.selections());
    let edits = carets.iter().map(|(range, _)| match range.is_empty() {
        true => (reach.around(&text, range.start), "x"),
        false => (range.clone(), "x"),
    });
    let spans = left_over(
        &pending.text,
        &pending.rows,
        &edits.collect::<Vec<_>>(),
        &carets,
    );
    if spans.is_empty() {
        return;
    }
    let ranges = Tracked::new(spans.iter().map(|span| (span.clone(), 0))).follow(&carets);
    let edits = spans
        .into_iter()
        .map(|span| (span, String::new()))
        .collect();
    apply(editor, Change { edits, ranges }, w, cx);
    let state = editor.read(cx);
    let (after, typed) = (state.text().clone(), Before::editor(state));
    let memory = cx.default_global::<Memory>();
    memory.before = (reach == Reach::Typed).then(|| (editor.entity_id(), typed));
    memory.steps.retain(|step| step.editor.is_upgradable());
    memory.steps.truncate(STEPS - 1);
    memory.steps.push_front(Step {
        editor: editor.downgrade(),
        before: pending.text,
        after,
    });
}

/// What an editor held before a typed character, if there was such a step in
/// between.
pub(super) fn before_typing(editor: &Entity<EditorState>, cx: &mut App) -> Option<Before> {
    let before = cx.default_global::<Memory>().before.take();
    let is_this = |(id, _): &(EntityId, Before)| *id == editor.entity_id();
    before.filter(is_this).map(|(_, before)| before)
}

/// Call this before an editor undoes or redoes a step. It goes on with the
/// other half of a step that cleared lines.
pub(in crate::workbench) fn replay(
    editor: &Entity<EditorState>,
    undo: bool,
    w: &mut Window,
    cx: &mut App,
) {
    let id = editor.entity_id();
    let memory = cx.default_global::<Memory>();
    memory.pending.remove(&id);
    if !memory
        .steps
        .iter()
        .any(|step| step.editor.entity_id() == id)
    {
        return;
    }
    let old = editor.read(cx).text().clone();
    let editor = editor.clone();
    w.defer(cx, move |w, cx| {
        let new = editor.read(cx).text().clone();
        let mut steps = cx.default_global::<Memory>().steps.iter();
        let step = steps.find(|step| {
            step.editor.entity_id() == id
                && is_same(&step.after, &new)
                && undo != is_same(&step.before, &old)
        });
        let Some(before) = step.map(|step| step.before.clone()) else {
            return;
        };
        let focus = editor.focus_handle(cx);
        if !undo {
            return focus.dispatch_action(&Redo, w, cx);
        }
        focus.dispatch_action(&Undo, w, cx);
        w.defer(cx, move |w, cx| {
            // The same text can also come from somebody who deleted what they
            // had typed. Then this was a step of its own.
            if !is_same(editor.read(cx).text(), &before) {
                focus.dispatch_action(&Redo, w, cx);
            }
        });
    });
}

impl Workbench {
    /// Make a change that can add lines with nothing but indentation.
    pub(in crate::workbench) fn indent(
        &self,
        editor: &Entity<EditorState>,
        change: Change,
        w: &mut Window,
        cx: &mut App,
    ) {
        let trims = self.typing_target(editor).is_some_and(|target| {
            let path = target.path.as_deref();
            self.settings
                .at(path, "editor.trimAutoWhitespace", &target.language)
                != false
        });
        let old = editor.read(cx).text().clone();
        let change = join(editor, change, cx);
        let edits = trims.then(|| change.edits.clone());
        apply(editor, change, w, cx);
        if let Some(edits) = edits {
            remember(editor, &old, &edits, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::tests::{mark, parse},
        *,
    };

    fn read(text: &str) -> (Rope, Ranges) {
        let (text, ranges) = parse(text);
        (Rope::from(text.as_str()), ranges)
    }

    /// Insert a text at every cursor.
    fn insert(text: &str, new: &str, rows: &[usize]) -> (String, Vec<usize>) {
        let (old, carets) = read(text);
        let edits = carets
            .iter()
            .map(|(range, _)| (range.clone(), new.to_owned()));
        let edits = edits.collect::<Vec<_>>();
        let ranges = carets.iter().enumerate().map(|(i, (range, _))| {
            let at = range.start + new.len() * (i + 1);
            (at..at, false)
        });
        let ranges = ranges.collect();
        let borrowed = edits
            .iter()
            .map(|(range, text)| (range.clone(), text.as_str()));
        let spans = left_over(&old, rows, &borrowed.collect::<Vec<_>>(), &carets);
        let change = merge(Change { edits, ranges }, spans);
        let edits = change.edits.clone();
        let (next, ranges) = change.apply(&old.to_string());
        let rows = added(&old, &Rope::from(next.as_str()), &edits);
        (mark(&next, &ranges), rows)
    }

    #[test]
    fn enter_empties_the_line_it_leaves() {
        // removeAutoWhitespace on: test 1
        let first = insert("    some line |", "\n    ", &[]);
        assert_eq!(first, ("    some line \n    |".into(), vec![1]));
        let second = insert(&first.0, "\n    ", &first.1);
        assert_eq!(second, ("    some line \n\n    |".into(), vec![2]));
        let more = insert(&second.0, "    ", &second.1);
        assert_eq!(more, ("    some line \n\n        |".into(), vec![2]));
        let last = insert(&more.0, "\n        ", &more.1);
        assert_eq!(last, ("    some line \n\n\n        |".into(), vec![3]));
        // Somewhere else in the text.
        let moved = insert("    |some line \n\n\n        ", "\n    ", &[3]);
        assert_eq!(moved, ("    \n    |some line \n\n\n".into(), vec![]));
        // removes only whitespace the cursor added 1
        let first = insert("    |", "\n    ", &[]);
        assert_eq!(first, ("    \n    |".into(), vec![1]));
        assert_eq!(insert(&first.0, "\n    ", &first.1).0, "    \n\n    |");
    }

    #[test]
    fn typing_elsewhere_empties_lines_and_typing_there_keeps_them() {
        assert_eq!(insert("a|\n    \nb", "x", &[1]).0, "ax|\n\nb");
        assert_eq!(insert("a\n    |\nb", "x", &[1]).0, "a\n    x|\nb");
        assert_eq!(insert("a|\n    \nb|\n  ", "x", &[1, 3]).0, "ax|\n\nbx|\n");
        // Whole lines can be pasted above it.
        let pasted = {
            let (old, carets) = read("a\n    |\nb");
            let edits = [(2..2, "    c\n")];
            let spans = left_over(&old, &[1], &edits, &carets);
            let change = Change {
                edits: vec![(2..2, "    c\n".into())],
                ranges: vec![(12..12, false)],
            };
            let (text, ranges) = merge(change, spans).apply(&old.to_string());
            mark(&text, &ranges)
        };
        assert_eq!(pasted, "a\n    c\n|\nb");
    }

    #[test]
    fn edits_away_from_a_cursor_leave_everything_alone() {
        // Editor removes auto inserted indentation when formatting on type
        let (text, carets) = read("function foo () {\n    |\n}");
        assert!(left_over(&text, &[1], &[(12..13, "")], &carets).is_empty());
        let (text, carets) = read("a|\n    \nb|");
        assert!(left_over(&text, &[1], &[(1..1, "x")], &carets).is_empty());
        let spans = left_over(&text, &[1], &[(1..1, "x"), (8..8, "x")], &carets);
        assert_eq!((spans.len(), &spans[0]), (1, &(2..6)));
    }

    #[test]
    fn keys_reach_a_letter_at_a_time() {
        let text = "a\ne\u{301}b";
        assert_eq!(Reach::Before.around(text, 5), 2..5);
        assert_eq!(Reach::Before.around(text, 2), 1..2);
        assert_eq!(Reach::Before.around(text, 0), 0..0);
        assert_eq!(Reach::After.around(text, 1), 1..2);
        assert_eq!(Reach::After.around(text, 2), 2..5);
        assert_eq!(Reach::After.around(text, 6), 6..6);
        assert_eq!(Reach::Typed.around(text, 5), 5..5);
    }
}
