//! The first selection is always the active one. GPUI keeps the other
//! cursors in text order and merges duplicates and overlapping selections.
use super::*;
use gpui_kit::component::input::RopeExt;
use std::ops::Range;
use view::selection_layer::Needle;

type Ranges = Vec<(Range<usize>, bool)>;
const NEXT: &str = "editor.action.addSelectionToNextFindMatch";
const PREVIOUS: &str = "editor.action.addSelectionToPreviousFindMatch";
const ALL: &str = "editor.action.selectHighlights";
const ENDS: &str = "editor.action.insertCursorAtEndOfEachLineSelected";
const ABOVE: &str = "editor.action.insertCursorAbove";
const BELOW: &str = "editor.action.insertCursorBelow";
const SINGLE: &str = "removeSecondaryCursors";
const MOVE_NEXT: &str = "editor.action.moveSelectionToNextFindMatch";
const MOVE_PREVIOUS: &str = "editor.action.moveSelectionToPreviousFindMatch";
const CHANGE_ALL: &str = "editor.action.changeAll";
const BOTTOM: &str = "editor.action.addCursorsToBottom";
const TOP: &str = "editor.action.addCursorsToTop";
const FOCUS_NEXT: &str = "editor.action.focusNextCursor";
const FOCUS_PREVIOUS: &str = "editor.action.focusPreviousCursor";

pub(super) fn is_command(cmd: &str) -> bool {
    matches!(
        cmd,
        NEXT | PREVIOUS
            | ALL
            | ENDS
            | ABOVE
            | BELOW
            | SINGLE
            | MOVE_NEXT
            | MOVE_PREVIOUS
            | CHANGE_ALL
            | BOTTOM
            | TOP
            | FOCUS_NEXT
            | FOCUS_PREVIOUS
    )
}

pub(super) fn set(
    editor: &Entity<EditorState>,
    first: (Pos, Pos),
    others: &[(Pos, Pos)],
    cx: &mut Context<Workbench>,
) {
    editor.update(cx, |state, cx| {
        let ranges = std::iter::once(&first)
            .chain(others)
            .map(|&(anchor, active)| {
                let a = anchor.byte(state.text());
                let b = active.byte(state.text());
                (a.min(b)..a.max(b), a > b)
            })
            .collect::<Vec<_>>();
        if state.selections() == ranges {
            return;
        }
        for p in [first.0, first.1] {
            state.unfold_at(
                lsp_types::Position::new(p.line as u32, p.character as u32),
                cx,
            );
        }
        state.set_selections(ranges, cx);
    });
}

pub(super) fn word(text: &str, at: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let start = text[..at].trim_end_matches(is_word).len();
    let end = text.len() - text[at..].trim_start_matches(is_word).len();
    start..end
}

/// How commands compare text with the selected one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rule {
    case: bool,
    /// The first cursor had no selection, so only whole words count.
    whole: bool,
    most: usize,
}

fn same_text(text: &str, selections: &Ranges, case: bool) -> bool {
    let read = |range: &Range<usize>| &text[range.clone()];
    let first = read(&selections[0].0);
    let lower = (!case).then(|| first.to_lowercase());
    selections.iter().all(|(range, _)| match &lower {
        Some(first) => read(range).to_lowercase() == *first,
        None => read(range) == first,
    })
}

// Only occurrence commands create new matches. A plain extension selection
// request carries exact ranges and never goes through search.
fn occurrences(text: &str, mut selections: Ranges, cmd: &str, rule: Rule) -> Ranges {
    let (first, reversed) = selections[0].clone();
    let needle = if first.is_empty() {
        word(text, first.start)
    } else {
        first.clone()
    };
    if needle.is_empty() {
        return selections;
    }
    if first.is_empty() {
        selections[0] = (needle.clone(), false);
        if cmd != ALL {
            return selections;
        }
    }
    let target = Needle {
        text: text[needle.clone()].to_owned(),
        case: rule.case,
        whole: rule.whole,
    };
    if cmd == ALL {
        let others = target
            .find(text, 0..text.len())
            .filter(|hit| hit.end <= needle.start || hit.start >= needle.end)
            .map(|hit| (hit, false));
        return std::iter::once((needle.clone(), reversed))
            .chain(others.take(rule.most))
            .collect();
    }
    let mut occupied = selections.iter().map(|(r, _)| r).collect::<Vec<_>>();
    occupied.sort_by_key(|r| r.start);
    let free = |hit: &Range<usize>| {
        let i = occupied.partition_point(|r| r.end <= hit.start);
        occupied.get(i).is_none_or(|r| r.start >= hit.end)
    };
    let before = target.find(text, 0..needle.start);
    let after = target.find(text, needle.end..text.len());
    let next = if cmd == PREVIOUS {
        let (before, after) = (before.collect::<Vec<_>>(), after.collect::<Vec<_>>());
        let hits = before.into_iter().rev().chain(after.into_iter().rev());
        hits.into_iter().find(free)
    } else {
        after.chain(before).find(free)
    };
    if let Some(hit) = next {
        selections.insert(0, (hit, reversed));
    }
    selections
}

/// Search again from the active selection and give up that selection.
fn move_match(text: &str, selections: Ranges, cmd: &str, rule: Rule) -> Ranges {
    let count = selections.len();
    let mut next = occurrences(
        text,
        selections,
        if cmd == MOVE_NEXT { NEXT } else { PREVIOUS },
        rule,
    );
    if next.len() > count {
        next.remove(1);
    }
    next
}

/// Make the following cursor in the text the active one.
fn focus(mut selections: Ranges, next: bool) -> Ranges {
    let active = selections[0].0.start;
    selections.sort_by_key(|(r, _)| r.start);
    let at = selections.iter().position(|(r, _)| r.start == active);
    let count = selections.len();
    let to = at.unwrap_or(0) + if next { 1 } else { count - 1 };
    selections.rotate_left(to % count);
    selections
}

fn update(state: &EditorState, text: &str, cmd: &str, rule: Rule) -> Ranges {
    let mut selections = state.selections();
    let rope = state.text();
    match cmd {
        SINGLE => selections.truncate(1),
        CHANGE_ALL => return occurrences(text, selections, ALL, rule),
        MOVE_NEXT | MOVE_PREVIOUS => return move_match(text, selections, cmd, rule),
        NEXT | PREVIOUS if !rule.whole && !same_text(text, &selections, rule.case) => {
            for (range, reversed) in selections.iter_mut().filter(|(r, _)| r.is_empty()) {
                (*range, *reversed) = (word(text, range.start), false);
            }
        }
        FOCUS_NEXT | FOCUS_PREVIOUS => return focus(selections, cmd == FOCUS_NEXT),
        TOP | BOTTOM => {
            // Repeat the active selection's columns on every line to the edge.
            let (start, end) = (
                Pos::at(rope, selections[0].0.start),
                Pos::at(rope, selections[0].0.end),
            );
            let line = |line: usize| {
                let at = |character| Pos { line, character }.byte(rope);
                let (a, b) = (at(start.character), at(end.character));
                (a.min(b)..a.max(b), a > b)
            };
            return if cmd == TOP {
                let lines = (0..=start.line).rev();
                lines.take(rule.most + 1).map(line).collect()
            } else {
                (start.line..rope.lines_len())
                    .take(rule.most + 1)
                    .map(line)
                    .collect()
            };
        }
        ABOVE | BELOW => {
            let (range, reversed) = &selections[0];
            let mut point = Pos::at(rope, if *reversed { range.start } else { range.end });
            let Some(line) = point
                .line
                .checked_add_signed(if cmd == ABOVE { -1 } else { 1 })
            else {
                return selections;
            };
            if line >= rope.lines_len() {
                return selections;
            }
            point.line = line;
            let i = point.byte(rope);
            selections.insert(0, (i..i, false));
        }
        ENDS => {
            let mut result = Vec::new();
            for (range, _) in selections {
                let start = rope.offset_to_point(range.start).row;
                let last = rope.offset_to_point(range.end);
                let end = if last.column == 0 && last.row > start {
                    last.row - 1
                } else {
                    last.row
                };
                for line in start..=end {
                    if result.len() > rule.most {
                        return result;
                    }
                    let i = rope.line_end_offset(line);
                    result.push((i..i, false));
                }
            }
            return result;
        }
        _ => return occurrences(text, selections, cmd, rule),
    }
    selections
}

impl Workbench {
    pub(super) fn multi_cursor(
        &mut self,
        cmd: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (editor, text, path, language) = match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) => (&doc.editor, &doc.text, doc.path.as_deref(), doc.language()),
            Some(Tab::Virtual(doc)) => (&doc.editor, &doc.text, None, doc.language.as_str()),
            _ => return false,
        };
        let state = editor.read(cx);
        if !is_command(cmd) || state.is_composing() || state.value() != *text {
            return false;
        }
        let old = state.selections();
        let finds = matches!(
            cmd,
            NEXT | PREVIOUS | ALL | MOVE_NEXT | MOVE_PREVIOUS | CHANGE_ALL
        );
        let whole = finds
            && (old.len() == 1 && old[0].0.is_empty()
                || self.echoes.has_words(editor.entity_id(), &old));
        let case = self.settings.matches_case(path, language);
        let rule = Rule {
            case: whole || case.unwrap_or_else(|| finder::matches_case(editor, cx)),
            whole,
            most: self.settings.most_cursors(path, language),
        };
        let mut selections = update(state, text, cmd, rule);
        let is_limited = selections.len() > rule.most;
        selections.truncate(rule.most);
        let editor = editor.clone();
        editor.update(cx, |state, cx| state.set_selections(selections, cx));
        let words = whole.then(|| editor.read(cx).selections());
        self.echoes.keep_words(editor.entity_id(), words);
        window.focus(&editor.focus_handle(cx), cx);
        if is_limited {
            self.message("info", selecting::limited(rule.most), cx);
        }
        // A command invoked by an extension may inspect its new selections
        // as soon as the native reply arrives. Publish the changes first.
        match &mut self.tabs[self.active] {
            Tab::Doc(doc) if doc.key().is_some() => {
                if doc.capture_selections(cx)
                    && let Some(host) = &self.host
                {
                    host.send(doc.selection_event("command"));
                }
            }
            Tab::Virtual(_) => self.virtual_selection(self.active, cx),
            _ => {}
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXACT: Rule = Rule {
        case: true,
        whole: false,
        most: 100,
    };

    fn occurrences(text: &str, selections: Ranges, cmd: &str) -> Ranges {
        super::occurrences(text, selections, cmd, EXACT)
    }

    fn move_match(text: &str, selections: Ranges, cmd: &str) -> Ranges {
        super::move_match(text, selections, cmd, EXACT)
    }

    #[test]
    fn occurrences_follow_the_rule_for_case_and_words() {
        let text = "old Old bold old";
        let find = |cmd, case, whole, most| {
            let rule = Rule { case, whole, most };
            let found = super::occurrences(text, vec![(0..3, false)], cmd, rule);
            let starts = found.into_iter().map(|(range, _)| range.start);
            starts.collect::<Vec<_>>()
        };
        assert_eq!(find(ALL, true, false, 100), [0, 9, 13]);
        assert_eq!(find(ALL, false, false, 100), [0, 4, 9, 13]);
        assert_eq!(find(ALL, true, true, 100), [0, 13]);
        // One more than the limit tells that there were too many.
        assert_eq!(find(ALL, false, false, 2), [0, 4, 9]);
        assert_eq!(find(NEXT, false, false, 100), [4, 0]);
        assert_eq!(find(NEXT, true, true, 100), [13, 0]);
        assert_eq!(find(PREVIOUS, true, false, 100), [13, 0]);
        assert!(same_text(text, &vec![(0..3, false), (4..7, false)], false));
        assert!(!same_text(text, &vec![(0..3, false), (4..7, false)], true));
    }

    #[test]
    fn selection_wrap_preserves_primary_direction_and_skips_duplicates() {
        let text = "cat 🙂 cat cat";
        let first = vec![(9..12, true)];
        let second = occurrences(text, first.clone(), NEXT);
        assert_eq!(second, vec![(13..16, true), (9..12, true)]);
        let third = occurrences(text, second, NEXT);
        assert_eq!(third, vec![(0..3, true), (13..16, true), (9..12, true)]);
        assert_eq!(occurrences(text, third.clone(), NEXT), third);
        assert_eq!(occurrences(text, first, PREVIOUS)[0], (0..3, true));
    }

    #[test]
    fn matches_move_and_cursors_take_turns() {
        let text = "cat cat cat";
        let first = vec![(0..3, false)];
        assert_eq!(move_match(text, first.clone(), MOVE_NEXT), [(4..7, false)]);
        assert_eq!(move_match(text, first, MOVE_PREVIOUS), [(8..11, false)]);
        let two = vec![(4..7, false), (0..3, false)];
        assert_eq!(
            move_match(text, two, MOVE_NEXT),
            [(8..11, false), (0..3, false)]
        );
        let all = vec![(0..3, false), (4..7, false), (8..11, false)];
        assert_eq!(move_match(text, all.clone(), MOVE_NEXT), all);
        assert_eq!(
            move_match(text, vec![(1..1, false)], MOVE_NEXT),
            [(0..3, false)]
        );

        // GPUI keeps the other cursors in text order, whatever the active one.
        let next = focus(vec![(4..4, false), (0..0, false), (8..8, false)], true);
        assert_eq!(next[0], (8..8, false));
        assert_eq!(focus(next, true)[0], (0..0, false));
        let previous = focus(vec![(0..0, false), (4..4, false)], false);
        assert_eq!(previous[0], (4..4, false));
        assert_eq!(focus(vec![(2..2, false)], true), [(2..2, false)]);
    }

    #[test]
    fn empty_caret_expands_to_a_word_before_selecting_more() {
        let text = "变量_2 变量_2";
        assert_eq!(
            occurrences(text, vec![(3..3, false)], NEXT),
            vec![(0..8, false)]
        );
        assert_eq!(
            occurrences(text, vec![(12..12, false)], ALL),
            vec![(9..17, false), (0..8, false)]
        );
    }
}
