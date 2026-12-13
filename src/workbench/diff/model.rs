//! Store only changed ranges and line offsets. Both layouts use the same hunks.
use crate::document::Pos;
use std::{collections::HashMap, ops::Range};

const LINE_LIMIT: usize = 100_000;
const MATCH_LIMIT: usize = 250_000;
const DISPLAY_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Layout {
    Split,
    Unified,
}

pub(super) struct Source {
    pub(super) text: String,
    ends: Vec<usize>,
    long_line_lengths: HashMap<usize, usize>,
    pub columns: usize,
}

impl Source {
    fn new(text: String) -> Self {
        let mut ends = vec![0];
        let mut long_line_lengths = HashMap::new();
        let mut columns = 0;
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
            columns = columns.max(bytes.len() + tabs * 3);
            end += line.len();
            ends.push(end);
        }
        Self {
            text,
            ends,
            long_line_lengths,
            columns,
        }
    }

    pub fn len(&self) -> usize {
        self.ends.len() - 1
    }

    // Compare line content and the presence of a terminator, ignoring its spelling.
    fn line(&self, i: usize) -> (&str, bool) {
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

    pub(super) fn raw(&self, lines: Range<usize>) -> &str {
        &self.text[self.ends[lines.start]..self.ends[lines.end]]
    }

    pub fn display(&self, i: usize, changed: bool) -> String {
        let (line, terminated) = self.line(i);
        let end = line.floor_char_boundary(DISPLAY_BYTES);
        let mut text = line[..end].replace('\t', "    ");
        if end < line.len() {
            text.push('…');
        }
        if changed && !terminated {
            text.push_str("  ⟨no newline⟩");
        }
        text
    }
}

pub(super) struct Change {
    old: Range<usize>,
    new: Range<usize>,
    split: usize,
    unified: usize,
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
            Layout::Split => (one(&self.old, offset), one(&self.new, offset)),
            Layout::Unified if offset < self.old.len() => {
                (one(&self.old, offset), self.new.start..self.new.start)
            }
            Layout::Unified => (
                self.old.end..self.old.end,
                one(&self.new, offset - self.old.len()),
            ),
        })
    }

    pub(super) fn end(&self, layout: Layout) -> usize {
        match layout {
            Layout::Split => self.split + self.old.len().max(self.new.len()),
            Layout::Unified => self.unified + self.old.len() + self.new.len(),
        }
    }

    // Unified replacements display all deleted rows before the first insertion.
    fn modified_start(&self, layout: Layout) -> usize {
        match layout {
            Layout::Split => self.split,
            Layout::Unified => self.unified + self.old.len(),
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
    pub old: Source,
    pub new: Source,
    pub changes: Vec<Change>,
    pub added: usize,
    pub removed: usize,
    pub limited: bool,
    pub simplified: bool,
}

impl Model {
    pub fn new(before: String, after: String) -> Self {
        let old = Source::new(before);
        let new = Source::new(after);
        let limited = old.ends[old.len()] < old.text.len() || new.ends[new.len()] < new.text.len();
        let mut model = Self {
            old,
            new,
            changes: Vec::new(),
            added: 0,
            removed: 0,
            limited,
            simplified: false,
        };
        let mut left = 0..model.old.len();
        let mut right = 0..model.new.len();
        model.trim(&mut left, &mut right);
        let (anchors, simplified) = model.matching_lines(&left, &right);
        model.simplified = simplified;
        let (mut a, mut b) = (left.start, right.start);
        for (i, j) in anchors.into_iter().chain([(left.end, right.end)]) {
            let (mut old, mut new) = (a..i, b..j);
            // Recover common lines that were too frequent to use as anchors.
            model.trim(&mut old, &mut new);
            if !old.is_empty() || !new.is_empty() {
                let split = model.changes.last().map_or(old.start, |last| {
                    last.end(Layout::Split) + old.start - last.old.end
                });
                let unified = old.start + model.added;
                model.added += new.len();
                model.removed += old.len();
                model.changes.push(Change {
                    old,
                    new,
                    split,
                    unified,
                });
            }
            (a, b) = (i + 1, j + 1);
        }
        model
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
        while a.start < a.end && b.start < b.end && self.old.line(a.start) == self.new.line(b.start)
        {
            a.start += 1;
            b.start += 1;
        }
        while a.start < a.end
            && b.start < b.end
            && self.old.line(a.end - 1) == self.new.line(b.end - 1)
        {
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
                .entry(self.new.line(j))
                .or_insert_with(Vec::new)
                .push(j);
        }
        let candidates = a
            .clone()
            .filter_map(|i| positions.get(&self.old.line(i)).map(|js| (i, js)))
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
        self.changes.last().map_or(self.old.len(), |last| {
            last.end(layout) + self.old.len() - last.old.end
        })
    }

    // Number of modified lines strictly before a display-row boundary. This
    // stays flat through unified deletions (even those with a highlight pair)
    // and split fillers, without walking every row of a large deleted hunk.
    fn modified_before(&self, row: usize, layout: Layout) -> usize {
        let count = self.changes.partition_point(|h| h.start(layout) <= row);
        let Some(h) = self.changes[..count].last() else {
            return row;
        };
        if row >= h.end(layout) {
            h.new.end + (row - h.end(layout))
        } else {
            h.new.start
                + row
                    .saturating_sub(h.modified_start(layout))
                    .min(h.new.len())
        }
    }

    /// Visible modified text, in zero-based UTF-16 document coordinates.
    pub(super) fn modified_range(&self, rows: Range<usize>, layout: Layout) -> Option<Range<Pos>> {
        let end = rows.end.min(self.rows(layout));
        if rows.start >= end {
            return None;
        }
        let first = self.modified_before(rows.start, layout);
        let past = self.modified_before(end, layout);
        if first == past {
            return None;
        }
        let last = past - 1;
        let character = self
            .new
            .long_line_lengths
            .get(&last)
            .copied()
            .unwrap_or_else(|| self.new.line(last).0.encode_utf16().count());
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

    /// Display row of a represented modified line, excluding a trailing
    /// newline's implicit empty line and anything beyond the preview limit.
    pub(super) fn modified_row(&self, line: usize, layout: Layout) -> Option<usize> {
        if line >= self.new.len() {
            return None;
        }
        let count = self.changes.partition_point(|h| h.new.start <= line);
        let Some(h) = self.changes[..count].last() else {
            return Some(line);
        };
        Some(if line < h.new.end {
            h.modified_start(layout) + (line - h.new.start)
        } else {
            h.end(layout) + (line - h.new.end)
        })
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
                Layout::Unified if offset >= h.old.len() => offset - h.old.len(),
                Layout::Split if offset >= h.old.len() => offset + h.old.len(),
                _ => offset,
            }
    }

    pub(super) fn actionable(&self) -> bool {
        !self.changes.is_empty()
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
        let (mut old, mut new) = (index, index);
        if pos > 0 {
            let h = &self.changes[pos - 1];
            if index < h.end(layout) {
                let mut offset = index - h.start(layout);
                let insertion = layout == Layout::Unified && offset >= h.old.len();
                if insertion {
                    offset -= h.old.len();
                }
                return Row {
                    old: h.old.clone().nth(offset),
                    new: h.new.clone().nth(offset),
                    changed: true,
                    insertion,
                };
            }
            old = h.old.end + index - h.end(layout);
            new = h.new.end + index - h.end(layout);
        }
        Row {
            old: Some(old),
            new: Some(new),
            changed: false,
            insertion: false,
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

    #[test]
    fn small_diffs_match_exact_lcs_and_reconstruct_both_files() {
        // Exhaust every pair of zero to five lines over a two-symbol alphabet.
        let files = (1..64u32)
            .map(|n| {
                (0..n.ilog2())
                    .map(|bit| if n & (1 << bit) == 0 { "a\n" } else { "b\n" })
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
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
