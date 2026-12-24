//! Text transformations use immutable LF snapshots and UTF-8 byte offsets.
//! Map every selection through the edits before publishing one undo step.
use super::*;
use std::{collections::HashSet, ops::Range};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

type Ranges = Vec<(Range<usize>, bool)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Up,
    Down,
    CopyUp,
    CopyDown,
    Duplicate,
    Delete,
    Join,
    Ascending,
    Descending,
    Reverse,
    Unique,
    Trim,
    Transpose,
    Left,
    Right,
    Upper,
    Lower,
    Title,
    Camel,
    Pascal,
    Snake,
    Kebab,
}
use Op::*;

impl Op {
    fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "editor.action.moveLinesUpAction" => Self::Up,
            "editor.action.moveLinesDownAction" => Self::Down,
            "editor.action.copyLinesUpAction" => Self::CopyUp,
            "editor.action.copyLinesDownAction" => Self::CopyDown,
            "editor.action.duplicateSelection" => Self::Duplicate,
            "editor.action.deleteLines" => Self::Delete,
            "editor.action.joinLines" => Self::Join,
            "editor.action.sortLinesAscending" => Self::Ascending,
            "editor.action.sortLinesDescending" => Self::Descending,
            "editor.action.reverseLines" => Self::Reverse,
            "editor.action.removeDuplicateLines" => Self::Unique,
            "editor.action.trimTrailingWhitespace" => Self::Trim,
            "editor.action.transpose" => Self::Transpose,
            "deleteAllLeft" => Self::Left,
            "deleteAllRight" => Self::Right,
            "editor.action.transformToUppercase" => Self::Upper,
            "editor.action.transformToLowercase" => Self::Lower,
            "editor.action.transformToTitlecase" => Self::Title,
            "editor.action.transformToCamelcase" => Self::Camel,
            "editor.action.transformToPascalcase" => Self::Pascal,
            "editor.action.transformToSnakecase" => Self::Snake,
            "editor.action.transformToKebabcase" => Self::Kebab,
            _ => return None,
        })
    }
}
/// A new line follows the language's rules like Enter does. True is below.
fn inserts_line(id: &str) -> Option<bool> {
    match id {
        "editor.action.insertLineBefore" => Some(false),
        "editor.action.insertLineAfter" => Some(true),
        _ => None,
    }
}

pub(crate) fn is_command(id: &str) -> bool {
    Op::parse(id).is_some()
        || inserts_line(id).is_some()
        || comments::Action::parse(id).is_some()
        || brackets::Action::parse(id).is_some()
}

pub(super) fn comment_syntax(language: &str) -> Option<&'static host::CommentSyntax> {
    comments::BUILTINS.get(language)
}

/// Put lines into comments or take them out, in a text that is no document.
pub(super) fn toggle_comment(
    app: &Workbench,
    about: (&str, Option<&Path>, usize),
    text: &str,
    selections: &Ranges,
) -> Option<(String, Ranges)> {
    comments::Action::Toggle.apply_in(app, about, text, selections)
}

#[derive(Default)]
pub(super) struct Options {
    pub auto_save: bool,
    pub exclude_brackets: bool,
}

pub(super) mod brackets;
pub(super) mod trees;
pub(super) use brackets::valid as valid_brackets;
mod case;
mod comments;
#[cfg(test)]
mod tests;

impl Workbench {
    pub(super) fn line_command(
        &mut self,
        id: &str,
        options: Options,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let bracket = brackets::Action::parse(id);
        let navigation = bracket.is_some_and(|action| action != brackets::Action::Remove);
        let tab = self.tabs.get(self.active);
        let tab = tab.filter(|tab| navigation || tab.is_writable());
        let Some(doc) = tab.and_then(Tab::text) else {
            return false;
        };
        let (editor, text) = (doc.editor.clone(), doc.text.clone());
        let state = editor.read(cx);
        if (!navigation && !state.is_editable()) || state.is_composing() || state.value() != text {
            return false;
        }
        let selections = state.selections();
        if let Some(below) = inserts_line(id) {
            let Some(change) = self.insert_line_change(&editor, &text, &selections, below) else {
                return false;
            };
            self.indent(&editor, change, w, cx);
            w.focus(&editor.focus_handle(cx), cx);
            self.publish_command(true, w, cx);
            return true;
        }
        let result = if let Some(op) = Op::parse(id) {
            let moved = transform(&text, &selections, op, options.auto_save);
            match (moved, op) {
                (Some((next, ranges)), Up | Down) if next != text.as_ref() => {
                    self.moved_change(&editor, next, ranges, op == Down)
                }
                (moved, _) => moved,
            }
        } else if let Some(action) = bracket {
            action.apply(self, &text, &selections, options.exclude_brackets)
        } else {
            comments::Action::parse(id).and_then(|action| action.apply(self, &text, &selections))
        };
        let Some((next, ranges)) = result else {
            return false;
        };
        let changed = next != text.as_ref();
        let (next, ranges) = match changed {
            true => auto_indent::blank::join_text(&editor, &text, next, ranges, cx),
            false => (next, ranges),
        };
        if changed {
            let edits = document::Tracked::between(&text, &next);
            let keep = tracked::Keep::Reveal;
            self.edit_text(&editor, &edits, &next, ranges.clone(), keep, w, cx);
        }
        editor.update(cx, |state, cx| {
            if navigation && let Some((primary, _)) = ranges.first() {
                for offset in [primary.start, primary.end] {
                    let pos = Pos::at(state.text(), offset);
                    state.unfold_at(
                        lsp_types::Position::new(pos.line as u32, pos.character as u32),
                        cx,
                    );
                }
            }
            state.set_selections(ranges, cx);
        });
        w.focus(&editor.focus_handle(cx), cx);
        self.publish_command(changed, w, cx);
        true
    }

    /// Extensions may read the new text and selections the instant a command
    /// they started returns, so publish both before replying.
    pub(super) fn publish_command(
        &mut self,
        changed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if changed {
            if let Some(doc) = self.tabs[self.active].text_mut() {
                doc.snippet = None;
                self.changed(self.active, w, cx);
            }
            return cx.notify();
        }
        match &mut self.tabs[self.active] {
            Tab::Doc(doc) => {
                if doc.capture_selections(cx)
                    && doc.key().is_some()
                    && let Some(host) = &self.host
                {
                    host.send(doc.selection_event("command"));
                }
            }
            Tab::Virtual(_) => self.virtual_selection(self.active, cx),
            Tab::Notebook(_) => self.send_selection(self.active),
            _ => {}
        }
        cx.notify();
    }
}

struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { text, starts }
    }

    fn row(&self, at: usize) -> usize {
        self.starts.partition_point(|&start| start <= at) - 1
    }

    fn end(&self, row: usize) -> usize {
        self.starts.get(row + 1).map_or(self.text.len(), |&n| n - 1)
    }

    fn line(&self, row: usize) -> &'a str {
        &self.text[self.starts[row]..self.end(row)]
    }

    fn rows(&self, selection: &Range<usize>, op: Op, single: bool) -> Range<usize> {
        let first = self.row(selection.start);
        let last = self.row(selection.end);
        let count = self.starts.len();
        match op {
            Join if first == last => first..(first + 2).min(count),
            Join => first..last + 1,
            Ascending | Descending | Reverse | Unique if single && first == last => {
                let trailing_lf = count > 1 && self.text.ends_with('\n');
                0..count - usize::from(trailing_lf)
            }
            _ if first < last && selection.end == self.starts[last] => first..last,
            _ => first..last + 1,
        }
    }

    fn trim(&self, selections: &Ranges, auto_save: bool) -> (String, Ranges) {
        let mut keep = self.starts.clone();
        if auto_save {
            for (range, reversed) in selections {
                let at = if *reversed { range.start } else { range.end };
                let row = self.row(at);
                keep[row] = keep[row].max(at);
            }
        }
        let mut output = String::with_capacity(self.text.len());
        let mut starts = Vec::with_capacity(keep.len());
        for (i, min) in keep.iter_mut().enumerate() {
            if i > 0 {
                output.push('\n');
            }
            starts.push(output.len());
            *min = (*min - self.starts[i]).max(self.line(i).trim_end_matches([' ', '\t']).len());
            output.push_str(&self.line(i)[..*min]);
        }
        let map = |at| {
            let row = self.row(at);
            starts[row] + (at - self.starts[row]).min(keep[row])
        };
        let ranges = selections
            .iter()
            .map(|(r, rev)| (map(r.start)..map(r.end), *rev))
            .collect();
        (output, ranges)
    }
}

struct Group {
    span: Range<usize>,
    indices: Vec<usize>,
}

// Each group consumes a disjoint region in the original snapshot. Store the
// primary cursor's index throughout, even when it follows all others in text.
fn groups(spans: impl Iterator<Item = Range<usize>>, adjacent: bool) -> Vec<Group> {
    let mut sorted = spans.enumerate().collect::<Vec<_>>();
    sorted.sort_by_key(|(_, r)| (r.start, r.end));
    let mut groups: Vec<Group> = Vec::new();
    for (i, span) in sorted {
        if let Some(last) = groups.last_mut()
            && (last.span.end > span.start
                || last.span == span
                || adjacent && last.span.end == span.start)
        {
            last.span.end = last.span.end.max(span.end);
            last.indices.push(i);
        } else {
            groups.push(Group {
                span,
                indices: vec![i],
            });
        }
    }
    groups
}

fn caret(at: usize) -> (Range<usize>, bool) {
    (at..at, false)
}

fn transform(text: &str, selections: &Ranges, op: Op, auto_save: bool) -> Option<(String, Ranges)> {
    if selections.is_empty()
        || selections
            .iter()
            .any(|(r, _)| text.get(r.clone()).is_none())
    {
        return None;
    }
    let lines = Lines::new(text);
    if op == Trim {
        return Some(lines.trim(selections, auto_save));
    }
    let mut result = selections.clone();
    let point = matches!(
        op,
        Left | Right
            | Duplicate
            | Transpose
            | Upper
            | Lower
            | Title
            | Camel
            | Pascal
            | Snake
            | Kebab
    );
    let spans = selections.iter().map(|(r, _)| {
        if point {
            lines.byte_span(r, op)
        } else {
            lines.rows(r, op, selections.len() == 1)
        }
    });
    let mut output = String::with_capacity(text.len());
    let mut consumed = 0;
    for Group { span, indices } in groups(spans, matches!(op, Up | Down | Delete | Left | Right)) {
        let (range, replacement) = if point {
            lines.edit_text(span, &indices, &mut result, op)
        } else {
            lines.edit_rows(span, &indices, &mut result, op)
        };
        output.push_str(text.get(consumed..range.start)?);
        let delta = output.len() as isize - range.start as isize;
        output.push_str(&replacement);
        consumed = range.end;
        for i in indices {
            let (r, _) = &mut result[i];
            *r = r.start.saturating_add_signed(delta)..r.end.saturating_add_signed(delta);
        }
    }
    output.push_str(&text[consumed..]);
    for (range, rev) in &mut result {
        range.start = output.floor_char_boundary(range.start);
        range.end = output.floor_char_boundary(range.end);
        *rev &= range.start < range.end;
    }
    Some((output, result))
}

impl Lines<'_> {
    fn byte_span(&self, r: &Range<usize>, op: Op) -> Range<usize> {
        let row = self.row(r.start);
        let start = self.starts[row];
        let end = self.end(row);
        match op {
            Left if r.is_empty() && start == r.start => start.saturating_sub(1)..start,
            Left => start..r.end,
            Right if r.is_empty() && r.end == end => end..(end + 1).min(self.text.len()),
            Right if r.is_empty() => r.start..end,
            Duplicate if r.is_empty() => end..end,
            Duplicate => r.end..r.end,
            Transpose if r.is_empty() && r.start < self.text.len() => {
                // An extension can place its cursor inside a grapheme cluster.
                // Do not pull apart combining sequences or emoji.
                if !GraphemeCursor::new(r.start, self.text.len(), true)
                    .is_boundary(self.text, 0)
                    .unwrap_or(false)
                {
                    return r.clone();
                }
                let left = self.text[start..r.start]
                    .graphemes(true)
                    .next_back()
                    .unwrap_or("");
                let right = self.text[r.start..].graphemes(true).next().unwrap_or("");
                r.start - left.len()..r.start + right.len()
            }
            Transpose | Right => r.clone(),
            _ if r.is_empty() => multi_cursor::word(self.text, r.start),
            _ => r.clone(),
        }
    }

    fn edit_text(
        &self,
        span: Range<usize>,
        ids: &[usize],
        selections: &mut Ranges,
        op: Op,
    ) -> (Range<usize>, String) {
        let old = &self.text[span.clone()];
        let mut new = String::new();
        match op {
            Left | Right => {
                for &i in ids {
                    selections[i] = caret(span.start);
                }
            }
            Duplicate => {
                // At a shared insertion point, duplicate selected text first
                // and make one line copy for all empty cursors on that row.
                let mut copy_line = false;
                for &i in ids {
                    let (r, rev) = &selections[i];
                    if r.is_empty() {
                        copy_line = true;
                    } else {
                        let at = span.start + new.len();
                        new.push_str(&self.text[r.clone()]);
                        selections[i] = (at..at + r.len(), *rev);
                    }
                }
                if copy_line {
                    new.push('\n');
                    new.push_str(self.line(self.row(span.start)));
                    for &i in ids {
                        let r = &selections[i].0;
                        if r.is_empty() {
                            selections[i] = caret(r.start + new.len());
                        }
                    }
                }
            }
            Transpose => {
                // Overlapping swaps cannot be applied independently.
                let i = ids[0];
                let r = &selections[i].0;
                if ids.len() == 1 && r.is_empty() {
                    let (left, right) = old.split_at(r.start - span.start);
                    new = format!("{right}{left}");
                    selections[i] = caret(span.end);
                } else {
                    new = old.to_owned();
                }
            }
            _ => {
                new = case::transform(old, op);
                for &i in ids {
                    let (r, rev) = &selections[i];
                    selections[i] = if r.is_empty() {
                        let at = case::transform(&self.text[span.start..r.start], op).len();
                        caret(span.start + new.floor_char_boundary(at))
                    } else {
                        (span.start..span.start + new.len(), *rev)
                    };
                }
            }
        }
        (span, new)
    }

    fn edit_rows(
        &self,
        rows: Range<usize>,
        ids: &[usize],
        selections: &mut Ranges,
        op: Op,
    ) -> (Range<usize>, String) {
        let first = rows.start;
        let last = rows.end - 1;
        let next = rows.end < self.starts.len();
        let mut span = self.starts[first]..self.end(last);
        let block = &self.text[span.clone()];
        let mut shift = 0isize;
        let replacement = match op {
            Up if first > 0 => {
                span.start = self.starts[first - 1];
                let before = self.line(first - 1);
                shift = -(before.len() as isize + 1);
                format!("{block}\n{before}")
            }
            Down if next => {
                span.end = self.end(last + 1);
                let after = self.line(last + 1);
                shift = after.len() as isize + 1;
                format!("{after}\n{block}")
            }
            CopyUp | CopyDown => {
                if op == CopyDown {
                    shift = block.len() as isize + 1;
                }
                format!("{block}\n{block}")
            }
            Delete => {
                if next {
                    span.end += 1;
                } else {
                    span.start = span.start.saturating_sub(1);
                }
                // Adjacent deleted rows produce a single cursor at the
                // active UTF-16 column of the first selection in the group.
                let (r, reversed) = &selections[ids[0]];
                let at = if *reversed { r.start } else { r.end };
                let col = self.text[self.starts[self.row(at)]..at]
                    .encode_utf16()
                    .count();
                let target = if next {
                    span.start + byte_at_column(self.line(last + 1), col)
                } else if first > 0 {
                    self.starts[first - 1] + byte_at_column(self.line(first - 1), col)
                } else {
                    0
                };
                for &i in ids {
                    selections[i] = caret(target);
                }
                String::new()
            }
            Join => self.join_rows(first, last, span.clone(), ids, selections),
            Ascending | Descending | Reverse | Unique => {
                self.order_rows(rows, span.clone(), ids, selections, op)
            }
            _ => block.to_owned(),
        };
        if shift != 0 {
            for &i in ids {
                let (r, _) = &mut selections[i];
                *r = r.start.saturating_add_signed(shift)..r.end.saturating_add_signed(shift);
            }
        }
        (span, replacement)
    }

    fn join_rows(
        &self,
        first: usize,
        last: usize,
        span: Range<usize>,
        ids: &[usize],
        selections: &mut Ranges,
    ) -> String {
        let mut joined = self.line(first).to_owned();
        let mut seam = joined.len();
        for row in first + 1..=last {
            let line = self.line(row).trim_start_matches([' ', '\t']);
            if !line.is_empty() && joined.ends_with([' ', '\t']) {
                joined.truncate(joined.trim_end().len());
                joined.push(' ');
                seam = joined.len();
            } else {
                seam = joined.len();
                if !line.is_empty() && !joined.is_empty() {
                    joined.push(' ');
                }
            }
            joined.push_str(line);
        }
        for &i in ids {
            let (r, rev) = &selections[i];
            selections[i] = if r.is_empty() {
                caret(span.start + seam)
            } else if self.row(r.start) == self.row(r.end) {
                selections[i].clone()
            } else {
                let end = joined.len().saturating_sub(span.end - r.end);
                let end = span.start + joined.floor_char_boundary(end);
                (r.start.min(end)..end, *rev)
            };
        }
        joined
    }

    fn order_rows(
        &self,
        rows: Range<usize>,
        span: Range<usize>,
        ids: &[usize],
        selections: &mut Ranges,
        op: Op,
    ) -> String {
        let block = &self.text[span.clone()];
        let mut entries = block.split('\n').collect::<Vec<_>>();
        match op {
            Ascending => entries.sort_by_cached_key(|s| s.to_lowercase()),
            Descending => entries.sort_by_cached_key(|s| std::cmp::Reverse(s.to_lowercase())),
            Reverse => entries.reverse(),
            _ => {
                let mut seen = HashSet::new();
                entries.retain(|s| seen.insert(*s));
            }
        }
        let new = entries.join("\n");
        if new != block {
            for &i in ids {
                let (r, rev) = &selections[i];
                if op == Reverse {
                    let mirror = |at| {
                        let row = self.row(at);
                        if rows.contains(&row) {
                            span.start + (span.end - self.end(row)) + (at - self.starts[row])
                        } else {
                            at
                        }
                    };
                    let a = mirror(r.start);
                    let b = mirror(r.end);
                    selections[i] = (a.min(b)..a.max(b), *rev ^ (a > b));
                } else if r.is_empty() && r.start <= span.end {
                    let row = self.row(r.start);
                    let prefix = entries
                        .iter()
                        .take_while(|&&line| line != self.line(row))
                        .map(|s| s.len() + 1)
                        .sum::<usize>();
                    selections[i] = caret(span.start + prefix + (r.start - self.starts[row]));
                } else if !r.is_empty() {
                    let mut start = span.start;
                    let mut end = span.start + new.len() + usize::from(r.end > span.end);
                    if matches!(op, Ascending | Descending) && self.row(r.start) != self.row(r.end)
                    {
                        // A partial sort selection tracks its outer
                        // columns, including the suffix on the last row.
                        let prefix = self.text[span.start..r.start].encode_utf16().count();
                        start += byte_at_column(entries[0], prefix);
                        if r.end <= span.end {
                            let suffix = self.text[r.end..span.end].encode_utf16().count();
                            let last = entries[entries.len() - 1];
                            let col = last.encode_utf16().count().saturating_sub(suffix);
                            end = end - last.len() + byte_at_column(last, col);
                        }
                    }
                    selections[i] = (start.min(end)..end, *rev);
                }
            }
        }
        new
    }
}

fn byte_at_column(text: &str, mut column: usize) -> usize {
    for (i, c) in text.char_indices() {
        if c.len_utf16() > column {
            return i;
        }
        column -= c.len_utf16();
    }
    text.len()
}
