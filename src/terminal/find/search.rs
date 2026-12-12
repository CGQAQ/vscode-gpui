//! Search a private snapshot, never a live parser. Row numbers start at the
//! oldest line of scrollback. Columns are VT cells, not bytes or characters.
use regex::{Regex, RegexBuilder};
use vt100::Screen;

type Cell = (usize, u16);

#[derive(Default, Clone, Copy)]
pub(super) struct Options {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

impl Options {
    pub fn pattern(self, query: &str) -> Result<Regex, regex::Error> {
        let mut pattern = if self.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        if self.word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.case)
            .build()
    }
}

#[derive(Default)]
pub(super) struct Matches {
    spans: Vec<(Cell, Cell)>,
    pub index: usize,
    history: usize,
}

impl Matches {
    pub fn scan(mut screen: Screen, pattern: &Regex) -> Self {
        screen.set_scrollback(usize::MAX);
        let history = screen.scrollback();
        let (rows, cols) = screen.size();
        let mut spans = Vec::new();
        let mut text = String::new();
        // Each byte offset starts a complete display cell, including any
        // combining marks. A wide glyph has one offset but covers two columns.
        let mut cells = Vec::new();
        for line in 0..history + usize::from(rows) {
            screen.set_scrollback(history.saturating_sub(line));
            let row = line.saturating_sub(history) as u16;
            let mut len = text.len();
            for col in 0..cols {
                // Older lines can retain their original width after resize.
                let Some(cell) = screen.cell(row, col) else {
                    break;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                cells.push((text.len(), (line, col), cell.is_wide()));
                if cell.has_contents() {
                    text.push_str(cell.contents());
                    len = text.len();
                } else {
                    text.push(' ');
                }
            }
            if screen.row_wrapped(row) && line + 1 < history + usize::from(rows) {
                continue;
            }
            for found in pattern.find_iter(&text[..len]).filter(|m| !m.is_empty()) {
                let start = cells.partition_point(|c| c.0 <= found.start()) - 1;
                let end = cells.partition_point(|c| c.0 < found.end()) - 1;
                let (_, (row, col), wide) = cells[end];
                let span = (cells[start].1, (row, col + u16::from(wide)));
                if spans.last() != Some(&span) {
                    spans.push(span);
                }
            }
            text.clear();
            cells.clear();
        }
        // Terminal search begins with the most recent occurrence.
        Self {
            index: spans.len().saturating_sub(1),
            spans,
            history,
        }
    }

    pub fn count(&self) -> usize {
        self.spans.len()
    }

    pub fn retain_selection(&mut self, old: &Self) {
        if let Some(span) = old.spans.get(old.index)
            && let Ok(index) = self.spans.binary_search(span)
        {
            self.index = index;
        }
    }

    pub fn step(&mut self, delta: isize) {
        let len = self.count();
        if len != 0 {
            self.index = (self.index as isize + delta).rem_euclid(len as isize) as usize;
        }
    }

    pub fn reveal(&self, screen: &mut Screen) {
        let Some(&((first, _), (last, _))) = self.spans.get(self.index) else {
            return;
        };
        let rows = usize::from(screen.size().0);
        let top = self.history.saturating_sub(screen.scrollback());
        if first < top || last >= top + rows {
            let margin = rows.saturating_sub(last - first + 1) / 2;
            screen.set_scrollback(self.history.saturating_sub(first.saturating_sub(margin)));
        }
    }

    pub fn current_row(&self, offset: usize) -> Option<usize> {
        let &((row, _), _) = self.spans.get(self.index)?;
        row.checked_sub(self.history.saturating_sub(offset))
    }

    pub fn highlight(&self, offset: usize, row: u16, col: u16) -> Option<bool> {
        let at = (self.history.saturating_sub(offset) + usize::from(row), col);
        let i = self.spans.partition_point(|s| s.1 < at);
        (self.spans.get(i)?.0 <= at).then_some(i == self.index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt100::Parser;

    #[test]
    fn scrollback_and_live_rows_wrap_in_both_directions() {
        let mut p = Parser::new(3, 12, 20);
        p.process(b"FIRST\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\nfirst");
        let mut found = Matches::scan(
            p.screen().clone(),
            &Options::default().pattern("first").unwrap(),
        );
        assert_eq!(found.count(), 2);
        assert_eq!(found.index, 1);
        found.step(1);
        assert_eq!(found.index, 0);
        found.reveal(p.screen_mut());
        assert_eq!(p.screen().scrollback(), 5);
        assert_eq!(found.current_row(5), Some(0));
        assert_eq!(found.highlight(5, 0, 4), Some(true));
        assert_eq!(found.highlight(5, 0, 5), None);
        found.step(-1);
        found.reveal(p.screen_mut());
        assert_eq!(p.screen().scrollback(), 0);
        assert_eq!(found.highlight(0, 2, 0), Some(true));
        assert_eq!(found.highlight(5, 0, 0), Some(false));
    }

    #[test]
    fn finds_wide_and_combining_cells_on_both_sides_of_soft_wrap_only() {
        let mut p = Parser::new(2, 6, 10);
        p.process("a🎯中e\u{301}bc\r\nnext".as_bytes());
        let scan = |term| {
            Matches::scan(
                p.screen().clone(),
                &Options::default().pattern(term).unwrap(),
            )
        };
        let found = scan("🎯中e\u{301}b");
        assert_eq!(found.spans, [((0, 1), (1, 0))]);
        assert_eq!(found.highlight(1, 0, 0), None);
        assert_eq!(found.highlight(1, 0, 2), Some(true));
        assert_eq!(found.highlight(0, 0, 0), Some(true));
        assert_eq!(found.highlight(0, 0, 1), None);
        assert_eq!(scan("中").spans, [((0, 3), (0, 4))]);
        assert_eq!(scan("\u{301}").spans, [((0, 5), (0, 5))]);
        assert_eq!(scan("bcnext").count(), 0);
        assert_eq!(p.screen().scrollback(), 0);
    }

    #[test]
    fn counts_only_retained_output_and_skips_styling_and_padding() {
        let mut p = Parser::new(2, 8, 3);
        p.process(b"discard\r\nfoo\r\nfoo\r\nfoo\r\nfoo\r\n\x1b[31mfoo\x1b[0m");
        let scan = |pattern| {
            Matches::scan(
                p.screen().clone(),
                &Options::default().pattern(pattern).unwrap(),
            )
        };
        assert_eq!(scan("discard").count(), 0);
        assert_eq!(scan("foo").count(), 5);
        assert_eq!(scan("foo ").count(), 0);
        assert_eq!(scan("31m").count(), 0);
        let mut found = scan("foo");
        found.step(-7);
        assert_eq!(found.index, 2);
        found.reveal(p.screen_mut());
        assert_eq!(found.current_row(p.screen().scrollback()), Some(0));
    }

    #[test]
    fn search_modes_invalid_patterns_and_output_updates() {
        let mut p = Parser::new(4, 30, 4);
        p.process(b"FOO foo Foobar foo. foo1");
        let mut options = Options::default();
        let scan = |p: &Parser, options: Options, text| {
            Matches::scan(p.screen().clone(), &options.pattern(text).unwrap())
        };
        assert_eq!(scan(&p, options, "foo.").count(), 1);
        options.word = true;
        assert_eq!(scan(&p, options, "foo").count(), 3);
        options.case = true;
        assert_eq!(scan(&p, options, "foo").count(), 2);
        options.regex = true;
        assert_eq!(scan(&p, options, "foo[0-9]").count(), 1);
        assert_eq!(scan(&p, options, "^").count(), 0);
        assert!(options.pattern("[").is_err());
        let old = scan(&p, options, "foo");
        p.process(b"\r\nfoo");
        let mut new = scan(&p, options, "foo");
        new.retain_selection(&old);
        assert_eq!((new.index, new.count()), (1, 3));
        p.process(b"\x1b[?1049h");
        assert_eq!(scan(&p, options, "foo").count(), 0);
    }
}
