//! Test coverage positions are UTF-16, with an exclusive range end. Compute
//! the requested offsets in one pass, even on minified, single-line sources.
use super::*;
use gpui::{App, HighlightStyle, rgba};
use gpui_kit::component::input::TextDecoration;
use host::testing::CoverageEntry;
use std::cmp::Reverse;
use std::ops::Range;

/// Stands for the end of a line. Reports without columns use it.
const REST: usize = usize::MAX;

#[derive(Debug, Default)]
pub(in crate::workbench) struct Line {
    pub hits: u64,
    /// Whether it has code that ran, and code that didn't.
    pub covered: bool,
    pub missing: bool,
    statements: usize,
    missed: usize,
    branches: u64,
    declarations: u64,
}

impl Line {
    pub fn uncovered(&self) -> bool {
        self.hits == 0 || self.missed > 0 || self.branches > 0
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

/// A part of the text, and whether it ran. A function only takes its room.
struct Piece {
    range: Range<usize>,
    ran: Option<bool>,
}

/// Code inside other code takes its part out of what is around it.
fn flatten(mut pieces: Vec<Piece>) -> Vec<(Range<usize>, bool)> {
    pieces.sort_by_key(|p| (p.range.start, Reverse(p.range.end), p.ran.is_some()));
    let mut flat = Vec::new();
    let mut add = |range: Range<usize>, ran: Option<bool>| {
        if let Some(ran) = ran.filter(|_| range.start < range.end) {
            flat.push((range, ran));
        }
    };
    let mut around: Vec<Piece> = Vec::new();
    for piece in pieces {
        while let Some(last) = around.pop_if(|last| last.range.end <= piece.range.start) {
            add(last.range, last.ran);
        }
        if let Some(last) = around.last_mut() {
            add(last.range.start..piece.range.start, last.ran);
            last.range.start = piece.range.end;
        }
        around.push(piece);
    }
    while let Some(last) = around.pop() {
        add(last.range, last.ran);
    }
    flat.sort_by_key(|(range, _)| range.start);
    flat
}

#[derive(Default)]
pub(in crate::workbench) struct Hits {
    pub lines: BTreeMap<usize, Line>,
    ranges: Vec<(Range<usize>, bool)>,
}

impl Hits {
    pub fn from_entries(text: &str, entries: &[CoverageEntry]) -> Option<Self> {
        if entries.len() > 50_000 {
            return None;
        }
        // A place without an end goes to the end of its line.
        let end = |start: Pos, end: Pos| {
            if start == end {
                Pos {
                    line: start.line,
                    character: REST,
                }
            } else {
                end
            }
        };
        let mut offsets = BTreeMap::new();
        for e in entries {
            for (lo, hi) in [(e.start, e.end)]
                .into_iter()
                .chain(e.arms.iter().map(|arm| (arm.start, arm.end)))
            {
                offsets.insert(lo, None);
                offsets.insert(hi, None);
                offsets.insert(end(lo, hi), None);
            }
        }
        let mut pos = Pos::default();
        let mut starts = vec![0];
        let mut pending = offsets.iter_mut().peekable();
        for (byte, ch) in text.char_indices().chain([(text.len(), '\0')]) {
            while pending.peek().is_some_and(|(at, _)| **at <= pos) {
                let (at, out) = pending.next().unwrap();
                if *at == pos {
                    *out = Some(byte);
                }
            }
            if ch == '\n' || byte == text.len() {
                // Some tools count past the end of a line.
                while let Some((_, out)) = pending.next_if(|(at, _)| at.line == pos.line) {
                    *out = Some(byte);
                }
            }
            if pending.peek().is_none() {
                break;
            }
            if ch == '\n' {
                starts.push(byte + 1);
                pos.line += 1;
                pos.character = 0;
            } else {
                pos.character += ch.len_utf16();
            }
        }
        let mut hits = Self::default();
        let mut pieces = Vec::new();
        let mut points = Vec::new();
        let place = |lo: Pos, hi: Pos| {
            let range = offsets[&lo]?..offsets[&end(lo, hi)]?;
            (range.start <= range.end).then_some(range)
        };
        let mut budget = 250_000usize;
        for e in entries {
            let (Some(start), Some(end)) = (offsets[&e.start], offsets[&e.end]) else {
                continue;
            };
            if start > end {
                continue;
            }
            pieces.extend(place(e.start, e.end).map(|range| Piece {
                range,
                ran: (!e.declaration).then_some(e.count > 0),
            }));
            for arm in &e.arms {
                if arm.point {
                    points.push((arm.start.line, arm.count > 0));
                } else if let Some(range) = place(arm.start, arm.end) {
                    pieces.push(Piece {
                        range,
                        ran: Some(arm.count > 0),
                    });
                }
            }
            if e.declaration {
                // A declaration can span a whole function. Its count must never
                // paint an unexecuted statement inside the function as covered.
                let line = hits.lines.entry(e.start.line).or_default();
                line.declarations = line.declarations.saturating_add(e.count);
                continue;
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
        hits.ranges = flatten(pieces);
        for (range, ran) in &hits.ranges {
            let line = |byte: usize| starts.partition_point(|start| *start <= byte) - 1;
            for row in line(range.start)..=line(range.end - 1) {
                points.push((row, *ran));
            }
        }
        for (row, ran) in points {
            if let Some(line) = hits.lines.get_mut(&row) {
                line.covered |= ran;
                line.missing |= !ran;
            }
        }
        Some(hits)
    }

    pub fn highlights(&self, cx: &App) -> Vec<TextDecoration> {
        let colors = [Part::Missing, Part::Covered].map(|part| tint(cx, part, Place::Text));
        self.ranges
            .iter()
            .map(|(range, covered)| {
                let color = colors[usize::from(*covered)];
                TextDecoration::new(
                    range.clone(),
                    HighlightStyle {
                        background_color: Some(rgba(color).into()),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    /// The parts of the text that touch a range, and whether they ran.
    pub fn near(&self, range: &Range<usize>) -> impl Iterator<Item = &(Range<usize>, bool)> {
        let first = (self.ranges).partition_point(|(at, _)| at.end <= range.start);
        (self.ranges[first..].iter()).take_while(|(at, _)| at.start < range.end)
    }

    /// Rows for the minimap. Those that need a look win.
    pub fn stripes(&self) -> Vec<(Range<usize>, Part)> {
        let mut stripes: Vec<(Range<usize>, Part)> = Vec::new();
        for (&row, line) in &self.lines {
            let part = match (line.missing, line.covered) {
                (true, _) => Part::Missing,
                (_, true) => Part::Covered,
                _ => continue,
            };
            match stripes.last_mut() {
                Some((rows, last)) if rows.end == row && *last == part => rows.end += 1,
                _ => stripes.push((row..row + 1, part)),
            }
        }
        stripes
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Part {
    Covered,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Place {
    Text,
    Gutter,
    Minimap,
}

/// The colors of a comparison, unless the theme has some for coverage.
pub(in crate::workbench) fn tint(cx: &App, part: Part, place: Place) -> u32 {
    let (key, base, dark, light, chart, strength) = match part {
        Part::Covered => (
            "testing.covered",
            "diffEditor.insertedTextBackground",
            0x9ccc2c33,
            0x9ccc2c40,
            ("charts.green", 0x89d185ff, 0x374e06ff),
            0.6,
        ),
        Part::Missing => (
            "testing.uncovered",
            "diffEditor.removedTextBackground",
            0xff000033,
            0xff000033,
            ("charts.red", 0xf48771ff, 0xb5200dff),
            1.5,
        ),
    };
    let contrast = cx.global::<theme::Active>().kind.starts_with("hc");
    let (key, usual) = match place {
        Place::Text => (
            format!("{key}Background"),
            theme::ink(cx, base, dark, light),
        ),
        Place::Gutter | Place::Minimap => {
            let usual = if contrast {
                theme::ink(cx, chart.0, chart.1, chart.2)
            } else {
                let color = theme::ink(cx, base, dark, light);
                let alpha = (f64::from(color & 0xff) * strength).round().min(255.);
                color & !0xff | alpha as u32
            };
            (format!("{key}{place:?}Background"), usual)
        }
    };
    theme::ink(cx, &key, usual, usual)
}

#[cfg(test)]
mod tests {
    use super::*;
    use host::testing::CoverageArm;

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
            name: String::new(),
            missed_branches: 0,
            arms: vec![],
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
                entry((2, 2), (2, 99), 1),
                entry((5, 0), (8, 0), 99),
            ],
        )
        .unwrap();
        assert_eq!(
            hits.ranges,
            [(4..5, true), (6..7, false), (8..15, true), (17..19, true)]
        );
        assert_eq!(hits.lines.len(), 3);
        assert_eq!(hits.lines[&0].label(), "4 hits · 1/2 statements");
        assert!(!hits.lines[&1].uncovered());
        assert_eq!(hits.next(1, true), Some(0));
    }

    #[test]
    fn code_inside_other_code_has_its_own_color() {
        // A statement that ran, around one that didn't, in a function.
        let text = "if (a) {\n  b();\n  c();\n}\nd();\n";
        let missed = |start, end| CoverageArm {
            start,
            end,
            count: 0,
            point: start == end,
        };
        let entries = [
            CoverageEntry {
                declaration: true,
                ..entry((0, 0), (3, 1), 1)
            },
            CoverageEntry {
                missed_branches: 1,
                arms: vec![missed(
                    Pos {
                        line: 3,
                        character: 1,
                    },
                    Pos {
                        line: 3,
                        character: 1,
                    },
                )],
                ..entry((0, 0), (3, 1), 2)
            },
            entry((1, 2), (1, 6), 0),
            // Without columns it goes to the end of its line.
            entry((4, 0), (4, 0), 1),
        ];
        let hits = Hits::from_entries(text, &entries).unwrap();
        assert_eq!(
            hits.ranges,
            [
                (0..11, true),
                (11..15, false),
                (15..24, true),
                (25..29, true)
            ]
        );
        let flags: Vec<_> = (hits.lines.iter())
            .map(|(row, line)| (*row, line.covered, line.missing))
            .collect();
        assert_eq!(
            flags,
            [
                (0, true, false),
                (1, true, true),
                (2, true, false),
                (3, true, true),
                (4, true, false)
            ]
        );
        use Part::*;
        assert_eq!(
            hits.stripes(),
            [
                (0..1, Covered),
                (1..2, Missing),
                (2..3, Covered),
                (3..4, Missing),
                (4..5, Covered)
            ]
        );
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
