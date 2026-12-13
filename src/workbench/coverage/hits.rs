//! Test coverage positions are UTF-16, with an exclusive range end. Compute
//! the requested offsets in one pass, even on minified, single-line sources.
use super::*;
use gpui::{App, HighlightStyle, rgba};
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider, TextDecoration};
use host::testing::CoverageEntry;
use std::ops::Range;

#[derive(Debug, Default)]
pub(super) struct Line {
    pub hits: u64,
    statements: usize,
    missed: usize,
    branches: u64,
    declarations: u64,
}

impl Line {
    pub fn uncovered(&self) -> bool {
        self.hits == 0 || self.missed > 0 || self.branches > 0
    }

    fn color(&self, colors: theme::Palette) -> u32 {
        if self.hits == 0 {
            0xe05252
        } else if self.uncovered() {
            colors.modified
        } else {
            colors.added
        }
    }

    pub fn label(&self) -> String {
        let noun = match (self.statements, self.hits) {
            (0, 1) => "declaration hit",
            (0, _) => "declaration hits",
            (_, 1) => "hit",
            _ => "hits",
        };
        let mut label = format!("{} {noun}", self.hits);
        if self.statements > 1 {
            label.push_str(&format!(
                " · {}/{} statements",
                self.statements - self.missed,
                self.statements
            ));
        }
        if self.branches != 0 {
            label.push_str(&format!(
                " · {} missed branch{}",
                self.branches,
                if self.branches == 1 { "" } else { "es" }
            ));
        }
        label
    }
}

#[derive(Default)]
pub(super) struct Hits {
    pub lines: BTreeMap<usize, Line>,
    ranges: Vec<(Range<usize>, bool)>,
}

impl Hits {
    pub fn from_entries(text: &str, entries: &[CoverageEntry]) -> Option<Self> {
        if entries.len() > 50_000 {
            return None;
        }
        let mut offsets = BTreeMap::new();
        for e in entries {
            offsets.insert(e.start, None);
            offsets.insert(e.end, None);
        }
        let mut pos = Pos::default();
        let mut pending = offsets.iter_mut().peekable();
        for (byte, ch) in text.char_indices().chain([(text.len(), '\0')]) {
            while pending.peek().is_some_and(|(at, _)| **at <= pos) {
                let (at, out) = pending.next().unwrap();
                if *at == pos {
                    *out = Some(byte);
                }
            }
            if pending.peek().is_none() {
                break;
            }
            if ch == '\n' {
                pos.line += 1;
                pos.character = 0;
            } else {
                pos.character += ch.len_utf16();
            }
        }
        let mut hits = Self::default();
        let mut budget = 250_000usize;
        for e in entries {
            let (Some(start), Some(end)) = (offsets[&e.start], offsets[&e.end]) else {
                continue;
            };
            if start > end {
                continue;
            }
            if e.declaration {
                // A declaration can span a whole function. Its count must never
                // paint an unexecuted statement inside the function as covered.
                let line = hits.lines.entry(e.start.line).or_default();
                line.declarations = line.declarations.saturating_add(e.count);
                continue;
            }
            if start < end {
                hits.ranges.push((start..end, e.count > 0));
            }
            let last = if e.end.line > e.start.line && e.end.character == 0 {
                e.end.line - 1
            } else {
                e.end.line
            };
            budget = budget.checked_sub(last - e.start.line + 1)?;
            for i in e.start.line..=last {
                let line = hits.lines.entry(i).or_default();
                line.statements += 1;
                line.hits = line.hits.saturating_add(e.count);
                line.missed += usize::from(e.count == 0);
                if i == e.start.line {
                    line.branches += u64::from(e.missed_branches);
                }
            }
        }
        for line in hits.lines.values_mut() {
            if line.statements == 0 {
                line.hits = line.declarations;
            }
        }
        Some(hits)
    }

    pub fn highlights(&self, cx: &App) -> Vec<TextDecoration> {
        let colors = theme::palette(cx);
        self.ranges
            .iter()
            .map(|(range, covered)| {
                let color = if *covered { colors.added } else { 0xe05252 };
                TextDecoration::new(
                    range.clone(),
                    HighlightStyle {
                        background_color: Some(rgba((color << 8) | 0x35).into()),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    pub fn next(&self, row: usize, forward: bool) -> Option<usize> {
        let mut missing = self
            .lines
            .iter()
            .filter_map(|(&i, v)| v.uncovered().then_some(i));
        if forward {
            missing
                .clone()
                .find(|&i| i > row)
                .or_else(|| missing.next())
        } else {
            missing
                .clone()
                .rev()
                .find(|&i| i < row)
                .or_else(|| missing.next_back())
        }
    }
}

impl LineDecorationProvider for Hits {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let colors = theme::palette(cx);
        self.lines
            .range(rows)
            .map(|(&row, line)| {
                LineDecoration::new(row)
                    .with_background(rgba((line.color(colors) << 8) | 0x23).into())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(lo: (usize, usize), hi: (usize, usize), hits: u64) -> CoverageEntry {
        CoverageEntry {
            start: Pos {
                line: lo.0,
                character: lo.1,
            },
            end: Pos {
                line: hi.0,
                character: hi.1,
            },
            count: hits,
            declaration: false,
            missed_branches: 0,
        }
    }

    #[test]
    fn utf16_boundaries_mixed_hits_and_exclusive_line_ends() {
        let hits = Hits::from_entries(
            "😀a b\nsecond\nlast",
            &[
                entry((0, 2), (0, 3), 4),
                entry((0, 4), (0, 5), 0),
                entry((0, 1), (0, 2), 17),
                entry((1, 0), (2, 0), 3),
                entry((5, 0), (8, 0), 99),
            ],
        )
        .unwrap();
        assert_eq!(hits.ranges, [(4..5, true), (6..7, false), (8..15, true)]);
        assert_eq!(hits.lines.len(), 2);
        assert_eq!(hits.lines[&0].label(), "4 hits · 1/2 statements");
        assert!(!hits.lines[&1].uncovered());
        assert_eq!(hits.next(1, true), Some(0));
    }

    #[test]
    fn declaration_does_not_hide_misses_and_branch_navigation_wraps() {
        let hits = Hits::from_entries(
            "a\nb\nc\n",
            &[
                CoverageEntry {
                    declaration: true,
                    ..entry((0, 0), (3, 0), 7)
                },
                entry((0, 0), (0, 0), 0),
                CoverageEntry {
                    missed_branches: 1,
                    ..entry((2, 0), (2, 1), 1)
                },
            ],
        )
        .unwrap();
        assert_eq!(hits.lines.len(), 2);
        assert_eq!(hits.lines[&0].hits, 0);
        assert_eq!(hits.lines[&2].label(), "1 hit · 1 missed branch");
        assert_eq!(hits.next(0, false), Some(2));
        assert_eq!(hits.next(2, true), Some(0));
    }
}
