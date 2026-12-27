//! Store only changed ranges and line offsets. Both layouts use the same hunks.
use super::advanced::{self, Mark, Spot, moves::Move};
use super::legacy;
use crate::document::Pos;
use crate::workbench::cursor_motion::columns;
use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Comparisons show this many lines of each text.
pub(in crate::workbench) const LINE_LIMIT: usize = 1_000_000;
const MATCH_LIMIT: usize = 1_000_000;
const DISPLAY_BYTES: usize = 4096;
/// Lines in which the exact comparison looks for the changed part at once.
const MOST_PAIRS: usize = 5_000;
const NO_NEWLINE: &str = "  ⟨no newline⟩";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Layout {
    Split,
    Unified,
}

/// How two texts are compared.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::workbench) struct Rules {
    /// Only whole lines, and quickly in every text.
    pub lines: bool,
    /// VS Code's newer comparison and not its older one.
    pub advanced: bool,
    pub ignore_trim_whitespace: bool,
    /// Milliseconds, or zero for no limit.
    pub time: u64,
    /// Bytes of one text, or zero for no limit.
    pub size: u64,
    pub moves: bool,
    /// One column shows changed words in the line that they are in.
    pub inline: bool,
}

impl Rules {
    pub const EXACT: Self = Self {
        lines: true,
        advanced: false,
        ignore_trim_whitespace: false,
        time: 0,
        size: 0,
        moves: false,
        inline: false,
    };
}

pub(super) struct Source {
    pub(super) text: String,
    ends: Vec<usize>,
    long_line_lengths: HashMap<usize, usize>,
    /// The most that a line has with tabs of one column, of two and so on.
    widest: [usize; 8],
    /// How many columns there are from one stop of a tab to the next.
    tab: AtomicUsize,
}

impl Source {
    pub(super) fn new(text: String) -> Self {
        let mut ends = vec![0];
        let mut long_line_lengths = HashMap::new();
        let mut widest = [0; 8];
        let mut end = 0;
        // Keep the wire snapshot intact. The extension host treats CR, LF
        // and CRLF as one line ending each, including in mixed files.
        while end < text.len() && ends.len() <= LINE_LIMIT {
            let rest = &text[end..];
            let len = rest.find(['\r', '\n']).map_or(rest.len(), |i| {
                i + 1 + usize::from(rest[i..].starts_with("\r\n"))
            });
            let line = &rest[..len];
            // Never scan a multi-megabyte line on every viewport update.
            if line.len() > DISPLAY_BYTES {
                long_line_lengths
                    .insert(ends.len() - 1, Self::content(line).0.encode_utf16().count());
            }
            let bytes = &line.as_bytes()[..line.len().min(DISPLAY_BYTES)];
            let tabs = bytes.iter().filter(|&&c| c == b'\t').count();
            for (more, most) in widest.iter_mut().enumerate() {
                *most = (*most).max(bytes.len() + tabs * more);
            }
            end += line.len();
            ends.push(end);
        }
        Self {
            text,
            ends,
            long_line_lengths,
            widest,
            tab: AtomicUsize::new(super::options::TAB),
        }
    }

    /// Tabs have the same stops as in an editor of this file.
    pub(super) fn set_tab(&self, columns: usize) {
        self.tab.store(columns.max(1), Ordering::Relaxed);
    }

    fn tab(&self) -> usize {
        self.tab.load(Ordering::Relaxed)
    }

    /// No less than what the longest line has.
    pub(super) fn columns(&self) -> usize {
        let more = self.tab() - 1;
        let known = self.widest.get(more).copied();
        known.unwrap_or_else(|| self.widest[7] * more.div_ceil(7))
    }

    /// Where a line has tabs, and how many spaces are in their place.
    fn tabs(&self, line: &str) -> impl Iterator<Item = (usize, usize)> {
        let size = self.tab();
        let (mut from, mut column) = (0, 0);
        line.match_indices('\t').map(move |(at, _)| {
            column += columns::visible(&line[from..at], size);
            let spaces = size - column % size;
            (from, column) = (at + 1, column + spaces);
            (at, spaces)
        })
    }

    /// The letter that has this byte of the displayed line.
    pub(super) fn letter(&self, i: usize, display: usize) -> Option<Range<usize>> {
        let text = &self.line(Some(i).filter(|&i| i < self.len())?).0[..self.shown_len(i)];
        let mut more = 0;
        for (at, spaces) in self.tabs(text) {
            if display < at + more {
                break;
            }
            if display < at + more + spaces {
                return Some(at..at + 1);
            }
            more += spaces - 1;
        }
        let start = text.floor_char_boundary(display - more);
        let letter = text[start..].chars().next()?;
        Some(start..start + letter.len_utf8())
    }

    pub fn len(&self) -> usize {
        self.ends.len() - 1
    }

    // Compare line content and the presence of a terminator, ignoring its spelling.
    pub(super) fn line(&self, i: usize) -> (&str, bool) {
        Self::content(&self.text[self.ends[i]..self.ends[i + 1]])
    }

    fn content(raw: &str) -> (&str, bool) {
        if let Some(s) = raw.strip_suffix('\n') {
            (s.strip_suffix('\r').unwrap_or(s), true)
        } else if let Some(s) = raw.strip_suffix('\r') {
            (s, true)
        } else {
            (raw, false)
        }
    }

    // An empty line follows the last line feed, as in a text editor.
    fn editor_lines(&self) -> Vec<&str> {
        let mut lines = (0..self.len()).map(|i| self.line(i).0).collect::<Vec<_>>();
        if self.ends_line() {
            lines.push("");
        }
        lines
    }

    /// Whether an editor has an empty line after these.
    pub(super) fn ends_line(&self) -> bool {
        self.len().checked_sub(1).is_none_or(|i| self.line(i).1)
    }

    /// Where a byte of a line is in its displayed text.
    pub(super) fn display_offset(&self, i: usize, byte: usize) -> usize {
        let line = self.line(i).0;
        let end = line.floor_char_boundary(byte.min(DISPLAY_BYTES));
        let more = self.tabs(&line[..end]).map(|(_, spaces)| spaces - 1);
        end + more.sum::<usize>()
    }

    /// The bytes of a line that are displayed.
    pub(super) fn shown_len(&self, i: usize) -> usize {
        self.line(i).0.floor_char_boundary(DISPLAY_BYTES)
    }

    /// No less than the bytes of the displayed line.
    pub(super) fn most_columns(&self, i: usize) -> usize {
        self.display_offset(i, usize::MAX) + "…".len() + NO_NEWLINE.len()
    }

    pub(super) fn raw(&self, lines: Range<usize>) -> &str {
        &self.text[self.ends[lines.start]..self.ends[lines.end]]
    }

    pub fn display(&self, i: usize, changed: bool) -> String {
        let (line, terminated) = self.line(i);
        let end = line.floor_char_boundary(DISPLAY_BYTES);
        let mut text = String::with_capacity(end);
        let mut from = 0;
        for (at, spaces) in self.tabs(&line[..end]) {
            text.push_str(&line[from..at]);
            text.extend(std::iter::repeat_n(' ', spaces));
            from = at + 1;
        }
        text.push_str(&line[from..end]);
        if end < line.len() {
            text.push('…');
        }
        if changed && !terminated {
            text.push_str(NO_NEWLINE);
        }
        text
    }
}

pub(super) struct Change {
    pub(super) old: Range<usize>,
    pub(super) new: Range<usize>,
    split: usize,
    pub(super) unified: usize,
    /// One column has the lines of the original in those of the modified text.
    pub(super) inline: bool,
}

impl Change {
    pub fn start(&self, layout: Layout) -> usize {
        match layout {
            Layout::Split => self.split,
            Layout::Unified => self.unified,
        }
    }

    pub(super) fn ranges(&self) -> (Range<usize>, Range<usize>) {
        (self.old.clone(), self.new.clone())
    }

    /// Its lines in one of the texts.
    pub(super) fn on(&self, side: Side) -> Range<usize> {
        match side {
            Side::Old => self.old.clone(),
            Side::New => self.new.clone(),
        }
    }

    // A split row pairs replacements. In unified order removals come
    // first, so an insertion on its own follows the old lines.
    pub(super) fn row_ranges(
        &self,
        row: usize,
        layout: Layout,
    ) -> Option<(Range<usize>, Range<usize>)> {
        if !(self.start(layout)..self.end(layout)).contains(&row) {
            return None;
        }
        let offset = row - self.start(layout);
        let one = |r: &Range<usize>, n: usize| {
            let i = (r.start + n).min(r.end);
            i..(i + 1).min(r.end)
        };
        Some(match layout {
            _ if self.pairs(layout) => (one(&self.old, offset), one(&self.new, offset)),
            _ if offset < self.old.len() => {
                (one(&self.old, offset), self.new.start..self.new.start)
            }
            _ => (
                self.old.end..self.old.end,
                one(&self.new, offset - self.old.len()),
            ),
        })
    }

    /// The lines of both texts in those of the rows that belong to it.
    pub(super) fn ranges_in(
        &self,
        rows: &Range<usize>,
        layout: Layout,
    ) -> Option<(Range<usize>, Range<usize>)> {
        let rows = rows.start.max(self.start(layout))..rows.end.min(self.end(layout));
        let last = rows.end.checked_sub(1).filter(|&last| last >= rows.start)?;
        let (old, new) = self.row_ranges(rows.start, layout)?;
        let (old_end, new_end) = self.row_ranges(last, layout)?;
        Some((old.start..old_end.end, new.start..new_end.end))
    }

    pub(super) fn end(&self, layout: Layout) -> usize {
        match layout {
            Layout::Split => self.split + self.old.len().max(self.new.len()),
            Layout::Unified if self.inline => self.unified + self.new.len(),
            Layout::Unified => self.unified + self.old.len() + self.new.len(),
        }
    }

    // Unified replacements display all deleted rows before the first insertion.
    fn modified_start(&self, layout: Layout) -> usize {
        let before = if self.pairs(layout) {
            0
        } else {
            self.old.len()
        };
        self.start(layout) + before
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Side {
    Old,
    #[default]
    New,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Old => Self::New,
            Self::New => Self::Old,
        }
    }
}

pub(super) struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub changed: bool,
    // Unified replacements keep the opposite index for word highlighting.
    pub insertion: bool,
}

pub(super) struct Model {
    pub old: Arc<Source>,
    pub new: Arc<Source>,
    pub rules: Rules,
    pub changes: Vec<Change>,
    /// Changed characters by line and byte. The exact comparison has none.
    pub(super) marks: Option<Vec<Mark>>,
    /// How much longer the texts of the original make a line.
    pub(super) lost_columns: usize,
    pub moves: Vec<Move>,
    /// The moved block that is compared alone.
    pub(super) compared: Option<usize>,
    /// How much lower both texts begin, so that the block has the same rows.
    shift: [usize; 2],
    /// Only the whitespace differs that the rules ignore.
    pub whitespace: bool,
    pub timed_out: bool,
    pub too_large: bool,
    pub added: usize,
    pub removed: usize,
    pub limited: bool,
    pub simplified: bool,
}

impl Model {
    /// Whether only one of the texts ends with a line break.
    pub fn ends_differ(&self) -> bool {
        self.old.len() > 0 && self.new.len() > 0 && self.old.ends_line() != self.new.ends_line()
    }

    pub fn new(before: String, after: String) -> Self {
        Self::with(
            Arc::new(Source::new(before)),
            Arc::new(Source::new(after)),
            Rules::EXACT,
        )
    }

    pub fn with(old: Arc<Source>, new: Arc<Source>, rules: Rules) -> Self {
        let limited = old.ends[old.len()] < old.text.len() || new.ends[new.len()] < new.text.len();
        let mut model = Self {
            old,
            new,
            rules,
            changes: Vec::new(),
            marks: None,
            lost_columns: 0,
            moves: Vec::new(),
            compared: None,
            shift: [0; 2],
            whitespace: false,
            timed_out: false,
            too_large: false,
            added: 0,
            removed: 0,
            limited,
            simplified: false,
        };
        let longest = model.old.text.len().max(model.new.text.len()) as u64;
        model.too_large = rules.size > 0 && longest > rules.size;
        if (rules.advanced || !rules.lines) && !model.too_large {
            model.compare();
        } else {
            model.compare_lines();
        }
        model.whitespace = rules.ignore_trim_whitespace
            && model.changes.is_empty()
            && (0..model.old.len()).any(|i| model.old.line(i) != model.new.line(i));
        model
    }

    /// Only the changes in a moved block, with both places of it side by side.
    pub(super) fn of_move(&self, block: usize) -> Option<Self> {
        let moved = self.moves.get(block)?;
        let (old, new) = (self.old.clone(), self.new.clone());
        let top = moved.old.start.max(moved.new.start);
        let mut model = Self {
            old: old.clone(),
            new: new.clone(),
            rules: self.rules,
            changes: Vec::new(),
            marks: None,
            lost_columns: 0,
            moves: self.moves.clone(),
            compared: Some(block),
            shift: [top - moved.old.start, top - moved.new.start],
            whitespace: false,
            timed_out: false,
            too_large: false,
            added: 0,
            removed: 0,
            limited: self.limited,
            simplified: false,
        };
        let lines = |range: &Range<usize>, most: usize| range.start.min(most)..range.end.min(most);
        for hunk in &moved.changes {
            model.push(lines(&hunk.old, old.len()), lines(&hunk.new, new.len()));
        }
        let marks = moved.changes.iter().flat_map(|hunk| hunk.marks.clone());
        model.marks = Some(in_bytes(marks, &old.editor_lines(), &new.editor_lines()));
        Some(model)
    }

    /// Space for the longest line number beside letters of a size.
    pub(super) fn gutter(&self, size: f32) -> gpui::Pixels {
        let lines = self.old.len().max(self.new.len()).max(100);
        let digits = (lines.ilog10() + 1) as f32;
        gpui::px((12. + 8. * digits * size / super::options::USUAL).ceil())
    }

    fn compare(&mut self) {
        let (old, new) = (self.old.clone(), self.new.clone());
        let (left, right) = (old.editor_lines(), new.editor_lines());
        let (trim, time) = (self.rules.ignore_trim_whitespace, self.rules.time);
        let found = if self.rules.advanced {
            advanced::compare(&left, &right, trim, time, self.rules.moves)
        } else {
            legacy::compare(&left, &right, trim, time)
        };
        self.timed_out = found.timed_out;
        // Here a line includes its end, so the last line of a text without a
        // line feed differs from the same line with one.
        let (mut from, mut last) = ((0, 0), (0, 0));
        let end = (left.len(), right.len());
        let starts = found.hunks.iter().map(|h| (h.old.start, h.new.start));
        let ends = found.hunks.iter().map(|h| (h.old.end, h.new.end));
        for (start, next) in starts.chain([end]).zip(ends.chain([end])) {
            let mut len = (start.0 - from.0)
                .min(old.len().saturating_sub(from.0))
                .min(new.len().saturating_sub(from.1));
            if len > 0 && old.line(from.0 + len - 1).1 != new.line(from.1 + len - 1).1 {
                len -= 1;
            }
            if len > 0 {
                self.push(last.0..from.0, last.1..from.1);
                last = (from.0 + len, from.1 + len);
            }
            from = next;
        }
        self.push(last.0..old.len(), last.1..new.len());
        let marks = found.hunks.into_iter().flat_map(|h| h.marks);
        self.marks = Some(in_bytes(marks, &left, &right));
        self.moves = found.moves;
        for block in &mut self.moves {
            block.old.end = block.old.end.min(old.len());
            block.new.end = block.new.end.min(new.len());
        }
        if self.rules.inline {
            self.join_words();
        }
    }

    fn compare_lines(&mut self) {
        let mut left = 0..self.old.len();
        let mut right = 0..self.new.len();
        self.trim(&mut left, &mut right);
        let anchors = if self.too_large {
            Vec::new()
        } else {
            let (anchors, simplified) = self.matching_lines(&left, &right);
            self.simplified = simplified;
            anchors
        };
        let (mut a, mut b) = (left.start, right.start);
        for (i, j) in anchors.into_iter().chain([(left.end, right.end)]) {
            let (mut old, mut new) = (a..i, b..j);
            // Recover common lines that were too frequent to use as anchors.
            self.trim(&mut old, &mut new);
            self.push(old, new);
            (a, b) = (i + 1, j + 1);
        }
    }

    fn push(&mut self, old: Range<usize>, new: Range<usize>) {
        if old.is_empty() && new.is_empty() {
            return;
        }
        let split = self
            .changes
            .last()
            .map_or(old.start + self.shift[0], |last| {
                last.end(Layout::Split) + old.start - last.old.end
            });
        let unified = old.start + self.added;
        self.added += new.len();
        self.removed += old.len();
        self.changes.push(Change {
            old,
            new,
            split,
            unified,
            inline: false,
        });
    }

    fn key<'a>(&self, source: &'a Source, i: usize) -> (&'a str, bool) {
        let (line, ended) = source.line(i);
        if self.rules.ignore_trim_whitespace {
            (line.trim(), ended)
        } else {
            (line, ended)
        }
    }

    fn equal(&self, old: usize, new: usize) -> bool {
        self.key(&self.old, old) == self.key(&self.new, new)
    }

    /// Changed parts of a displayed line. An empty one is where the other side
    /// has text that this one has not.
    pub(super) fn marks(&self, row: &Row, side: Side, text: &str) -> Vec<Range<usize>> {
        let number = |side| match side {
            Side::Old => row.old,
            Side::New => row.new,
        };
        let Some(line) = number(side).filter(|_| row.changed) else {
            return Vec::new();
        };
        let Some(marks) = &self.marks else {
            let (Some(old), Some(new)) = (row.old, row.new) else {
                return Vec::new();
            };
            let (a, b) = (self.old.display(old, true), self.new.display(new, true));
            let (a, b) = highlight(&a, &b);
            let part = if side == Side::Old { a } else { b };
            return if part.is_empty() { vec![] } else { vec![part] };
        };
        let hunk = self.changes.partition_point(|h| match side {
            Side::Old => h.old.end <= line,
            Side::New => h.new.end <= line,
        });
        if self
            .changes
            .get(hunk)
            .is_none_or(|h| h.old.is_empty() || h.new.is_empty())
        {
            return Vec::new();
        }
        let (source, other) = match side {
            Side::Old => (&self.old, &self.new),
            Side::New => (&self.new, &self.old),
        };
        let range = |mark: &'_ Mark| match side {
            Side::Old => mark.old.clone(),
            Side::New => mark.new.clone(),
        };
        let first = marks.partition_point(|mark| range(mark).end.line < line);
        let mut parts = marks[first..]
            .iter()
            .map(range)
            .take_while(|mark| mark.start.line <= line)
            .filter_map(|mark| {
                let start = if mark.start.line < line {
                    0
                } else {
                    source.display_offset(line, mark.start.column)
                };
                let end = if mark.end.line > line {
                    source.display_offset(line, usize::MAX)
                } else {
                    source.display_offset(line, mark.end.column)
                };
                (start < end || mark.start == mark.end).then_some(start..end)
            })
            .collect::<Vec<_>>();
        let end = source.display_offset(line, usize::MAX);
        if end < text.len() && !source.line(line).1 && other.ends_line() {
            parts.retain(|part| !part.is_empty());
            parts.push(end..text.len());
        }
        parts
    }

    /// All changed parts of a text. An empty one is where the other side has
    /// text that this one has not.
    pub(super) fn words(&self, side: Side) -> Vec<Range<Spot>> {
        let mut paired = (self.changes.iter()).filter(|c| !c.old.is_empty() && !c.new.is_empty());
        if let Some(marks) = &self.marks {
            let Some(mut change) = paired.next() else {
                return Vec::new();
            };
            let mut words = Vec::new();
            for mark in marks {
                while change.new.end <= mark.new.start.line {
                    match paired.next() {
                        Some(next) => change = next,
                        None => return words,
                    }
                }
                if change.new.start <= mark.new.start.line {
                    words.push(match side {
                        Side::Old => mark.old.clone(),
                        Side::New => mark.new.clone(),
                    });
                }
            }
            return words;
        }
        let pairs = paired.flat_map(|change| change.old.clone().zip(change.new.clone()));
        let words = pairs.take(MOST_PAIRS).map(|(old, new)| {
            let parts = highlight(self.old.line(old).0, self.new.line(new).0);
            let (part, line) = match side {
                Side::Old => (parts.0, old),
                Side::New => (parts.1, new),
            };
            let spot = |column| Spot { line, column };
            spot(part.start)..spot(part.end)
        });
        words.filter(|word| word.start != word.end).collect()
    }

    pub(super) fn line_changes(&self) -> Vec<[usize; 4]> {
        if self.limited {
            return vec![];
        }
        self.changes
            .iter()
            .map(|c| {
                [
                    c.old.start + 1,
                    c.old.end + 1,
                    c.new.start + 1,
                    c.new.end + 1,
                ]
            })
            .collect()
    }

    fn trim(&self, a: &mut Range<usize>, b: &mut Range<usize>) {
        while a.start < a.end && b.start < b.end && self.equal(a.start, b.start) {
            a.start += 1;
            b.start += 1;
        }
        while a.start < a.end && b.start < b.end && self.equal(a.end - 1, b.end - 1) {
            a.end -= 1;
            b.end -= 1;
        }
    }

    // Hunt–Szymanski LCS. Visit matching right-hand positions in reverse so a
    // line can only extend a subsequence once. For repetitive inputs, skip very
    // common anchors to bound both the predecessor table and the work per line.
    fn matching_lines(&self, a: &Range<usize>, b: &Range<usize>) -> (Vec<(usize, usize)>, bool) {
        if a.is_empty() || b.is_empty() {
            return (Vec::new(), false);
        }
        let mut positions = HashMap::new();
        for j in b.clone() {
            positions
                .entry(self.key(&self.new, j))
                .or_insert_with(Vec::new)
                .push(j);
        }
        let candidates = a
            .clone()
            .filter_map(|i| positions.get(&self.key(&self.old, i)).map(|js| (i, js)))
            .collect::<Vec<_>>();
        let total = candidates
            .iter()
            .fold(0usize, |n, (_, js)| n.saturating_add(js.len()));
        let simplified = total > MATCH_LIMIT;
        let limit = if simplified {
            MATCH_LIMIT / candidates.len()
        } else {
            usize::MAX
        };
        let mut tails: Vec<usize> = Vec::new();
        let mut nodes: Vec<(usize, usize, usize)> = Vec::new();
        for (i, js) in candidates {
            if js.len() > limit {
                continue;
            }
            for &j in js.iter().rev() {
                let k = tails.partition_point(|&t| nodes[t].1 < j);
                if k < tails.len() && nodes[tails[k]].1 == j {
                    continue;
                }
                let prev = if k == 0 { usize::MAX } else { tails[k - 1] };
                if k == tails.len() {
                    tails.push(nodes.len());
                } else {
                    tails[k] = nodes.len();
                }
                nodes.push((i, j, prev));
            }
        }
        let mut matches = Vec::with_capacity(tails.len());
        if let Some(mut t) = tails.pop() {
            while t != usize::MAX {
                let (i, j, prev) = nodes[t];
                matches.push((i, j));
                t = prev;
            }
        }
        matches.reverse();
        (matches, simplified)
    }

    pub fn rows(&self, layout: Layout) -> usize {
        let (old, new) = (self.old.len(), self.new.len());
        let Some(last) = self.changes.last() else {
            return (old + self.shift[0]).max(new + self.shift[1]);
        };
        let rest = (old.saturating_sub(last.old.end)).max(new.saturating_sub(last.new.end));
        last.end(layout) + rest
    }

    // Number of modified lines strictly before a display-row boundary. This
    // stays flat through unified deletions (even those with a highlight pair)
    // and split fillers, without walking every row of a large deleted hunk.
    pub(super) fn modified_before(&self, row: usize, layout: Layout) -> usize {
        let count = self.changes.partition_point(|h| h.start(layout) <= row);
        let Some(h) = self.changes[..count].last() else {
            return row.saturating_sub(self.shift[1]).min(self.new.len());
        };
        if row >= h.end(layout) {
            (h.new.end + (row - h.end(layout))).min(self.new.len())
        } else {
            h.new.start
                + row
                    .saturating_sub(h.modified_start(layout))
                    .min(h.new.len())
        }
    }

    /// The same for lines of the original.
    fn original_before(&self, row: usize, layout: Layout) -> usize {
        let count = self.changes.partition_point(|h| h.start(layout) <= row);
        let Some(h) = self.changes[..count].last() else {
            return row.saturating_sub(self.shift[0]).min(self.old.len());
        };
        if row >= h.end(layout) {
            (h.old.end + (row - h.end(layout))).min(self.old.len())
        } else {
            h.old.start + (row - h.start(layout)).min(h.old.len())
        }
    }

    /// Visible modified text, in zero-based UTF-16 document coordinates.
    pub(super) fn modified_range(&self, rows: Range<usize>, layout: Layout) -> Option<Range<Pos>> {
        let before = |row| self.modified_before(row, layout);
        self.new.span(self.lines_in(rows, layout, before)?)
    }

    pub(super) fn original_range(&self, rows: Range<usize>, layout: Layout) -> Option<Range<Pos>> {
        let before = |row| self.original_before(row, layout);
        self.old.span(self.lines_in(rows, layout, before)?)
    }

    fn lines_in(
        &self,
        rows: Range<usize>,
        layout: Layout,
        before: impl Fn(usize) -> usize,
    ) -> Option<Range<usize>> {
        let end = rows.end.min(self.rows(layout));
        (rows.start < end).then(|| before(rows.start)..before(end))
    }
}

impl Source {
    /// Whole lines, from the first letter to the last one.
    fn span(&self, lines: Range<usize>) -> Option<Range<Pos>> {
        if lines.is_empty() {
            return None;
        }
        let (first, last) = (lines.start, lines.end - 1);
        let character = self
            .long_line_lengths
            .get(&last)
            .copied()
            .unwrap_or_else(|| self.line(last).0.encode_utf16().count());
        Some(
            Pos {
                line: first,
                character: 0,
            }..Pos {
                line: last,
                character,
            },
        )
    }
}

impl Model {
    /// The text of a side.
    pub(super) fn side(&self, side: Side) -> &Arc<Source> {
        match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        }
    }

    /// Display row of a line of a side.
    pub(super) fn side_row(&self, side: Side, line: usize, layout: Layout) -> Option<usize> {
        match side {
            Side::Old => self.original_row(line, layout),
            Side::New => self.modified_row(line, layout),
        }
    }

    /// Display row of a represented modified line, excluding a trailing
    /// newline's implicit empty line and anything beyond the preview limit.
    pub(super) fn modified_row(&self, line: usize, layout: Layout) -> Option<usize> {
        if line >= self.new.len() {
            return None;
        }
        let count = self.changes.partition_point(|h| h.new.start <= line);
        let Some(h) = self.changes[..count].last() else {
            return Some(line + self.shift[1]);
        };
        Some(if line < h.new.end {
            h.modified_start(layout) + (line - h.new.start)
        } else {
            h.end(layout) + (line - h.new.end)
        })
    }

    /// Display row of a line of the original.
    pub(super) fn original_row(&self, line: usize, layout: Layout) -> Option<usize> {
        if line >= self.old.len() {
            return None;
        }
        let count = self.changes.partition_point(|h| h.old.start <= line);
        let Some(h) = self.changes[..count].last() else {
            return Some(line + self.shift[0]);
        };
        Some(if line < h.old.end {
            h.start(layout) + (line - h.old.start)
        } else {
            h.end(layout) + (line - h.old.end)
        })
    }

    /// The row in another comparison of the same texts.
    pub(super) fn carry(&self, row: usize, from: Layout, other: &Self, to: Layout) -> usize {
        if std::ptr::eq(self, other) {
            return self.translate(row, from, to);
        }
        let at = self.row(row, from);
        let removed = from == Layout::Unified && at.changed && !at.insertion;
        let new = at.new.filter(|_| !removed);
        new.and_then(|line| other.modified_row(line, to))
            .or_else(|| at.old.and_then(|line| other.original_row(line, to)))
            .unwrap_or_else(|| other.rows(to))
    }

    /// Keep the first visible source line on screen when a resize crosses the
    /// threshold. The split row for a replacement maps to its deletion first.
    pub fn translate(&self, index: usize, from: Layout, to: Layout) -> usize {
        let pos = self.changes.partition_point(|h| h.start(from) <= index);
        if pos == 0 || from == to {
            return index;
        }
        let h = &self.changes[pos - 1];
        if index >= h.end(from) {
            return h.end(to) + index - h.end(from);
        }
        let offset = index - h.start(from);
        h.start(to)
            + match from {
                _ if h.inline => offset,
                Layout::Unified if offset >= h.old.len() => offset - h.old.len(),
                Layout::Split if offset >= h.old.len() => offset + h.old.len(),
                _ => offset,
            }
    }

    pub(super) fn actionable(&self) -> bool {
        !self.changes.is_empty()
            && self.compared.is_none()
            && !self.limited
            && !self.simplified
            && self.old.long_line_lengths.is_empty()
            && self.new.long_line_lengths.is_empty()
    }

    pub(super) fn change_at(&self, index: usize, layout: Layout) -> Option<usize> {
        let i = self
            .changes
            .partition_point(|h| h.start(layout) <= index)
            .checked_sub(1)?;
        (index < self.changes[i].end(layout)).then_some(i)
    }

    pub fn row(&self, index: usize, layout: Layout) -> Row {
        let pos = self.changes.partition_point(|h| h.start(layout) <= index);
        let [mut old, mut new] = self.shift.map(|shift| index.checked_sub(shift));
        if pos > 0 {
            let h = &self.changes[pos - 1];
            if index < h.end(layout) {
                let mut offset = index - h.start(layout);
                let mut insertion = layout == Layout::Unified && h.inline;
                if !h.pairs(layout) && offset >= h.old.len() {
                    offset -= h.old.len();
                    insertion = true;
                }
                return Row {
                    old: h.old.clone().nth(offset),
                    new: h.new.clone().nth(offset),
                    changed: true,
                    insertion,
                };
            }
            old = Some(h.old.end + index - h.end(layout));
            new = Some(h.new.end + index - h.end(layout));
        }
        Row {
            old: old.filter(|&line| line < self.old.len()),
            new: new.filter(|&line| line < self.new.len()),
            changed: false,
            insertion: false,
        }
    }
}

fn in_bytes(marks: impl Iterator<Item = Mark>, old: &[&str], new: &[&str]) -> Vec<Mark> {
    let mut a = Columns::default();
    let mut b = Columns::default();
    let marks = marks.map(|m| Mark {
        old: a.bytes(old, m.old.start)..a.bytes(old, m.old.end),
        new: b.bytes(new, m.new.start)..b.bytes(new, m.new.end),
    });
    marks.collect()
}

/// Turns columns of characters into bytes. The marks of a long line come in order.
#[derive(Default)]
struct Columns {
    at: Option<(Spot, usize)>,
}

impl Columns {
    fn bytes(&mut self, lines: &[&str], spot: Spot) -> Spot {
        let (from, byte) = match self.at {
            Some((at, byte)) if at.line == spot.line && at.column <= spot.column => {
                (at.column, byte)
            }
            _ => (0, 0),
        };
        let rest = &lines[spot.line][byte..];
        let byte = byte
            + rest
                .char_indices()
                .nth(spot.column - from)
                .map_or(rest.len(), |(i, _)| i);
        self.at = Some((spot, byte));
        Spot {
            line: spot.line,
            column: byte,
        }
    }
}

/// Byte offsets at character boundaries for GPUI's text highlights.
pub(super) fn highlight(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let head: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let tail: usize = old[head..]
        .chars()
        .rev()
        .zip(new[head..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    (head..old.len() - tail, head..new.len() - tail)
}

#[cfg(test)]
mod tests {
    use super::{Layout::*, *};

    fn at(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    fn assert_alignment(model: &Model) {
        for mode in [Split, Unified] {
            let (mut a, mut b) = (0, 0);
            for i in 0..model.rows(mode) {
                let row = model.row(i, mode);
                if !row.changed {
                    assert_eq!(model.old.line(a), model.new.line(b));
                }
                if (mode == Split || !row.insertion)
                    && let Some(old) = row.old
                {
                    assert_eq!(old, a);
                    assert_eq!(model.original_row(a, mode), Some(i));
                    a += 1;
                }
                if (mode == Split || !row.changed || row.insertion)
                    && let Some(new) = row.new
                {
                    assert_eq!(new, b);
                    assert_eq!(model.modified_row(b, mode), Some(i));
                    let end = model.new.line(b).0.encode_utf16().count();
                    assert_eq!(
                        model.modified_range(i..i + 1, mode),
                        Some(at(b, 0)..at(b, end))
                    );
                    b += 1;
                } else {
                    assert_eq!(model.modified_range(i..i + 1, mode), None);
                }
                let old = row.old.filter(|_| mode == Split || !row.insertion);
                let shown = model.original_range(i..i + 1, mode);
                assert_eq!(shown.map(|range| range.start.line), old);
            }
            assert_eq!((a, b), (model.old.len(), model.new.len()));
            assert_eq!(model.modified_row(b, mode), None);
        }
    }

    #[test]
    fn modified_viewports_skip_deletions_and_fillers_and_keep_raw_utf16_columns() {
        let model = Model::new(
            "head\na\nb\nc\ntail\n".into(),
            "head\r\n\t🦀é\r\ntail\r\n".into(),
        );
        assert_alignment(&model);
        assert_eq!(model.row(1, Unified).new, Some(1)); // highlight pair only
        assert_eq!(model.modified_range(1..4, Unified), None);
        assert_eq!(model.modified_range(2..4, Split), None);
        let changed = Some(at(1, 0)..at(1, 4));
        assert_eq!(model.modified_range(1..5, Unified), changed);
        assert_eq!(model.modified_range(1..4, Split), changed);
        for layout in [Split, Unified] {
            assert_eq!(model.modified_range(0..0, layout), None);
            assert_eq!(model.modified_range(9..usize::MAX, layout), None);
            assert_eq!(
                model.modified_range(2..usize::MAX, layout),
                Some(at(if layout == Unified { 1 } else { 2 }, 0)..at(2, 4))
            );
        }
    }

    #[test]
    fn modified_endpoints_use_full_lines_and_stop_at_preview_limit() {
        let long = "🦀".repeat(DISPLAY_BYTES);
        let model = Model::new(String::new(), format!("{long}\r\n\n{long}"));
        let limited = Model::new(String::new(), "\n".repeat(LINE_LIMIT + 1));
        let deleted = Model::new("gone\n".into(), String::new());
        for layout in [Split, Unified] {
            assert_eq!(
                model.modified_range(0..1, layout),
                Some(at(0, 0)..at(0, DISPLAY_BYTES * 2))
            );
            assert_eq!(model.modified_range(1..2, layout), Some(at(1, 0)..at(1, 0)));
            assert_eq!(
                model.modified_range(0..3, layout),
                Some(at(0, 0)..at(2, DISPLAY_BYTES * 2))
            );
            assert_eq!(limited.modified_row(LINE_LIMIT, layout), None);
            assert_eq!(
                limited.modified_range(0..usize::MAX, layout),
                Some(at(0, 0)..at(LINE_LIMIT - 1, 0))
            );
            assert_eq!(deleted.modified_row(0, layout), None);
            assert_eq!(deleted.modified_range(0..1, layout), None);
        }
    }

    #[test]
    fn replacements_align_insertions_removals_and_preserve_resize_anchor() {
        let m = Model::new(
            "head\na\nb\nmid\ntail\n".into(),
            "head\nc\nmid\nx\ny\ntail\n".into(),
        );
        assert_alignment(&m);
        assert_eq!((m.added, m.removed, m.changes.len()), (3, 2, 2));
        assert_eq!((m.rows(Split), m.rows(Unified)), (7, 8));
        assert_eq!(m.row(2, Split).new, None);
        assert_eq!(m.row(4, Split).old, None);
        assert_eq!(m.changes[1].start(Unified), 5);
        for i in 0..m.rows(Split) {
            let unified = m.translate(i, Split, Unified);
            assert_eq!(m.translate(unified, Unified, Split), i);
        }
        let longer = Model::new("a\n".into(), "b\nc\n".into());
        assert_eq!(longer.translate(1, Split, Unified), 2);
        assert_eq!(longer.translate(1, Unified, Split), 0);
    }

    #[test]
    fn mixed_comparison_endings_keep_document_positions_and_original_text() {
        let text = "a\rb😀\r\nc\nd\r";
        let model = Model::new("a\nb😀\nc\nd\n".into(), text.into());
        assert!(model.changes.is_empty());
        assert_eq!(model.new.text, text);
        assert_eq!(model.new.len(), 4);
        assert_eq!(model.new.display(1, false), "b😀");
        for layout in [Layout::Split, Layout::Unified] {
            assert_eq!(model.modified_range(0..2, layout), Some(at(0, 0)..at(1, 3)));
            assert_eq!(model.modified_range(2..4, layout), Some(at(2, 0)..at(3, 1)));
        }
    }

    #[test]
    fn line_endings_unicode_and_highlights() {
        let crlf = Model::new("first\r\nlast\r\n".into(), "first\nlast\n".into());
        assert!(crlf.changes.is_empty());
        let eof = Model::new("é\n".into(), "é".into());
        assert_eq!((eof.added, eof.removed), (1, 1));
        assert_eq!(eof.new.display(0, true), "é  ⟨no newline⟩");
        assert!(eof.ends_differ() && !crlf.ends_differ());
        assert!(!Model::new(String::new(), "é".into()).ends_differ());
        let (a, b) = ("α🦀abc", "αéabc");
        let (old, new) = highlight(a, b);
        assert_eq!((&a[old], &b[new]), ("🦀", "é"));
        assert_eq!(highlight("abc", "abbc"), (2..2, 2..3));
        let long = Source::new("abc🦀".repeat(DISPLAY_BYTES));
        assert!(long.display(0, false).ends_with('…'));
    }

    #[test]
    fn repeated_lines_are_bounded_and_keep_distinct_anchors() {
        let repeated = "same\n".repeat(2_000);
        let m = Model::new(
            format!("old\n{repeated}anchor\n{repeated}left\n"),
            format!("new\n{repeated}anchor\n{repeated}right\n"),
        );
        assert!(m.simplified);
        assert_eq!((m.added, m.removed, m.changes.len()), (2, 2, 2));
        assert_alignment(&m);
        let full = Model::new("\n".repeat(LINE_LIMIT + 1), String::new());
        assert!(full.limited);
        assert_eq!(full.rows(Split), LINE_LIMIT);
    }

    const ADVANCED: Rules = Rules {
        advanced: true,
        ..Rules::EXACT
    };
    const LEGACY: Rules = Rules {
        lines: false,
        ..Rules::EXACT
    };

    fn compared(old: &str, new: &str, rules: Rules) -> Model {
        let source = |text: &str| Arc::new(Source::new(text.into()));
        Model::with(source(old), source(new), rules)
    }

    // Every text of zero to five lines over a two-symbol alphabet.
    fn small_files() -> Vec<String> {
        (1..64u32)
            .map(|n| {
                (0..n.ilog2())
                    .map(|bit| if n & (1 << bit) == 0 { "a\n" } else { "b\n" })
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn changes_align_both_files_with_and_without_a_last_line_feed() {
        let files = small_files();
        for rules in [ADVANCED, LEGACY] {
            for before in &files {
                for after in &files {
                    assert_alignment(&compared(before, after, rules));
                    for (before, after) in [
                        (before.trim_end(), after.as_str()),
                        (before.as_str(), after.trim_end()),
                        (before.trim_end(), after.trim_end()),
                    ] {
                        assert_alignment(&compared(before, after, rules));
                    }
                    assert_eq!(
                        compared(before, after, rules).changes.is_empty(),
                        before == after
                    );
                }
            }
            let eof = compared("a\nlast", "a\nlast\n", rules);
            assert_eq!((eof.added, eof.removed, eof.changes.len()), (1, 1, 1));
            let text = eof.old.display(1, true);
            assert_eq!(text, "last  ⟨no newline⟩");
            assert_eq!(
                eof.marks(&eof.row(1, Split), Side::Old, &text).pop(),
                Some(4..text.len())
            );
        }
    }

    #[test]
    fn whitespace_around_lines_can_be_ignored_by_every_comparison() {
        let (old, new) = ("if a {\n\tb();\n}\nend\n", "if a {  \n    b();\n}\nEND\n");
        for rules in [Rules::EXACT, LEGACY, ADVANCED] {
            let all = compared(old, new, rules);
            assert_eq!((all.added, all.removed), (3, 3));
            assert!(!all.whitespace);
            let rules = Rules {
                ignore_trim_whitespace: true,
                ..rules
            };
            let less = compared(old, new, rules);
            assert_eq!((less.added, less.removed), (1, 1));
            assert_eq!(less.changes[0].ranges(), (3..4, 3..4));
            // Each side keeps its own text.
            let row = less.row(1, Split);
            assert_eq!(less.old.raw(1..2), "\tb();\n");
            assert_eq!((row.old, row.new, row.changed), (Some(1), Some(1), false));
            assert!(compared("a\n", " a\n", rules).whitespace);
            assert!(!compared("a\n", "a\r\n", rules).whitespace);
        }
    }

    #[test]
    fn marks_are_bytes_of_the_displayed_line() {
        let model = compared("\té one two\n", "\té one three\n", ADVANCED);
        let row = model.row(0, Split);
        let (old, new) = (model.old.display(0, true), model.new.display(0, true));
        let part = |side, text: &str| {
            let marks = model.marks(&row, side, text);
            assert_eq!(marks.len(), 1);
            text[marks[0].clone()].to_owned()
        };
        assert_eq!(part(Side::Old, &old), "two");
        assert_eq!(part(Side::New, &new), "three");
        // An addition leaves an empty mark where the other side has nothing.
        let model = compared("call(a);\n", "call(a, b);\n", ADVANCED);
        let row = model.row(0, Split);
        assert_eq!(model.marks(&row, Side::Old, "call(a);").pop(), Some(6..6));
        assert_eq!(
            model.marks(&row, Side::New, "call(a, b);").pop(),
            Some(6..9)
        );
        // Whole added lines have no marks of their own.
        let model = compared("a\nb\n", "a\nx\nb\n", ADVANCED);
        assert!(model.marks(&model.row(1, Split), Side::New, "x").is_empty());
    }

    #[test]
    fn another_comparison_of_the_same_texts_keeps_the_line() {
        let (old, new) = ("a\nb\nc\nd\n", "a\n b\nC\nD\nd\n");
        let all = compared(old, new, ADVANCED);
        let less = compared(
            old,
            new,
            Rules {
                ignore_trim_whitespace: true,
                ..ADVANCED
            },
        );
        let line = |model: &Model, row| model.row(row, Split).new;
        for row in 0..all.rows(Split) {
            let there = all.carry(row, Split, &less, Split);
            assert_eq!(line(&less, there), line(&all, row));
        }
        // A removed line is found by its number in the original.
        let removed = all.changes[0].start(Unified) + 1;
        assert_eq!(all.row(removed, Unified).old, Some(2));
        let there = all.carry(removed, Unified, &less, Split);
        assert_eq!(less.row(there, Split).old, Some(2));
    }

    #[test]
    fn a_text_over_the_size_limit_is_one_change() {
        let rules = Rules {
            size: 8,
            ..ADVANCED
        };
        let model = compared("a\nb\nsame\nc\nz\n", "a\nx\nsame\ny\nz\n", rules);
        assert!(model.too_large);
        assert_eq!(model.changes.len(), 1);
        assert_eq!(model.changes[0].ranges(), (1..4, 1..4));
        assert!(!compared("a\n", "b\n", rules).too_large);
    }

    #[test]
    fn small_diffs_match_exact_lcs_and_reconstruct_both_files() {
        let files = small_files();
        for before in &files {
            for after in &files {
                let m = Model::new(before.clone(), after.clone());
                assert_alignment(&m);
                let mut lcs = [[0; 6]; 6];
                for i in 0..m.old.len() {
                    for j in 0..m.new.len() {
                        lcs[i + 1][j + 1] = if m.old.line(i) == m.new.line(j) {
                            lcs[i][j] + 1
                        } else {
                            lcs[i][j + 1].max(lcs[i + 1][j])
                        };
                    }
                }
                let matched = lcs[m.old.len()][m.new.len()];
                assert_eq!(m.added, m.new.len() - matched);
                assert_eq!(m.removed, m.old.len() - matched);
            }
        }
    }
}
