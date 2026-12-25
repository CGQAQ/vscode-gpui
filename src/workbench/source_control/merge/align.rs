//! Rows without text that keep the editors of a merge next to each other, and
//! which line of one text belongs to one of another. Lines count from one
//! here, because a row can also stand before the first line.
use super::{
    heights::Heights,
    model::{Block, Group, Model, SIDES, align},
};
use crate::workbench::diff::{Hunk, Mark, Spot};
use std::{collections::BTreeMap, ops::Range};

pub(super) const RESULT: usize = 2;
pub(super) const BASE: usize = 3;

/// Which editors scroll as one, and where there are rows for commands.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Rules {
    pub result: bool,
    pub base: bool,
    /// Whether places without a conflict have commands too.
    pub all: bool,
}

impl Rules {
    /// Whether two editors have the same height for the same lines.
    pub fn joins(self, a: usize, b: usize) -> bool {
        let own = |editor| match editor {
            RESULT => self.result,
            BASE => self.base,
            _ => true,
        };
        a == b || own(a) && own(b)
    }
}

/// Rows after a line, or before the first one, in this order.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Gap {
    /// Below the find box, before the first line.
    pub room: usize,
    /// Where the last line takes more rows in another editor.
    pub above: usize,
    /// For the commands of the next line.
    pub commands: usize,
    /// Where another editor has more lines.
    pub fill: usize,
}

impl Gap {
    pub fn rows(self) -> usize {
        self.room + self.above + self.commands + self.fill
    }
}

/// The gaps of the left side, the right side, the result and the base.
pub(super) type Gaps = [BTreeMap<usize, Gap>; 4];

/// Lines of the left side, of the base and of the right side.
type Row = [Option<usize>; 3];

fn add(at: Spot, (lines, columns): (usize, usize)) -> Spot {
    if lines == 0 {
        Spot {
            column: at.column + columns,
            ..at
        }
    } else {
        Spot {
            line: at.line + lines,
            column: columns,
        }
    }
}

fn length(from: Spot, to: Spot) -> (usize, usize) {
    if from.line == to.line {
        (0, to.column.saturating_sub(from.column))
    } else {
        (to.line.saturating_sub(from.line), to.column)
    }
}

/// Text of the base that a side has too, and where the side has it.
fn equal(block: &Block, side: usize) -> Vec<(Range<Spot>, Spot)> {
    let start = |line| Spot { line, column: 0 };
    let marks = block.changes[side].iter().flat_map(|hunk| &hunk.marks);
    let last = Mark {
        old: start(block.base.end)..start(block.base.end),
        new: start(block.sides[side].end)..start(block.sides[side].end),
    };
    let mut at = (start(block.base.start), start(block.sides[side].start));
    let mut list = Vec::new();
    for mark in marks.chain([&last]) {
        if at.0 < mark.old.start {
            list.push((at.0..mark.old.start, at.1));
        }
        at = (mark.old.end, mark.new.end);
    }
    list
}

/// Lines inside a place that belong together, as in VS Code's `getAlignments`.
fn rows(block: &Block) -> Vec<Row> {
    let mut events = Vec::new();
    for side in SIDES {
        for (base, at) in equal(block, side) {
            events.push((base.start, side, Some(at)));
            events.push((base.end, side, None));
        }
    }
    events.sort_by_key(|event| event.0);
    let [left, right] = block.sides.clone();
    let full = |row: &Row| row.iter().all(Option::is_some);
    let meets = |a: &Row, b: &Row| a.iter().zip(b).any(|(a, b)| a.is_some() && a == b);
    let mut rows: Vec<Row> = vec![[left.start, block.base.start, right.start].map(Some)];
    let mut at: [Option<Spot>; 2] = [None; 2];
    let mut last: Option<Spot> = None;
    for (base, side, start) in events {
        if let Some(from) = last
            && at.iter().any(Option::is_some)
            && length(from, base) != (0, 0)
        {
            let len = length(from, base);
            let line = |spot: Option<Spot>| spot.map(|spot| spot.line + 1);
            let row = [line(at[0]), Some(from.line + 1), line(at[1])];
            let new = if full(&row) {
                let new = !rows.iter().any(|other| full(other) && meets(other, &row));
                if new {
                    rows.retain(|other| !meets(other, &row));
                }
                new
            } else {
                !rows.iter().any(|other| meets(other, &row))
            };
            if new {
                rows.push(row);
            } else if len > (1, 0) {
                rows.push(row.map(|line| line.map(|line| line + 1)));
            }
            at = at.map(|spot| spot.map(|spot| add(spot, len)));
        }
        at[side] = start;
        last = Some(base);
    }
    let end = [left.end, block.base.end, right.end].map(|line| Some(line + 1));
    rows.retain(|row| !meets(row, &end));
    rows.push(end);
    rows
}

/// Whether the editors show what happens at a place.
pub(super) fn shown(model: &Model, ix: usize, all: bool) -> bool {
    all || model.blocks[ix].conflicting() || !model.done(ix)
}

pub(super) fn gaps(
    model: &Model,
    rules: Rules,
    heights: &Heights,
    has_commands: impl Fn(usize) -> bool,
) -> Gaps {
    let mut gaps = Gaps::default();
    // Rows that every editor has more so far.
    let mut added = [0; 4];
    let mut moved = [0isize; 3];
    let mut found = model.found.iter().peekable();
    let place = |line: usize, by: isize| line.saturating_add_signed(by);
    let mut line_up = |rows: [Option<usize>; 4], gaps: &mut Gaps, wraps: bool| {
        let on = |ix: usize| Some(rows[ix].filter(|_| rules.joins(0, ix))?.saturating_sub(1));
        let top = |ix: usize| Some(heights.before(ix, on(ix)?) + added[ix]);
        let tops: [_; 4] = std::array::from_fn(top);
        let most = tops.into_iter().flatten().max();
        for ix in 0..4 {
            if let (Some(line), Some(top), Some(most)) = (on(ix), tops[ix], most)
                && most > top
            {
                let gap = gaps[ix].entry(line).or_default();
                let fill = if wraps { &mut gap.above } else { &mut gap.fill };
                *fill += most - top;
                added[ix] += most - top;
            }
        }
    };
    // Lines that no editor has changed can still wrap in different ways.
    let mut done = 0;
    // Changes of the result where neither side has one.
    let alone = |hunk: &Hunk, moved: [isize; 3]| {
        let end = hunk.old.end + 1;
        [
            Some(place(end, moved[0])),
            Some(place(end, moved[1])),
            Some(hunk.new.end + 1),
            Some(end),
        ]
    };
    let delta = |hunk: &Hunk| hunk.new.end as isize - hunk.old.end as isize;
    macro_rules! level {
        ($to:expr) => {
            for lines in heights.uneven(done..$to, moved, rules) {
                line_up(lines.map(|line| Some(line + 2)), &mut gaps, true);
            }
        };
    }
    for (ix, block) in model.blocks.iter().enumerate() {
        while let Some(hunk) = found.next_if(|hunk| hunk.old.end < block.base.start) {
            level!(hunk.old.start);
            done = hunk.old.end;
            moved[RESULT] = delta(hunk);
            line_up(alone(hunk, moved), &mut gaps, false);
        }
        let next = found.peek().map(|hunk| hunk.old.start);
        level!(next.map_or(block.base.start, |line| line.min(block.base.start)));
        done = block.base.end;
        if shown(model, ix, rules.all) {
            let mut commands = |editor: usize, line: usize| {
                gaps[editor].entry(line).or_default().commands = 1;
            };
            if rules.result || has_commands(ix) {
                commands(0, block.sides[0].start);
                commands(1, block.sides[1].start);
                if rules.base {
                    commands(BASE, block.base.start);
                }
            }
            commands(RESULT, model.result_range(ix).start);
        }
        while let Some(hunk) = found.next_if(|hunk| hunk.old.start <= block.base.end) {
            done = done.max(hunk.old.end);
            moved[RESULT] = delta(hunk);
        }
        let rows = rows(block);
        let count = rows.len();
        for (i, [left, base, right]) in rows.into_iter().enumerate() {
            if !rules.base && (left.is_none() || right.is_none()) {
                continue;
            }
            let result = (i + 1 == count).then(|| place(block.base.end + 1, moved[RESULT]));
            line_up([left, right, result, base], &mut gaps, false);
        }
        for side in SIDES {
            moved[side] = block.sides[side].end as isize - block.base.end as isize;
        }
    }
    for hunk in found {
        level!(hunk.old.start);
        done = hunk.old.end;
        moved[RESULT] = delta(hunk);
        line_up(alone(hunk, moved), &mut gaps, false);
    }
    level!(model.base.len());
    gaps
}

/// Which lines of a text belong to which of another one.
#[derive(Clone, Debug)]
pub(super) struct Map(Vec<(Range<usize>, Range<usize>)>);

impl Map {
    /// From one editor to another, through the base.
    pub fn new(model: &Model, from: usize, to: usize) -> Self {
        let hunks = |editor: usize| -> &[Hunk] {
            match editor {
                RESULT => &model.found,
                BASE => &[],
                side => &model.diffs[side],
            }
        };
        let groups = align([hunks(from), hunks(to)]).into_iter();
        Self(groups.map(|Group { sides: [a, b], .. }| (a, b)).collect())
    }

    /// The lines around a line in both texts.
    pub fn at(&self, line: usize) -> (Range<usize>, Range<usize>) {
        let one = |from: usize, to: usize| (from..from + 1, to..to + 1);
        let next = self.0.partition_point(|(from, _)| from.start <= line);
        let Some((from, to)) = next.checked_sub(1).map(|ix| &self.0[ix]) else {
            return one(line, line);
        };
        if from.contains(&line) {
            return (from.clone(), to.clone());
        }
        one(line, to.end + (line - from.end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        result: false,
        base: false,
        all: false,
    };

    fn model(base: &str, left: &str, right: &str) -> Model {
        Model::new(base.into(), [left.into(), right.into()])
    }

    /// The lines of an editor as they are on the screen. Long ones wrap.
    fn screen(text: &str, gaps: &BTreeMap<usize, Gap>) -> Vec<String> {
        let mut out = Vec::new();
        let gap = |line: usize, out: &mut Vec<String>| {
            let gap = gaps.get(&line).copied().unwrap_or_default();
            out.extend(vec!["=".to_owned(); gap.above]);
            out.extend(vec!["*".to_owned(); gap.commands]);
            out.extend(vec!["-".to_owned(); gap.fill]);
        };
        gap(0, &mut out);
        for (ix, line) in text.split('\n').enumerate() {
            out.push(line.to_owned());
            out.extend(vec!["~".to_owned(); height(line) - 1]);
            gap(ix + 1, &mut out);
        }
        out
    }

    fn height(line: &str) -> usize {
        line.len().div_ceil(10).max(1)
    }

    fn screens(model: &Model, rules: Rules) -> [Vec<String>; 4] {
        let texts = [
            &model.inputs[0],
            &model.inputs[1],
            &model.result,
            &model.base,
        ];
        let heights = texts.map(|text| text.raw().split('\n').map(height).collect::<Vec<_>>());
        let heights = Heights::new(heights.each_ref().map(|rows| Some(rows.as_slice())));
        let gaps = gaps(model, rules, &heights, |_| true);
        std::array::from_fn(|ix| screen(texts[ix].raw(), &gaps[ix]))
    }

    #[test]
    fn lines_that_wrap_stay_beside_each_other() {
        let model = model(
            "a\nlong words here\nb\nc\nd\n",
            "a\nlong words here\nB\nc\nd\n",
            "a\nlong words here\nmany more words\nc\nd\n",
        );
        let [left, right, ..] = screens(&model, RULES);
        let long = "long words here";
        assert_eq!(left, ["a", long, "~", "*", "B", "-", "c", "d", ""]);
        let more = "many more words";
        assert_eq!(right, ["a", long, "~", "*", more, "~", "c", "d", ""]);
    }

    #[test]
    fn unchanged_lines_can_wrap_in_one_editor_only() {
        let model = model("a\nb\nc\nd\ne\n", "a\nB\nc\nd\ne\n", "a\nX\nc\nd\ne\n");
        let rows: [Option<&[usize]>; 4] = [Some(&[1, 1, 1, 3, 1]), None, Some(&[2; 5]), None];
        let of = |rules| gaps(&model, rules, &Heights::new(rows), |_| true);
        let above = |gaps: &Gaps, editor: usize| -> Vec<_> {
            let gaps = gaps[editor].iter().filter(|(_, gap)| gap.above > 0);
            gaps.map(|(line, gap)| (*line, gap.above)).collect()
        };
        let own = of(RULES);
        assert_eq!(above(&own, 0), []);
        assert_eq!(above(&own, 1), [(4, 2)]);
        assert_eq!(above(&own, RESULT), []);
        let rules = Rules {
            result: true,
            ..RULES
        };
        let all = of(rules);
        assert_eq!(above(&all, 0), [(1, 1), (3, 1), (5, 1)]);
        assert_eq!(above(&all, 1), [(1, 1), (3, 1), (4, 2), (5, 1)]);
        assert_eq!(above(&all, RESULT), [(4, 1)]);
    }

    #[test]
    fn both_sides_have_the_same_lines_at_the_same_height() {
        let model = model("a\nb\nc\nd\n", "a\n1\n2\n3\nc\nd\n", "a\nx\nc\nD\nd\n");
        let [left, right, result, _] = screens(&model, RULES);
        assert_eq!(left, ["a", "*", "1", "2", "3", "c", "-", "d", ""]);
        // The last changed lines end at the same place of the base.
        assert_eq!(right, ["a", "*", "-", "-", "x", "c", "D", "d", ""]);
        // The result scrolls by itself.
        assert_eq!(result, ["a", "*", "b", "c", "D", "d", ""]);
        let rules = Rules {
            result: true,
            base: true,
            all: true,
        };
        let all = screens(&model, rules);
        for editor in &all {
            assert_eq!(editor.len(), all[0].len(), "{all:?}");
            let place = |text: &str| all[0].iter().position(|line| line == text);
            for text in ["a", "c", "d", "*"] {
                assert_eq!(editor.iter().position(|line| line == text), place(text));
            }
        }
    }

    #[test]
    fn a_result_changed_by_hand_stays_beside_the_sides() {
        let mut model = model("a\nb\nc\nd\ne\n", "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n");
        model.edited("A\nb\n1\n2\nc\nd\nE\n".into(), false);
        let rules = Rules {
            result: true,
            ..RULES
        };
        let [left, right, result, _] = screens(&model, rules);
        assert_eq!(left, ["A", "b", "-", "-", "c", "d", "e", ""]);
        assert_eq!(right, ["a", "b", "-", "-", "c", "d", "E", ""]);
        assert_eq!(result, ["A", "b", "1", "2", "c", "d", "E", ""]);
    }

    #[test]
    fn equal_lines_inside_a_conflict_are_next_to_each_other() {
        let model = model(
            "start\none\ntwo\nend\n",
            "start\n1\none\nTWO\nend\n",
            "start\none\ntwo two\nmore\nend\n",
        );
        let [left, right, ..] = screens(&model, RULES);
        assert_eq!(left.len(), right.len());
        let place = |list: &[String], text: &str| list.iter().position(|line| line == text);
        assert_eq!(place(&left, "one"), place(&right, "one"));
        assert_eq!(place(&left, "end"), place(&right, "end"));
    }

    #[test]
    fn lines_find_their_place_in_the_other_texts() {
        let mut model = model("a\nb\nc\nd\n", "a\n1\n2\nc\nd\n", "a\nx\nc\n");
        let map = |model: &Model, from, to| Map::new(model, from, to);
        assert_eq!(map(&model, 0, RESULT).at(0), (0..1, 0..1));
        assert_eq!(map(&model, 0, RESULT).at(2), (1..3, 1..2));
        assert_eq!(map(&model, 0, RESULT).at(3), (3..4, 2..3));
        assert_eq!(map(&model, RESULT, 0).at(2), (2..3, 3..4));
        assert_eq!(map(&model, 0, BASE).at(4).1, 3..4);
        assert_eq!(map(&model, BASE, 1).at(4).1, 3..4);
        model.edited("0\na\nb\nc\n".into(), false);
        assert_eq!(map(&model, BASE, RESULT).at(2).1, 3..4);
    }
}
