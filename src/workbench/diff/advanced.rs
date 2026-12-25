//! VS Code's advanced line comparison (`editor/common/diff/defaultLinesDiffComputer`):
//! lines are compared without surrounding whitespace, every changed range is
//! compared again by characters, and both results are tidied for people.
use std::{
    collections::HashMap,
    hash::Hash,
    ops::Range,
    time::{Duration, Instant},
};

pub(super) mod moves;

/// A line and a character column, both counted from zero.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(in crate::workbench) struct Spot {
    pub line: usize,
    pub column: usize,
}

/// Characters replaced by others. One of the ranges can be empty.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::workbench) struct Mark {
    pub old: Range<Spot>,
    pub new: Range<Spot>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::workbench) struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub marks: Vec<Mark>,
}

#[derive(Default)]
pub(super) struct Found {
    pub hunks: Vec<Hunk>,
    pub moves: Vec<moves::Move>,
    pub timed_out: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Clock(Option<Instant>);

impl Clock {
    /// Zero milliseconds is no limit.
    pub fn new(limit: u64) -> Self {
        Self((limit > 0).then(|| Instant::now() + Duration::from_millis(limit)))
    }

    pub fn valid(self) -> bool {
        self.0.is_none_or(|end| Instant::now() < end)
    }
}

// Signed, because a tidied range can start before the text until it is clipped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Part {
    start: isize,
    end: isize,
}

impl Part {
    fn new(start: isize, end: isize) -> Self {
        Self { start, end }
    }

    fn len(self) -> isize {
        self.end - self.start
    }

    fn is_empty(self) -> bool {
        self.start >= self.end
    }

    fn join(self, other: Self) -> Self {
        Self::new(self.start.min(other.start), self.end.max(other.end))
    }

    fn shift(self, by: isize) -> Self {
        Self::new(self.start + by, self.end + by)
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let part = Self::new(self.start.max(other.start), self.end.min(other.end));
        (part.start <= part.end).then_some(part)
    }

    fn intersects(self, other: Self) -> bool {
        self.start.max(other.start) < self.end.min(other.end)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Pair {
    a: Part,
    b: Part,
}

impl Pair {
    fn new(a: Part, b: Part) -> Self {
        Self { a, b }
    }

    fn between(start: (isize, isize), end: (isize, isize)) -> Self {
        Self::new(Part::new(start.0, end.0), Part::new(start.1, end.1))
    }

    fn starts(self) -> (isize, isize) {
        (self.a.start, self.b.start)
    }

    fn ends(self) -> (isize, isize) {
        (self.a.end, self.b.end)
    }

    fn swap(self) -> Self {
        Self::new(self.b, self.a)
    }

    fn join(self, other: Self) -> Self {
        Self::new(self.a.join(other.a), self.b.join(other.b))
    }

    fn shift(self, by: isize) -> Self {
        Self::new(self.a.shift(by), self.b.shift(by))
    }

    fn intersect(self, other: Self) -> Option<Self> {
        Some(Self::new(
            self.a.intersect(other.a)?,
            self.b.intersect(other.b)?,
        ))
    }

    fn one_sided(self) -> bool {
        self.a.is_empty() || self.b.is_empty()
    }
}

/// The equal parts between changes.
fn invert(pairs: &[Pair], len: isize) -> Vec<Pair> {
    let mut at = (0, 0);
    let mut equal = Vec::with_capacity(pairs.len() + 1);
    for pair in pairs {
        equal.push(Pair::between(at, pair.starts()));
        at = pair.ends();
    }
    equal.push(Pair::between(at, (len, at.1 - at.0 + len)));
    equal
}

trait Sequence {
    fn len(&self) -> usize;
    fn at(&self, i: usize) -> u32;
    /// How well a change can begin or end before this element.
    fn score(&self, i: usize) -> i32;
    /// Lines with different indentation match, but do not trade places.
    fn same(&self, i: usize, j: usize) -> bool;
}

struct Lines<'a> {
    hashes: &'a [u32],
    text: &'a [&'a str],
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn indentation(line: &str) -> i32 {
    line.bytes()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .count() as i32
}

impl Sequence for Lines<'_> {
    fn len(&self) -> usize {
        self.hashes.len()
    }

    fn at(&self, i: usize) -> u32 {
        self.hashes[i]
    }

    fn score(&self, i: usize) -> i32 {
        let before = i.checked_sub(1).map_or(0, |i| indentation(self.text[i]));
        let after = self.text.get(i).map_or(0, |line| indentation(line));
        1000 - before - after
    }

    fn same(&self, i: usize, j: usize) -> bool {
        self.text[i] == self.text[j]
    }
}

/// The characters of some lines, joined by line feeds.
struct Slice {
    chars: Vec<char>,
    line: usize,
    // Where a line begins in `chars`, its first column and its left out indentation.
    starts: Vec<(usize, usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Lower,
    Upper,
    Number,
    End,
    Other,
    Separator,
    Space,
    Break,
}

impl Category {
    fn of(c: Option<&char>) -> Self {
        match c {
            None => Self::End,
            Some('\n') => Self::Break,
            Some(' ' | '\t') => Self::Space,
            Some('a'..='z') => Self::Lower,
            Some('A'..='Z') => Self::Upper,
            Some('0'..='9') => Self::Number,
            Some(',' | ';') => Self::Separator,
            Some(_) => Self::Other,
        }
    }

    fn score(self) -> i32 {
        match self {
            Self::Lower | Self::Upper | Self::Number => 0,
            Self::End | Self::Break => 10,
            Self::Other => 2,
            Self::Separator => 30,
            Self::Space => 3,
        }
    }
}

impl Slice {
    fn new(lines: &[&str], range: &Range<Spot>, whitespace: bool) -> Self {
        let mut slice = Self {
            chars: Vec::new(),
            line: range.start.line,
            starts: Vec::new(),
        };
        let lines = lines.iter().enumerate().take(range.end.line + 1);
        for (number, line) in lines.skip(range.start.line) {
            let first = if number == range.start.line {
                range.start.column
            } else {
                0
            };
            let mut line = &line[line
                .char_indices()
                .nth(first)
                .map_or(line.len(), |(at, _)| at)..];
            let mut trimmed = 0;
            if !whitespace {
                let rest = line.trim_start();
                trimmed = line[..line.len() - rest.len()].chars().count();
                line = rest.trim_end();
            }
            slice.starts.push((slice.chars.len(), first, trimmed));
            if number == range.end.line {
                let len = range.end.column.saturating_sub(first + trimmed);
                slice.chars.extend(line.chars().take(len));
            } else {
                slice.chars.extend(line.chars());
                slice.chars.push('\n');
            }
        }
        slice
    }

    fn text(&self, part: Part) -> String {
        self.chars[part.start as usize..part.end as usize]
            .iter()
            .collect()
    }

    fn spot(&self, at: isize, left: bool) -> Spot {
        let at = at as usize;
        let i = self.starts.partition_point(|start| start.0 <= at) - 1;
        let (start, first, trimmed) = self.starts[i];
        let column = at - start;
        Spot {
            line: self.line + i,
            column: first + column + if column == 0 && left { 0 } else { trimmed },
        }
    }

    fn range(&self, part: Part) -> Range<Spot> {
        let start = self.spot(part.start, false);
        let end = self.spot(part.end, true);
        start.min(end)..end
    }

    fn word(&self, at: isize) -> Option<Part> {
        let at = usize::try_from(at).ok()?;
        let word = |c: &char| c.is_ascii_alphanumeric();
        self.chars.get(at).filter(|c| word(c))?;
        let before = self.chars[..at].iter().rev().take_while(|c| word(c));
        let after = self.chars[at..].iter().take_while(|c| word(c));
        Some(Part::new(
            (at - before.count()) as isize,
            (at + after.count()) as isize,
        ))
    }

    fn lines_in(&self, part: Part) -> usize {
        self.spot(part.end, false).line - self.spot(part.start, false).line
    }

    fn full_lines(&self, part: Part) -> Part {
        let before = self
            .starts
            .partition_point(|start| start.0 as isize <= part.start);
        let after = self
            .starts
            .partition_point(|start| (start.0 as isize) < part.end);
        Part::new(
            before.checked_sub(1).map_or(0, |i| self.starts[i].0) as isize,
            self.starts.get(after).map_or(self.chars.len(), |s| s.0) as isize,
        )
    }
}

impl Sequence for Slice {
    fn len(&self) -> usize {
        self.chars.len()
    }

    fn at(&self, i: usize) -> u32 {
        self.chars[i].into()
    }

    fn score(&self, i: usize) -> i32 {
        let before = Category::of(i.checked_sub(1).and_then(|i| self.chars.get(i)));
        let after = Category::of(self.chars.get(i));
        if before == Category::Break {
            // Put a line feed before the change, not into it.
            return 150;
        }
        let mut score = before.score() + after.score();
        if before != after {
            score += 10;
            if before == Category::Lower && after == Category::Upper {
                score += 1;
            }
        }
        score
    }

    fn same(&self, i: usize, j: usize) -> bool {
        self.chars[i] == self.chars[j]
    }
}

fn whole(a: &impl Sequence, b: &impl Sequence) -> Vec<Pair> {
    vec![Pair::between((0, 0), (a.len() as isize, b.len() as isize))]
}

/// The best path through all pairs, for short texts. Runs of equal elements
/// count more than single ones. False means that the time was over.
fn exact(
    a: &impl Sequence,
    b: &impl Sequence,
    clock: Clock,
    weight: impl Fn(usize, usize) -> f64,
) -> (Vec<Pair>, bool) {
    let (rows, columns) = (a.len(), b.len());
    if rows == 0 || columns == 0 {
        return (whole(a, b), true);
    }
    #[derive(Clone, Copy, Default)]
    struct Cell {
        score: f64,
        run: u32,
        step: u8,
    }
    const UP: u8 = 1;
    const LEFT: u8 = 2;
    const BOTH: u8 = 3;
    let mut table = vec![Cell::default(); rows * columns];
    for i in 0..rows {
        if !clock.valid() {
            return (whole(a, b), false);
        }
        for j in 0..columns {
            let up = i
                .checked_sub(1)
                .map_or(0., |i| table[i * columns + j].score);
            let left = j
                .checked_sub(1)
                .map_or(0., |j| table[i * columns + j].score);
            let last = if i > 0 && j > 0 {
                table[(i - 1) * columns + j - 1]
            } else {
                Cell::default()
            };
            let both = if a.at(i) == b.at(j) {
                let run = if last.step == BOTH { last.run } else { 0 };
                last.score + f64::from(run) + weight(i, j)
            } else {
                -1.
            };
            let score = up.max(left).max(both);
            table[i * columns + j] = if score == both {
                Cell {
                    score,
                    run: last.run + 1,
                    step: BOTH,
                }
            } else {
                Cell {
                    score,
                    run: 0,
                    step: if score == up { UP } else { LEFT },
                }
            };
        }
    }
    let mut pairs = Vec::new();
    let mut end = (rows as isize, columns as isize);
    let mut report = |i: isize, j: isize| {
        if (i + 1, j + 1) != end {
            pairs.push(Pair::between((i + 1, j + 1), end));
        }
        end = (i, j);
    };
    let (mut i, mut j) = (rows as isize - 1, columns as isize - 1);
    while i >= 0 && j >= 0 {
        match table[i as usize * columns + j as usize].step {
            BOTH => {
                report(i, j);
                i -= 1;
                j -= 1;
            }
            UP => i -= 1,
            _ => j -= 1,
        }
    }
    report(-1, -1);
    pairs.reverse();
    (pairs, true)
}

/// Values for diagonals, which also have negative numbers.
struct Diagonals<T>([Vec<T>; 2]);

impl<T: Copy + Default> Diagonals<T> {
    fn slot(k: isize) -> (usize, usize) {
        if k < 0 {
            (1, (-k - 1) as usize)
        } else {
            (0, k as usize)
        }
    }

    fn get(&self, k: isize) -> T {
        let (side, i) = Self::slot(k);
        self.0[side].get(i).copied().unwrap_or_default()
    }

    fn set(&mut self, k: isize, value: T) {
        let (side, i) = Self::slot(k);
        let values = &mut self.0[side];
        if i >= values.len() {
            values.resize(i + 1, T::default());
        }
        values[i] = value;
    }
}

/// Myers' greedy search. False means that the time was over.
fn greedy(a: &impl Sequence, b: &impl Sequence, clock: Clock) -> (Vec<Pair>, bool) {
    let (width, height) = (a.len() as isize, b.len() as isize);
    if width == 0 || height == 0 {
        return (whole(a, b), true);
    }
    let follow = |mut x: isize, mut y: isize| {
        while x < width && y < height && a.at(x as usize) == b.at(y as usize) {
            x += 1;
            y += 1;
        }
        x
    };
    // Equal runs: the run before (one more than its index), x, y and length.
    let mut runs: Vec<(usize, isize, isize, isize)> = Vec::new();
    let mut reach = Diagonals([vec![], vec![]]);
    let mut paths = Diagonals([vec![], vec![]]);
    let first = follow(0, 0);
    reach.set(0, first);
    if first > 0 {
        runs.push((0, 0, 0, first));
        paths.set(0, 1);
    }
    let mut d = 0;
    let mut path = 'search: loop {
        if first == width && first == height {
            break paths.get(0);
        }
        d += 1;
        if !clock.valid() {
            return (whole(a, b), false);
        }
        let low = -d.min(height + d % 2);
        let high = d.min(width + d % 2);
        for k in (low..=high).step_by(2) {
            let top = if k == high { -1 } else { reach.get(k + 1) };
            let left = if k == low { -1 } else { reach.get(k - 1) + 1 };
            let x = top.max(left).min(width);
            let y = x - k;
            if x > width || y > height {
                continue;
            }
            let end = follow(x, y);
            reach.set(k, end);
            let mut path = paths.get(if x == top { k + 1 } else { k - 1 });
            if end != x {
                runs.push((path, x, y, end - x));
                path = runs.len();
            }
            paths.set(k, path);
            if end == width && end - k == height {
                break 'search path;
            }
        }
    };
    let mut pairs = Vec::new();
    let mut end = (width, height);
    loop {
        let run = path.checked_sub(1).map(|i| runs[i]);
        let at = run.map_or((0, 0), |(_, x, y, len)| (x + len, y + len));
        if at != end {
            pairs.push(Pair::between(at, end));
        }
        let Some((before, x, y, _)) = run else { break };
        end = (x, y);
        path = before;
    }
    pairs.reverse();
    (pairs, true)
}

fn tidy(a: &impl Sequence, b: &impl Sequence, pairs: Vec<Pair>) -> Vec<Pair> {
    let mut pairs = join_by_shifting(a, b, pairs);
    pairs = join_by_shifting(a, b, pairs);
    for i in 0..pairs.len() {
        let before = i.checked_sub(1).map(|i| pairs[i].ends());
        let after = pairs.get(i + 1).map(|pair| pair.starts());
        let start = before.map_or((0, 0), |(a, b)| (a + 1, b + 1));
        let end = after.map_or((a.len() as isize, b.len() as isize), |(a, b)| {
            (a - 1, b - 1)
        });
        let room = Pair::between(start, end);
        let pair = pairs[i];
        if pair.a.is_empty() {
            pairs[i] = shift_to_boundary(pair, a, b, room);
        } else if pair.b.is_empty() {
            pairs[i] = shift_to_boundary(pair.swap(), b, a, room.swap()).swap();
        }
    }
    pairs
}

// "{ Baz, Bar }" to "{ Baz, Bar, Foo }" is one addition, not one of "," and one of "Foo ".
fn join_by_shifting(a: &impl Sequence, b: &impl Sequence, pairs: Vec<Pair>) -> Vec<Pair> {
    let mut left: Vec<Pair> = Vec::with_capacity(pairs.len());
    for mut pair in pairs {
        if let Some(last) = left.last_mut()
            && pair.one_sided()
        {
            let gap = pair.a.start - last.a.end;
            let equal = |part: Part, by: isize, s: &dyn Fn(usize) -> u32| {
                s((part.start - by) as usize) == s((part.end - by) as usize)
            };
            let by = (1..=gap)
                .take_while(|&by| {
                    equal(pair.a, by, &|i| a.at(i)) && equal(pair.b, by, &|i| b.at(i))
                })
                .count() as isize;
            if by == gap {
                last.a.end = pair.a.end - gap;
                last.b.end = pair.b.end - gap;
                continue;
            }
            pair = pair.shift(-by);
        }
        left.push(pair);
    }
    let mut right = Vec::with_capacity(left.len());
    for i in 0..left.len() {
        let mut pair = left[i];
        if let Some(next) = left.get_mut(i + 1)
            && pair.one_sided()
        {
            let gap = next.a.start - pair.a.end;
            let by = (0..gap)
                .take_while(|&by| {
                    let at = |i: isize| (i + by) as usize;
                    a.same(at(pair.a.start), at(pair.a.end))
                        && b.same(at(pair.b.start), at(pair.b.end))
                })
                .count() as isize;
            if by == gap {
                next.a.start = pair.a.start + gap;
                next.b.start = pair.b.start + gap;
                continue;
            }
            pair = pair.shift(by);
        }
        right.push(pair);
    }
    right
}

fn shift_to_boundary(pair: Pair, a: &impl Sequence, b: &impl Sequence, room: Pair) -> Pair {
    const LIMIT: isize = 100;
    let same = |by: isize| b.same((pair.b.start + by) as usize, (pair.b.end + by) as usize);
    let mut before = 1;
    while pair.a.start - before >= room.a.start
        && pair.b.start - before >= room.b.start
        && same(-before)
        && before < LIMIT
    {
        before += 1;
    }
    before -= 1;
    let mut after = 0;
    while pair.a.start + after < room.a.end
        && pair.b.end + after < room.b.end
        && same(after)
        && after < LIMIT
    {
        after += 1;
    }
    let mut best = (0, -1);
    if before > 0 || after > 0 {
        for by in -before..=after {
            let score = a.score((pair.a.start + by) as usize)
                + b.score((pair.b.start + by) as usize)
                + b.score((pair.b.end + by) as usize);
            if score > best.1 {
                best = (by, score);
            }
        }
    }
    pair.shift(best.0)
}

// Repeat while something was joined, because a longer change can join more.
fn join_while(pairs: Vec<Pair>, join: impl Fn(Pair, Pair) -> bool) -> Vec<Pair> {
    let mut pairs = pairs;
    for _ in 0..=10 {
        let count = pairs.len();
        let mut joined: Vec<Pair> = Vec::with_capacity(count);
        for pair in pairs {
            match joined.last_mut() {
                Some(last) if join(*last, pair) => *last = last.join(pair),
                _ => joined.push(pair),
            }
        }
        pairs = joined;
        if pairs.len() == count {
            break;
        }
    }
    pairs
}

fn join_over_short_lines(text: &[&str], pairs: Vec<Pair>) -> Vec<Pair> {
    let long = |pair: Pair| pair.a.len() + pair.b.len() > 5;
    join_while(pairs, |last, pair| {
        (long(last) || long(pair))
            && text[last.a.end as usize..pair.a.start as usize]
                .iter()
                .flat_map(|line| line.chars())
                .filter(|c| !c.is_whitespace())
                .nth(4)
                .is_none()
    })
}

fn extend_to_words(a: &Slice, b: &Slice, pairs: Vec<Pair>) -> Vec<Pair> {
    let equal = invert(&pairs, a.len() as isize);
    let mut queue = equal.into_iter().collect::<std::collections::VecDeque<_>>();
    let mut words = Vec::new();
    let mut last = (0, 0);
    while let Some(part) = queue.pop_front() {
        if part.a.is_empty() {
            continue;
        }
        let end = part.ends();
        for at in [part.starts(), (end.0 - 1, end.1 - 1)] {
            if at.0 < last.0 || at.1 < last.1 {
                continue;
            }
            let (Some(x), Some(y)) = (a.word(at.0), b.word(at.1)) else {
                continue;
            };
            let mut word = Pair::new(x, y);
            let mut equal = word
                .intersect(part)
                .map_or(0, |part| part.a.len() + part.b.len());
            while let Some(&next) = queue.front() {
                if !next.a.intersects(word.a) && !next.b.intersects(word.b) {
                    break;
                }
                let (Some(x), Some(y)) = (a.word(next.a.start), b.word(next.b.start)) else {
                    break;
                };
                let more = Pair::new(x, y);
                equal += more
                    .intersect(next)
                    .map_or(0, |part| part.a.len() + part.b.len());
                word = word.join(more);
                if word.a.end < next.a.end {
                    break;
                }
                queue.pop_front();
            }
            if (equal as f64) < (word.a.len() + word.b.len()) as f64 * 2. / 3. {
                words.push(word);
            }
            last = word.ends();
        }
    }
    let (mut pairs, mut words) = (pairs.into_iter().peekable(), words.into_iter().peekable());
    let mut merged: Vec<Pair> = Vec::new();
    loop {
        let next = match (pairs.peek(), words.peek()) {
            (Some(pair), Some(word)) if pair.a.start < word.a.start => pairs.next(),
            (_, Some(_)) => words.next(),
            _ => pairs.next(),
        };
        let Some(next) = next else { return merged };
        match merged.last_mut() {
            Some(last) if last.a.end >= next.a.start => *last = last.join(next),
            _ => merged.push(next),
        }
    }
}

fn join_over_short_text(pairs: Vec<Pair>) -> Vec<Pair> {
    let mut joined: Vec<Pair> = Vec::with_capacity(pairs.len());
    for pair in pairs {
        match joined.last_mut() {
            Some(last) if pair.a.start - last.a.end <= 2 || pair.b.start - last.b.end <= 2 => {
                *last = last.join(pair);
            }
            _ => joined.push(pair),
        }
    }
    joined
}

fn join_long_changes(a: &Slice, b: &Slice, pairs: Vec<Pair>) -> Vec<Pair> {
    const MOST: f64 = 2. * 40. + 50.;
    let size = |pair: Pair| {
        let one = |s: &Slice, part: Part| {
            ((s.lines_in(part) * 40) as f64 + part.len() as f64)
                .min(MOST)
                .powf(1.5)
        };
        (one(a, pair.a) + one(b, pair.b)).powf(1.5)
    };
    let pairs = join_while(pairs, |last, pair| {
        let gap = Part::new(last.a.end, pair.a.start);
        if a.lines_in(gap) > 5 || gap.len() > 500 {
            return false;
        }
        let text = a.text(gap);
        let text = text.trim();
        text.chars().count() <= 20
            && !text.contains('\n')
            && size(last) + size(pair) > MOST.powf(1.5).powf(1.5) * 1.3
    });
    // A long change also takes the few characters left on its first and last line.
    let mut result: Vec<Pair> = Vec::with_capacity(pairs.len());
    for (i, &pair) in pairs.iter().enumerate() {
        let taken = |part: Part| {
            let few = !part.is_empty()
                && a.text(part).trim().chars().count() <= 3
                && pair.a.len() + pair.b.len() > 100;
            if few { part.len() } else { 0 }
        };
        let full = a.full_lines(pair.a);
        let head = taken(Part::new(full.start, pair.a.start));
        let tail = taken(Part::new(pair.a.end, full.end));
        let room = Pair::between(
            i.checked_sub(1).map_or((0, 0), |i| pairs[i].ends()),
            pairs
                .get(i + 1)
                .map_or((isize::MAX, isize::MAX), |pair| pair.starts()),
        );
        let wide = Pair::between(
            (pair.a.start - head, pair.b.start - head),
            (pair.a.end + tail, pair.b.end + tail),
        );
        let pair = wide.intersect(room).unwrap_or(pair);
        match result.last_mut() {
            Some(last) if last.ends() == pair.starts() => *last = last.join(pair),
            _ => result.push(pair),
        }
    }
    result
}

fn end_of(lines: &[&str], line: usize) -> Spot {
    Spot {
        line,
        column: lines[line].chars().count(),
    }
}

// Whole lines include the line feed after them, or before them at the end of a text.
fn spots(old: &[&str], new: &[&str], a: &Range<usize>, b: &Range<usize>) -> Mark {
    let start = |line| Spot { line, column: 0 };
    if a.end < old.len() && b.end < new.len() {
        return Mark {
            old: start(a.start)..start(a.end),
            new: start(b.start)..start(b.end),
        };
    }
    let one = |lines: &[&str], range: &Range<usize>, whole: bool| {
        let first = if whole || range.start == 0 {
            start(range.start)
        } else {
            end_of(lines, range.start - 1)
        };
        first..range.end.checked_sub(1).map_or(first, |i| end_of(lines, i))
    };
    let whole = !a.is_empty() && !b.is_empty();
    Mark {
        old: one(old, a, whole),
        new: one(new, b, whole),
    }
}

struct Search<'a> {
    old: &'a [&'a str],
    new: &'a [&'a str],
    whitespace: bool,
    clock: Clock,
    timed_out: bool,
}

impl Search<'_> {
    fn refine(&mut self, a: Range<usize>, b: Range<usize>) -> Vec<Mark> {
        let lines = spots(self.old, self.new, &a, &b);
        let a = Slice::new(self.old, &lines.old, self.whitespace);
        let b = Slice::new(self.new, &lines.new, self.whitespace);
        let (pairs, complete) = if a.len() + b.len() < 500 {
            exact(&a, &b, self.clock, |_, _| 1.)
        } else {
            greedy(&a, &b, self.clock)
        };
        self.timed_out |= !complete;
        let mut pairs = tidy(&a, &b, pairs);
        pairs = extend_to_words(&a, &b, pairs);
        pairs = join_over_short_text(pairs);
        pairs = join_long_changes(&a, &b, pairs);
        pairs
            .into_iter()
            .map(|pair| Mark {
                old: a.range(pair.a),
                new: b.range(pair.b),
            })
            .collect()
    }

    fn hunk(&self, mark: Mark) -> Hunk {
        let full = |lines: &[&str], spot: Spot| spot.column >= end_of(lines, spot.line).column;
        let (old, new) = (&mark.old, &mark.new);
        // A range that ends before the first character leaves that line alone, and
        // one that starts after the last character the line it starts in.
        let end = usize::from(old.end.column != 0 || new.end.column != 0);
        let start = usize::from(
            full(self.new, new.start)
                && full(self.old, old.start)
                && old.start.line < old.end.line + end
                && new.start.line < new.end.line + end,
        );
        Hunk {
            old: old.start.line + start..old.end.line + end,
            new: new.start.line + start..new.end.line + end,
            marks: vec![mark],
        }
    }

    fn hunks(&self, marks: Vec<Mark>) -> Vec<Hunk> {
        let touch = |a: &Range<usize>, b: &Range<usize>| a.start <= b.end && b.start <= a.end;
        let mut hunks: Vec<Hunk> = Vec::new();
        // Compare with the last mark alone, as a hunk so far can be longer.
        let mut last: Option<(Range<usize>, Range<usize>)> = None;
        for mark in marks {
            let hunk = self.hunk(mark);
            let joins = last
                .as_ref()
                .is_some_and(|(old, new)| touch(old, &hunk.old) || touch(new, &hunk.new));
            last = Some((hunk.old.clone(), hunk.new.clone()));
            match hunks.last_mut() {
                Some(before) if joins => {
                    before.old.start = before.old.start.min(hunk.old.start);
                    before.old.end = before.old.end.max(hunk.old.end);
                    before.new.start = before.new.start.min(hunk.new.start);
                    before.new.end = before.new.end.max(hunk.new.end);
                    before.marks.extend(hunk.marks);
                }
                _ => hunks.push(hunk),
            }
        }
        hunks
    }
}

fn hashes<'a, K: Hash + Eq>(
    known: &mut HashMap<K, u32>,
    lines: &[&'a str],
    key: impl Fn(&'a str) -> K,
) -> Vec<u32> {
    lines
        .iter()
        .map(|line| {
            let next = known.len() as u32;
            *known.entry(key(line)).or_insert(next)
        })
        .collect()
}

/// Both texts have at least one line, as an empty text is one empty line.
pub(super) fn compare(
    old: &[&str],
    new: &[&str],
    ignore_trim_whitespace: bool,
    limit: u64,
    show_moves: bool,
) -> Found {
    if old.len() <= 1 && old == new {
        return Found::default();
    }
    if old == [""] || new == [""] {
        let all = |lines: &[&str]| Spot { line: 0, column: 0 }..end_of(lines, lines.len() - 1);
        return Found {
            hunks: vec![Hunk {
                old: 0..old.len(),
                new: 0..new.len(),
                marks: vec![Mark {
                    old: all(old),
                    new: all(new),
                }],
            }],
            ..Default::default()
        };
    }
    let mut known = HashMap::new();
    let left = hashes(&mut known, old, str::trim);
    let right = hashes(&mut known, new, str::trim);
    let mut search = Search {
        old,
        new,
        whitespace: !ignore_trim_whitespace,
        clock: Clock::new(limit),
        timed_out: false,
    };
    let a = Lines {
        hashes: &left,
        text: old,
    };
    let b = Lines {
        hashes: &right,
        text: new,
    };
    let (pairs, complete) = if a.len() + b.len() < 1700 {
        exact(&a, &b, search.clock, |i, j| {
            if old[i] != new[j] {
                0.99
            } else if new[j].is_empty() {
                0.1
            } else {
                1. + ((1 + new[j].encode_utf16().count()) as f64).ln()
            }
        })
    } else {
        greedy(&a, &b, search.clock)
    };
    search.timed_out = !complete;
    let pairs = join_over_short_lines(old, tidy(&a, &b, pairs));
    let mut marks = Vec::new();
    let mut at = (0, 0);
    let end = (old.len() as isize, new.len() as isize);
    for pair in pairs.into_iter().map(Some).chain([None]) {
        let start = pair.map_or(end, Pair::starts);
        if search.whitespace {
            for (i, j) in (at.0..start.0).zip(at.1..start.1) {
                let (i, j) = (i as usize, j as usize);
                if old[i] != new[j] {
                    marks.extend(search.refine(i..i + 1, j..j + 1));
                }
            }
        }
        if let Some(pair) = pair {
            let range = |part: Part| part.start as usize..part.end as usize;
            marks.extend(search.refine(range(pair.a), range(pair.b)));
            at = pair.ends();
        }
    }
    let hunks = search.hunks(marks);
    let moves = if show_moves {
        moves::find(&mut search, &hunks, &left, &right)
    } else {
        Vec::new()
    };
    Found {
        hunks,
        moves,
        timed_out: search.timed_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(old: &str, new: &str, trim: bool) -> Found {
        let lines = |text: &'static str| text.split('\n').collect::<Vec<_>>();
        let leak = |text: &str| -> &'static str { text.to_owned().leak() };
        compare(&lines(leak(old)), &lines(leak(new)), trim, 0, true)
    }

    fn text(source: &str, range: &Range<Spot>) -> String {
        let lines = source.split('\n').collect::<Vec<_>>();
        Slice::new(&lines, range, true).chars.iter().collect()
    }

    #[test]
    fn words_and_not_letters_are_marked() {
        let (old, new) = ("let first = 1;", "let last = 1;");
        let result = found(old, new, true);
        assert_eq!(result.hunks.len(), 1);
        let marks = &result.hunks[0].marks;
        assert_eq!(marks.len(), 1);
        assert_eq!(text(old, &marks[0].old), "first");
        assert_eq!(text(new, &marks[0].new), "last");
        // One addition with its separator, not a comma and a word.
        let (old, new) = (
            "import { Baz, Bar } from \"foo\";",
            "import { Baz, Bar, Foo } from \"foo\";",
        );
        let result = found(old, new, true);
        assert_eq!(result.hunks[0].marks.len(), 1);
        assert_eq!(text(new, &result.hunks[0].marks[0].new), ", Foo");
    }

    #[test]
    fn an_added_function_is_one_change_up_to_its_own_brace() {
        let one = "fn a() {\n    x();\n}\n";
        let two = "fn b() {\n    y();\n}\n";
        let three = "fn c() {\n    z();\n}\n";
        let result = found(
            &format!("{one}\n{three}"),
            &format!("{one}\n{two}\n{three}"),
            true,
        );
        assert_eq!(result.hunks.len(), 1);
        assert_eq!(
            (result.hunks[0].old.clone(), result.hunks[0].new.clone()),
            (3..3, 3..7)
        );
    }

    #[test]
    fn whitespace_counts_only_when_asked_for() {
        let (old, new) = ("a\n  b\nc", "a\n\tb  \nc");
        assert!(found(old, new, true).hunks.is_empty());
        let all = found(old, new, false);
        assert_eq!(all.hunks.len(), 1);
        assert_eq!(
            (all.hunks[0].old.clone(), all.hunks[0].new.clone()),
            (1..2, 1..2)
        );
        // An empty line more is a change either way.
        assert_eq!(found("a\nb", "a\n  \nb", true).hunks[0].new, 1..2);
    }

    #[test]
    fn long_texts_use_the_other_search_and_stop_in_time() {
        let lines = |step: usize| {
            (0..3000)
                .map(|i| {
                    if i % step == 0 {
                        format!("changed {i} {step}")
                    } else {
                        format!("line {i}")
                    }
                })
                .collect::<Vec<_>>()
        };
        let (old, new) = (lines(3001), lines(500));
        let old = old.iter().map(String::as_str).collect::<Vec<_>>();
        let new = new.iter().map(String::as_str).collect::<Vec<_>>();
        let result = compare(&old, &new, true, 0, false);
        assert!(!result.timed_out);
        assert_eq!(result.hunks.len(), 6);
        assert!(
            result
                .hunks
                .iter()
                .all(|h| h.old == h.new && h.old.len() == 1)
        );
        let mut search = Search {
            old: &old,
            new: &new,
            whitespace: true,
            clock: Clock(Some(Instant::now())),
            timed_out: false,
        };
        let marks = search.refine(0..3000, 0..3000);
        assert!(search.timed_out);
        assert_eq!(marks.len(), 1);
    }

    #[test]
    fn a_moved_function_is_found_and_an_edited_one_says_so() {
        let block = "fn moved() {\n    first_call();\n    second_call();\n}\n";
        let rest = (0..12)
            .map(|i| format!("statement number {i};\n"))
            .collect::<String>();
        let result = found(&format!("{block}{rest}"), &format!("{rest}{block}"), true);
        assert_eq!(result.moves.len(), 1);
        assert_eq!(result.moves[0].old, 0..4);
        assert_eq!(result.moves[0].new, 12..16);
        assert!(result.moves[0].changes.is_empty());
        let edited = block.replace("second_call", "other_call");
        let result = found(&format!("{block}{rest}"), &format!("{rest}{edited}"), true);
        assert_eq!(result.moves.len(), 1);
        let changes = &result.moves[0].changes;
        assert_eq!(changes.len(), 1);
        assert_eq!((&changes[0].old, &changes[0].new), (&(2..3), &(14..15)));
        assert!(found("a\nb", "b\na", true).moves.is_empty());
    }
}
