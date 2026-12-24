//! Edits and cursors as in VS Code: a command says what it replaces and
//! which selection comes back. If two commands touch the same text, the later
//! one is left out. VS Code drops its cursor, here it stays. After cursor.ts
//! and intervalTree.ts of Code - OSS, Copyright (c) Microsoft Corporation, MIT
//! License.
use super::Ranges;
use std::ops::Range;

/// A line and a column in UTF-16 units, both from zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct At {
    pub line: usize,
    pub column: usize,
}

pub(super) const fn at(line: usize, column: usize) -> At {
    At { line, column }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: At,
    pub cursor: At,
}

impl Selection {
    pub fn caret(at: At) -> Self {
        Self {
            anchor: at,
            cursor: at,
        }
    }

    pub fn new(start: At, end: At, reversed: bool) -> Self {
        let (anchor, cursor) = if reversed { (end, start) } else { (start, end) };
        Self { anchor, cursor }
    }

    pub fn start(&self) -> At {
        self.anchor.min(self.cursor)
    }

    pub fn end(&self) -> At {
        self.anchor.max(self.cursor)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.cursor
    }

    pub fn reversed(&self) -> bool {
        self.cursor < self.anchor
    }

    pub fn one_line(&self) -> bool {
        self.anchor.line == self.cursor.line
    }

    /// The same selection with another end.
    pub fn until(&self, end: At) -> Self {
        Self::new(self.start(), end, self.reversed())
    }

    /// Commands for lines leave a last line out if nothing of it is selected.
    pub fn without_empty_end(&self, model: &Model) -> Self {
        let (start, end) = (self.start(), self.end());
        if start.line < end.line && end.column == 0 {
            self.until(model.end(end.line - 1))
        } else {
            *self
        }
    }
}

pub(super) struct Model<'a> {
    pub text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Model<'a> {
    pub fn new(text: &'a str) -> Self {
        let ends = text.match_indices('\n').map(|(at, _)| at + 1);
        let starts = std::iter::once(0).chain(ends).collect();
        Self { text, starts }
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    pub fn last(&self) -> usize {
        self.starts.len() - 1
    }

    pub fn line(&self, line: usize) -> &'a str {
        let end = self.starts.get(line + 1).map(|&next| next - 1);
        &self.text[self.starts[line]..end.unwrap_or(self.text.len())]
    }

    pub fn width(&self, line: usize) -> usize {
        units(self.line(line))
    }

    pub fn end(&self, line: usize) -> At {
        at(line, self.width(line))
    }

    pub fn all(&self) -> Selection {
        Selection::new(at(0, 0), self.end(self.last()), false)
    }

    /// The byte at a place, or at the nearest one that exists.
    pub fn byte(&self, place: At) -> usize {
        if place.line > self.last() {
            return self.text.len();
        }
        self.starts[place.line] + byte_at(self.line(place.line), place.column)
    }

    pub fn place(&self, byte: usize) -> At {
        let line = self.starts.partition_point(|&start| start <= byte) - 1;
        at(line, units(&self.text[self.starts[line]..byte]))
    }

    pub fn between(&self, from: At, to: At) -> &'a str {
        &self.text[self.byte(from)..self.byte(to)]
    }

    pub fn selections(&self, ranges: &Ranges) -> Vec<Selection> {
        let places = ranges.iter().map(|(range, reversed)| {
            Selection::new(self.place(range.start), self.place(range.end), *reversed)
        });
        places.collect()
    }

    fn range(&self, selection: &Selection) -> (Range<usize>, bool) {
        let [start, end] = [selection.start(), selection.end()].map(|place| self.byte(place));
        (start..end, start < end && selection.reversed())
    }
}

pub(super) fn units(text: &str) -> usize {
    crate::document::units(text)
}

pub(super) fn byte_at(line: &str, column: usize) -> usize {
    let mut left = column;
    for (at, ch) in line.char_indices() {
        if ch.len_utf16() > left {
            return at;
        }
        left -= ch.len_utf16();
    }
    line.len()
}

#[derive(Debug)]
pub(super) struct Edit {
    pub from: At,
    pub to: At,
    pub text: String,
    /// Text that comes in pushes a mark at the same place, whatever it wants.
    pub pushes: bool,
}

impl Edit {
    pub fn new(from: At, to: At, text: impl Into<String>) -> Self {
        Self {
            from,
            to,
            text: text.into(),
            pushes: false,
        }
    }
}

/// Where the cursor of a command goes.
pub(super) enum Cursor {
    /// This selection, wherever the edits move it.
    Follows(Selection),
    /// Behind the first edit.
    Behind,
    /// The text of the first edit is selected.
    Selects,
    /// From the first edit to the second one, or behind the only one.
    Between,
}

type Then = Box<dyn Fn(Selection) -> Selection>;

pub(super) struct Command {
    pub edits: Vec<Edit>,
    pub cursor: Cursor,
    /// Lines that are gone or new, for example, change the result.
    pub then: Option<Then>,
}

impl Command {
    pub fn new(edits: Vec<Edit>, cursor: Cursor) -> Self {
        Self {
            edits,
            cursor,
            then: None,
        }
    }
}

/// Whether an end of a mark stays in front of text that comes in there.
#[derive(Clone, Copy)]
struct Sticks {
    start: bool,
    end: bool,
}

/// One edit in units of the whole text.
struct Raw {
    range: Range<usize>,
    /// The same in bytes.
    bytes: Range<usize>,
    text: String,
    pushes: bool,
    /// The command, and which of its edits.
    owner: (usize, usize),
}

/// Units before a byte. Most texts have one for each byte.
struct Measure<'a> {
    text: &'a str,
    /// Of other texts, the units before every so many bytes.
    marks: Vec<usize>,
}

const STEP: usize = 512;

impl Measure<'_> {
    fn units(&self, byte: usize) -> usize {
        if self.marks.is_empty() {
            return byte;
        }
        let ix = byte / STEP;
        let from = self.text.floor_char_boundary(ix * STEP);
        self.marks[ix] + units(&self.text[from..byte])
    }

    fn byte(&self, count: usize) -> usize {
        if self.marks.is_empty() {
            return count.min(self.text.len());
        }
        let ix = self.marks.partition_point(|&mark| mark <= count) - 1;
        let from = self.text.floor_char_boundary(ix * STEP);
        from + byte_at(&self.text[from..], count - self.marks[ix])
    }
}

fn measure(text: &str) -> Measure<'_> {
    let mut marks = vec![];
    if !text.is_ascii() {
        let (mut from, mut count) = (0, 0);
        for ix in 0..=text.len() / STEP {
            let to = text.floor_char_boundary(ix * STEP);
            count += units(&text[from..to]);
            marks.push(count);
            from = to;
        }
    }
    Measure { text, marks }
}

/// Moves a mark through one edit.
fn follow(mark: Range<usize>, sticks: Sticks, edit: &Raw) -> Range<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum Way {
        Own,
        Move,
        Stay,
    }
    let (from, to) = (edit.range.start, edit.range.end);
    let (gone, new) = (to - from, units(&edit.text));
    let stays = |mark: usize, sticks: bool, check: usize, way: Way| match mark.cmp(&check) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => way == Way::Stay || way == Way::Own && sticks,
    };
    let one = |mark: usize, sticks: bool| {
        let first = match (edit.pushes, gone > 0) {
            (true, _) => Way::Move,
            (_, true) => Way::Stay,
            _ => Way::Own,
        };
        if stays(mark, sticks, from, first) {
            return mark;
        }
        let common = gone.min(new);
        if common > 0 && !edit.pushes {
            let way = if gone > new { Way::Stay } else { Way::Own };
            if stays(mark, sticks, from + common, way) {
                return mark;
            }
        }
        let last = if edit.pushes { Way::Move } else { Way::Own };
        if stays(mark, sticks, to, last) {
            return from + new;
        }
        (mark + new).saturating_sub(gone)
    };
    let start = one(mark.start, sticks.start);
    start..one(mark.end, sticks.end).max(start)
}

/// The new text, or nothing if two edits replace the same.
fn apply(text: &str, edits: &mut [Raw]) -> Option<String> {
    edits.sort_by_key(|edit| (edit.range.end, edit.range.start));
    if edits
        .windows(2)
        .any(|two| two[1].range.start < two[0].range.end)
    {
        return None;
    }
    let mut next = String::with_capacity(text.len());
    let mut done = 0;
    for edit in edits.iter() {
        next.push_str(&text[done..edit.bytes.start]);
        next.push_str(&edit.text);
        done = edit.bytes.end;
    }
    next.push_str(&text[done..]);
    Some(next)
}

fn raw(model: &Model, measure: &Measure, edit: Edit, owner: (usize, usize)) -> Raw {
    let bytes = model.byte(edit.from)..model.byte(edit.to);
    Raw {
        range: measure.units(bytes.start)..measure.units(bytes.end),
        bytes,
        text: edit.text,
        pushes: edit.pushes,
        owner,
    }
}

/// Commands that lose to an earlier one with the same text.
fn losers(edits: &[Raw]) -> Vec<usize> {
    let mut left: Vec<_> = edits
        .iter()
        .map(|edit| (&edit.range, edit.owner.0))
        .collect();
    left.sort_by_key(|(range, _)| std::cmp::Reverse((range.end, range.start)));
    let mut losers = vec![];
    let mut i = 1;
    while i < left.len() {
        let ((next, a), (range, b)) = (left[i - 1], left[i]);
        if next.start >= range.end {
            i += 1;
            continue;
        }
        let loser = a.max(b);
        losers.push(loser);
        let before = left[..i]
            .iter()
            .filter(|(_, owner)| *owner == loser)
            .count();
        left.retain(|(_, owner)| *owner != loser);
        i = (i - before).max(1);
    }
    losers.sort_unstable();
    losers.dedup();
    losers
}

/// Runs a command for each selection, or for the first ones.
pub(super) fn run(
    model: &Model,
    selections: &[Selection],
    commands: Vec<Option<Command>>,
) -> Option<(String, Ranges)> {
    let old = measure(model.text);
    let mut edits = vec![];
    let mut ends = vec![];
    for (ix, command) in commands.into_iter().enumerate() {
        ends.push(command.map(|command| {
            let some = command.edits.into_iter();
            let some = some.filter(|edit| edit.from != edit.to || !edit.text.is_empty());
            edits.extend(
                some.enumerate()
                    .map(|(n, edit)| raw(model, &old, edit, (ix, n))),
            );
            (command.cursor, command.then)
        }));
    }
    let losers = losers(&edits);
    if edits.is_empty() || losers.first() == Some(&0) {
        return None;
    }
    edits.retain(|edit| losers.binary_search(&edit.owner.0).is_err());
    // At one place, the text for the selection above comes first.
    edits.sort_by_key(|edit| (selections[edit.owner.0].start(), edit.owner));
    let text = apply(model.text, &mut edits)?;
    // Where the first edits of each command are in the new text.
    let mut spans = std::collections::HashMap::new();
    let mut growth = 0isize;
    for edit in &edits {
        let start = edit.range.start.saturating_add_signed(growth);
        let new = units(&edit.text);
        growth += new as isize - edit.range.len() as isize;
        if edit.owner.1 < 2 {
            spans.insert(edit.owner, start..start + new);
        }
    }
    let after = Model::new(&text);
    let new = measure(&text);
    let place = |count: usize| after.place(new.byte(count));
    let moved = |selection: &Selection| {
        let [start, end] = [selection.start(), selection.end()].map(|place| model.byte(place));
        let sticks = match start < end {
            true => Sticks {
                start: false,
                end: true,
            },
            // Text that comes in goes behind a cursor at the end of a line.
            false => {
                let stays = start == model.byte(at(selection.cursor.line, usize::MAX));
                Sticks {
                    start: stays,
                    end: stays,
                }
            }
        };
        let mark = old.units(start)..old.units(end);
        let mark = edits
            .iter()
            .rev()
            .fold(mark, |mark, edit| follow(mark, sticks, edit));
        Selection::new(place(mark.start), place(mark.end), selection.reversed())
    };
    let mut ranges = Ranges::new();
    for (ix, selection) in selections.iter().enumerate() {
        let end = ends.get_mut(ix).and_then(Option::take);
        let end = end.filter(|_| losers.binary_search(&ix).is_err());
        let Some((cursor, then)) = end else {
            ranges.push(after.range(&moved(selection)));
            continue;
        };
        let span = spans.get(&(ix, 0));
        let result = match (cursor, span) {
            (Cursor::Follows(selection), _) => moved(&selection),
            (Cursor::Behind, Some(span)) => Selection::caret(place(span.end)),
            (Cursor::Selects, Some(span)) => {
                Selection::new(place(span.start), place(span.end), false)
            }
            (Cursor::Between, Some(span)) => {
                let next = spans.get(&(ix, 1)).map_or(span.end, |next| next.start);
                Selection::new(place(span.end), place(next), false)
            }
            (_, None) => moved(selection),
        };
        let result = then.map_or(result, |then| then(result));
        ranges.push(after.range(&result));
    }
    Some((text, ranges))
}

/// Makes the edits. Cursors follow them, unless they are known.
pub(super) fn edit(
    model: &Model,
    selections: &[Selection],
    edits: Vec<Edit>,
    known: Option<Vec<Selection>>,
) -> Option<(String, Ranges)> {
    let old = measure(model.text);
    let edits = edits.into_iter().enumerate();
    let mut edits: Vec<_> = edits
        .map(|(n, edit)| raw(model, &old, edit, (0, n)))
        .collect();
    let text = apply(model.text, &mut edits)?;
    let after = Model::new(&text);
    if let Some(known) = known {
        let ranges = known.iter().map(|selection| after.range(selection));
        let ranges = ranges.collect();
        return Some((text, ranges));
    }
    let new = measure(&text);
    let ranges = selections.iter().map(|selection| {
        let [start, end] = [selection.start(), selection.end()];
        let mark = old.units(model.byte(start))..old.units(model.byte(end));
        let sticks = Sticks {
            start: true,
            end: false,
        };
        let mark = edits
            .iter()
            .rev()
            .fold(mark, |mark, edit| follow(mark, sticks, edit));
        // A cursor does not begin to select what came in around it.
        let start = if selection.is_empty() {
            mark.end
        } else {
            mark.start
        };
        let range = new.byte(start)..new.byte(mark.end);
        let reversed = selection.reversed() && !range.is_empty();
        (range, reversed)
    });
    let ranges = ranges.collect();
    Some((text, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_bytes_are_counted_from_the_nearest_mark() {
        let text = "aä€😀\n".repeat(400);
        let all = measure(&text);
        assert_eq!(all.marks.len(), text.len() / STEP + 1);
        for (byte, _) in text.char_indices() {
            let count = units(&text[..byte]);
            assert_eq!((all.units(byte), all.byte(count)), (count, byte));
        }
        let end = units(&text);
        assert_eq!(
            (all.units(text.len()), all.byte(end + 9)),
            (end, text.len())
        );
        // The middle of a letter counts as its start.
        assert_eq!(all.byte(4), 6);
        let plain = measure("abc");
        assert_eq!((plain.units(2), plain.byte(9)), (2, 3));
    }
}
