//! Commands that change whole lines or the text around a cursor. After
//! linesOperations.ts, copyLinesCommand.ts, sortLinesCommand.ts and
//! trimTrailingWhitespaceCommand.ts of Code - OSS, Copyright (c) Microsoft
//! Corporation, MIT License.
use super::{Op, Op::*, Ranges, case, comments, edits::*};
use crate::workspace::tree::plain_key;
use std::{collections::HashSet, ops::Range};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

pub(super) struct Options<'a> {
    /// A save keeps the spaces in front of the cursors.
    pub auto_save: bool,
    pub separators: &'a str,
}

/// Nothing if there is nothing to do.
type Result = Option<(String, Ranges)>;

pub(super) fn transform(text: &str, ranges: &Ranges, op: Op, options: &Options) -> Result {
    if !comments::valid(text, ranges) {
        return None;
    }
    let model = &Model::new(text);
    let changed = change(model, &model.selections(ranges), op, options);
    Some(changed.unwrap_or_else(|| (text.to_owned(), ranges.clone())))
}

fn change(model: &Model, selections: &[Selection], op: Op, options: &Options) -> Result {
    match op {
        Up | Down => shift(model, selections, op == Down),
        CopyUp | CopyDown | Duplicate => {
            let again = match op {
                Duplicate => vec![false; selections.len()],
                _ => copied(selections),
            };
            let commands = selections
                .iter()
                .zip(again)
                .map(|(selection, again)| match op {
                    Duplicate if !selection.is_empty() => {
                        let end = selection.end();
                        let copy = model.between(selection.start(), end);
                        Some(Command::new(
                            vec![Edit::new(end, end, copy)],
                            Cursor::Selects,
                        ))
                    }
                    _ => Some(copy(model, selection, op != CopyUp, again)),
                });
            run(model, selections, commands.collect())
        }
        Ascending | Descending => sort(model, selections, op == Descending),
        Reverse => reverse(model, selections),
        Unique => unique(model, selections),
        Trim => trim(model, selections, options.auto_save),
        Delete => delete(model, selections),
        Join => join(model, selections),
        Left | Right => delete_all(model, selections, op == Right),
        Transpose => transpose(model, selections),
        Upper | Lower | Title | Camel | Pascal | Snake | Kebab => {
            let edits = selections.iter().filter_map(|selection| {
                let (mut from, mut to) = (selection.start(), selection.end());
                if selection.is_empty() {
                    let line = model.line(from.line);
                    let word = word(line, byte_at(line, from.column), options.separators)?;
                    let column = |byte| at(from.line, units(&line[..byte]));
                    (from, to) = (column(word.start), column(word.end));
                }
                let new = case::transform(model.between(from, to), op);
                Some(Edit::new(from, to, new))
            });
            edit(model, selections, edits.collect(), None)
        }
    }
}

/// The word that a cursor is in or next to.
fn word(line: &str, at: usize, separators: &str) -> Option<Range<usize>> {
    let letter = |c: char| !c.is_whitespace() && !separators.contains(c);
    let start = line[..at].trim_end_matches(letter).len();
    let end = line.len() - line[at..].trim_start_matches(letter).len();
    (start < end).then_some(start..end)
}

/// Without a selection of more lines, some commands are for the whole text.
fn or_all(model: &Model, selections: &[Selection]) -> (Vec<Selection>, bool) {
    match selections {
        [only] if only.one_line() => (vec![model.all()], true),
        _ => (selections.to_vec(), false),
    }
}

/// Lines next to each other move together. VS Code loses all but one of
/// their cursors.
fn shift(model: &Model, selections: &[Selection], down: bool) -> Result {
    let rows = selections.iter().map(|selection| {
        let selection = selection.without_empty_end(model);
        (selection.start().line, selection.end().line)
    });
    let mut parts: Vec<_> = rows.collect();
    parts.sort_unstable();
    parts.dedup_by(|next, last| {
        let meets = last.1 + 1 >= next.0;
        if meets {
            last.1 = last.1.max(next.1);
        }
        meets
    });
    let ends = selections.iter().map(|selection| selection.end().line);
    // Also a selection that ends in front of the last line stays.
    let whole = ends.max() == Some(model.last());
    parts.retain(|&(first, last)| match down {
        true => last + usize::from(whole) < model.last(),
        false => first > 0,
    });
    let edits = parts.iter().map(|&(first, last)| {
        let block = model.between(at(first, 0), model.end(last));
        if down {
            let text = format!("{}\n{block}", model.line(last + 1));
            Edit::new(at(first, 0), model.end(last + 1), text)
        } else {
            let text = format!("{block}\n{}", model.line(first - 1));
            Edit::new(at(first - 1, 0), model.end(last), text)
        }
    });
    let after = selections.iter().map(|selection| {
        let row = selection.start().line;
        let ix = parts.partition_point(|part| part.0 <= row);
        let moves = ix > 0 && row <= parts[ix - 1].1;
        let place = |place: At| match (moves, down) {
            (false, _) => place,
            (_, true) => at(place.line + 1, place.column),
            (_, false) => at(place.line - 1, place.column),
        };
        Selection {
            anchor: place(selection.anchor),
            cursor: place(selection.cursor),
        }
    });
    edit(model, selections, edits.collect(), Some(after.collect()))
}

/// Whether an earlier cursor already copies the same line.
fn copied(selections: &[Selection]) -> Vec<bool> {
    let mut again = vec![false; selections.len()];
    let mut order: Vec<_> = (0..selections.len()).collect();
    order.sort_by_key(|&ix| (selections[ix].start(), selections[ix].end()));
    let mut last = order[0];
    for &ix in &order[1..] {
        if selections[last].end().line == selections[ix].start().line {
            again[last.max(ix)] = true;
            last = last.min(ix);
        } else {
            last = ix;
        }
    }
    again
}

fn copy(model: &Model, whole: &Selection, down: bool, again: bool) -> Command {
    let selection = whole.without_empty_end(model);
    let (first, last) = (selection.start().line, selection.end().line);
    let source = model.between(at(first, 0), model.end(last));
    let edit = if down {
        Edit::new(at(first, 0), at(first, 0), format!("{source}\n"))
    } else {
        Edit::new(model.end(last), model.end(last), format!("\n{source}"))
    };
    let edits = (!again).then_some(edit).into_iter().collect();
    let mut command = Command::new(edits, Cursor::Follows(selection));
    let shortened = usize::from(selection != *whole);
    // Nothing tells an empty line from its copy.
    let next = usize::from(down && source.is_empty());
    if shortened + next > 0 {
        command.then = Some(Box::new(move |result| {
            let (mut start, mut end) = (result.start(), result.end());
            if next > 0 {
                start = at(start.line + 1, 0);
            }
            if shortened + next > 0 {
                end = at(end.line + shortened + next, 0);
            }
            Selection::new(start, end, selection.reversed())
        }));
    }
    command
}

fn sort(model: &Model, selections: &[Selection], descending: bool) -> Result {
    let (chosen, _) = or_all(model, selections);
    let mut commands = vec![];
    for selection in &chosen {
        let (first, end) = (selection.start().line, selection.end());
        let last = if end.column == 0 {
            end.line.checked_sub(1).filter(|&last| first < last)?
        } else {
            end.line
        };
        let old: Vec<_> = (first..=last).map(|line| model.line(line)).collect();
        let mut new = old.clone();
        new.sort_by_cached_key(|line| plain_key(line));
        if descending {
            new.reverse();
        }
        // One of them that has nothing to do stops all.
        if first == last || new == old {
            return None;
        }
        let edit = Edit::new(at(first, 0), model.end(last), new.join("\n"));
        commands.push(Some(Command::new(vec![edit], Cursor::Follows(*selection))));
    }
    run(model, &chosen[..], commands)
}

fn unique(model: &Model, selections: &[Selection]) -> Result {
    if model.text.is_empty() {
        return None;
    }
    let (chosen, all) = or_all(model, selections);
    let (mut edits, mut after, mut gone) = (vec![], vec![], 0);
    for selection in &chosen {
        let (first, last) = (selection.start().line, selection.end().line);
        let mut seen = HashSet::new();
        let lines = (first..=last).map(|line| model.line(line));
        let lines: Vec<_> = lines.filter(|line| seen.insert(*line)).collect();
        let start = first - gone;
        let end = at(start + lines.len() - 1, units(lines[lines.len() - 1]));
        edits.push(Edit::new(at(first, 0), model.end(last), lines.join("\n")));
        after.push(Selection::new(at(start, 0), end, false));
        gone += last - first + 1 - lines.len();
    }
    edit(model, selections, edits, (!all).then_some(after))
}

fn reverse(model: &Model, selections: &[Selection]) -> Result {
    let (chosen, _) = or_all(model, selections);
    let (mut edits, mut after) = (vec![], vec![]);
    for (selection, whole) in chosen.iter().zip(selections) {
        let selection = selection.without_empty_end(model);
        let (first, mut last) = (selection.start().line, selection.end().line);
        if last == model.last() && model.line(last).is_empty() && last > first {
            last -= 1;
        }
        let lines: Vec<_> = (first..=last).rev().map(|line| model.line(line)).collect();
        edits.push(Edit::new(at(first, 0), model.end(last), lines.join("\n")));
        let place = |place: At| match place.line <= last {
            true => at(last - place.line + first, place.column),
            false => place,
        };
        after.push(Selection {
            anchor: place(whole.anchor),
            cursor: place(whole.cursor),
        });
    }
    edit(model, selections, edits, Some(after))
}

fn trim(model: &Model, selections: &[Selection], auto_save: bool) -> Result {
    let mut kept = std::collections::HashMap::new();
    if auto_save {
        for Selection { cursor, .. } in selections {
            let column = kept.entry(cursor.line).or_insert(0);
            *column = cursor.column.max(*column);
        }
    }
    let edits = (0..model.count()).filter_map(|row| {
        let line = model.line(row);
        let rest = units(line.trim_end_matches([' ', '\t']));
        let from = at(row, rest.max(kept.get(&row).copied().unwrap_or(0)));
        let to = model.end(row);
        (from < to).then(|| Edit::new(from, to, ""))
    });
    let command = Command::new(edits.collect(), Cursor::Follows(selections[0]));
    run(model, selections, vec![Some(command)])
}

fn delete(model: &Model, selections: &[Selection]) -> Result {
    if model.text.is_empty() {
        return None;
    }
    let mut parts: Vec<_> = selections
        .iter()
        .map(|selection| {
            let lines = selection.without_empty_end(model);
            let lines = lines.start().line..lines.end().line;
            (lines, selection.cursor.column)
        })
        .collect();
    parts.sort_by_key(|(lines, _)| (lines.start, lines.end));
    parts.dedup_by(|next, last| {
        let meet = last.0.end + 1 >= next.0.start;
        if meet {
            last.0.end = next.0.end;
        }
        meet
    });
    // The active cursor stays the first one.
    let first = selections[0].start().line;
    let first = parts.partition_point(|(lines, _)| lines.start <= first) - 1;
    let (mut edits, mut after, mut gone) = (vec![], vec![], 0);
    for (lines, column) in parts {
        let (mut from, mut to) = (at(lines.start, 0), model.end(lines.end));
        if lines.end < model.last() {
            to = at(lines.end + 1, 0);
        } else if lines.start > 0 {
            from = model.end(lines.start - 1);
        }
        edits.push(Edit::new(from, to, ""));
        after.push(Selection::caret(at(from.line - gone, column)));
        gone += lines.end - lines.start + 1;
    }
    after[..=first].rotate_right(1);
    edit(model, selections, edits, Some(after))
}

fn meet(a: (At, At), b: (At, At)) -> bool {
    a.0.max(b.0) <= a.1.min(b.1)
}

fn delete_all(model: &Model, selections: &[Selection], right: bool) -> Result {
    let first = (selections[0].start(), selections[0].end());
    let mut parts: Vec<_> = selections
        .iter()
        .map(|selection| {
            let (start, end) = (selection.start(), selection.end());
            match (right, selection.is_empty()) {
                (true, false) => (start, end),
                (true, true) if start == model.end(start.line) && start.line < model.last() => {
                    (start, at(start.line + 1, 0))
                }
                (true, true) => (start, model.end(start.line)),
                (false, true) if start.column == 0 && start.line > 0 => {
                    (model.end(start.line - 1), start)
                }
                (false, _) => (at(start.line, 0), end),
            }
        })
        .collect();
    parts.sort();
    parts.dedup_by(|next, last| {
        let meets = meet(*last, *next);
        if meets {
            last.1 = last.1.max(next.1);
        }
        meets
    });
    // The cursors go to the places in the text as it was: only lines that a
    // cursor in the first column removes count.
    let (mut primary, mut after, mut gone) = (None, vec![], 0);
    for &(from, to) in &parts {
        let mut end = from;
        if !right {
            if to.column == 0 && gone > 0 {
                end.line -= gone;
            }
            gone += to.line - from.line;
        }
        let caret = Selection::caret(end);
        if meet((from, to), first) {
            primary = Some(caret);
        } else {
            after.push(caret);
        }
    }
    after.splice(0..0, primary);
    let edits = parts.into_iter().map(|(from, to)| Edit::new(from, to, ""));
    edit(model, selections, edits.collect(), Some(after))
}

fn join(model: &Model, selections: &[Selection]) -> Result {
    let mut primary = selections[0];
    let mut sorted = selections.to_vec();
    sorted.sort_by_key(|selection| (selection.start(), selection.end()));
    let mut parts: Vec<Selection> = vec![];
    for next in sorted {
        let Some(last) = parts.last_mut() else {
            parts.push(next);
            continue;
        };
        let (row, start) = (last.end().line, next.start().line);
        if last.is_empty() && row == start {
            if primary == *last {
                primary = next;
            }
            *last = next;
        } else if start > row + usize::from(last.is_empty()) {
            parts.push(next);
        } else {
            *last = Selection::new(last.start(), next.end(), false);
        }
    }
    let (mut edits, mut after, mut gone) = (vec![], vec![], 0);
    let mut first = primary;
    for selection in parts {
        let (start, end) = (selection.start(), selection.end());
        let last = match selection.one_line() {
            true => (start.line + 1).min(model.last()),
            false => end.line,
        };
        let mut joined = model.line(start.line).to_owned();
        // How much the last line added.
        let mut added = 0;
        for row in start.line + 1..=last {
            let line = model.line(row).trim_start_matches([' ', '\t']);
            if line.is_empty() {
                added = 0;
                continue;
            }
            let mut gap = !joined.is_empty();
            if joined.ends_with([' ', '\t']) {
                gap = false;
                joined.truncate(joined.trim_end().len());
                joined.push(' ');
            }
            if gap {
                joined.push(' ');
            }
            joined.push_str(line);
            added = units(line) + usize::from(gap);
        }
        let (from, to) = (at(start.line, 0), model.end(last));
        let row = start.line - gone;
        gone += last - start.line;
        if from == to {
            continue;
        }
        let width = units(&joined);
        let result = if selection.is_empty() {
            Selection::caret(at(row, width.saturating_sub(added)))
        } else if selection.one_line() {
            Selection::new(at(row, start.column), at(row, end.column), false)
        } else {
            let rest = model.width(end.line) - end.column;
            Selection {
                anchor: at(row, start.column),
                cursor: at(row, width.saturating_sub(rest)),
            }
        };
        if meet((from, to), (primary.start(), primary.end())) {
            first = result;
        } else {
            after.push(result);
        }
        edits.push(Edit::new(from, to, joined));
    }
    after.insert(0, first);
    edit(model, selections, edits, Some(after))
}

/// VS Code swaps UTF-16 units. This keeps letters with their marks whole.
fn transpose(model: &Model, selections: &[Selection]) -> Result {
    let commands = selections.iter().map(|selection| {
        let cursor = selection.cursor;
        let line = model.line(cursor.line);
        let byte = byte_at(line, cursor.column);
        let inside = GraphemeCursor::new(byte, line.len(), true).is_boundary(line, 0) == Ok(false);
        if !selection.is_empty() || inside {
            return None;
        }
        let left = line[..byte].graphemes(true).next_back().unwrap_or("");
        let from = at(cursor.line, cursor.column - units(left));
        if byte < line.len() {
            let right = line[byte..].graphemes(true).next().unwrap_or("");
            let to = at(cursor.line, cursor.column + units(right));
            let edit = Edit::new(from, to, format!("{right}{left}"));
            let cursor = Cursor::Follows(Selection::caret(to));
            return Some(Command::new(vec![edit], cursor));
        }
        if cursor.line == model.last() {
            return None;
        }
        let edit = Edit::new(from, at(cursor.line + 1, 0), format!("\n{left}"));
        Some(Command::new(vec![edit], Cursor::Behind))
    });
    run(model, selections, commands.collect())
}
