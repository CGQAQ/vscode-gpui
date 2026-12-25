//! The fewest changes between two sequences, moved to places that people
//! expect (`base/common/diff/diff.ts` in VS Code).
use super::Clock;
use std::ops::Range;

/// Steps of the search that are kept to walk back. Longer ways are split.
const STEPS: isize = 1447;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    old: isize,
    removed: isize,
    new: isize,
    added: isize,
}

impl Change {
    fn between(old: [isize; 2], new: [isize; 2]) -> Self {
        Self {
            old: old[0],
            removed: old[1] - old[0],
            new: new[0],
            added: new[1] - new[0],
        }
    }

    fn ends(self) -> (isize, isize) {
        (self.old + self.removed, self.new + self.added)
    }

    pub fn ranges(self) -> (Range<usize>, Range<usize>) {
        let (old, new) = self.ends();
        (
            self.old as usize..old as usize,
            self.new as usize..new as usize,
        )
    }

    /// One change instead of two that touch.
    fn join(self, next: Self) -> Option<Self> {
        let (ends, to) = (self.ends(), next.ends());
        let touch = (ends.0 >= next.old, ends.1 >= next.new);
        (touch.0 || touch.1).then(|| Self {
            removed: if touch.0 {
                to.0 - self.old
            } else {
                self.removed
            },
            added: if touch.1 { to.1 - self.new } else { self.added },
            ..self
        })
    }
}

/// Lines or characters. Equal ones have the same number.
pub(super) struct Side<'a> {
    pub ids: &'a [u32],
    /// The words of lines, and the same with the whitespace around them.
    pub lines: Option<(&'a [&'a str], &'a [&'a str])>,
}

impl Side<'_> {
    fn is(&self, a: isize, b: isize) -> bool {
        self.ids[a as usize] == self.ids[b as usize]
    }

    fn is_edge(&self, at: isize) -> bool {
        at <= 0
            || at >= self.ids.len() as isize - 1
            || self
                .lines
                .is_some_and(|(words, _)| words[at as usize].trim().is_empty())
    }

    /// Whether a changed part starts or ends at an empty line.
    fn is_part(&self, start: isize, length: isize) -> bool {
        let end = start + length;
        self.is_edge(start)
            || self.is_edge(start - 1)
            || length > 0 && (self.is_edge(end - 1) || self.is_edge(end))
    }
}

/// How far each diagonal got after some steps.
struct Front {
    base: isize,
    offset: isize,
    from: isize,
    to: isize,
    points: Vec<isize>,
}

impl Front {
    fn new(base: isize, offset: isize, size: isize, start: isize) -> Self {
        let mut points = vec![0; size as usize];
        points[base as usize] = start;
        Self {
            base,
            offset,
            from: 0,
            to: 0,
            points,
        }
    }

    /// The diagonals that a step can reach.
    fn widen(&mut self, step: isize) {
        let size = self.points.len() as isize;
        let odd = |a: isize| (step - a).rem_euclid(2);
        self.from = self.base - step;
        if self.from < 0 {
            self.from = odd(self.base);
        }
        self.to = self.base + step;
        if self.to >= size {
            self.to = size - 1 - odd(size - self.base - 1);
        }
    }

    fn kept(&self) -> Kept {
        let points = self.points[self.from as usize..=self.to as usize].to_vec();
        Kept {
            base: self.base - self.from,
            points,
        }
    }
}

struct Kept {
    base: isize,
    points: Vec<isize>,
}

/// Collects removed and added elements that belong together.
#[derive(Default)]
struct Steps {
    done: Vec<Change>,
    now: Option<Change>,
}

impl Steps {
    fn end(&mut self) {
        self.done.extend(self.now.take());
    }

    fn step(&mut self, old: isize, new: isize, adds: bool) {
        let now = self.now.get_or_insert(Change {
            old,
            removed: 0,
            new,
            added: 0,
        });
        (now.old, now.new) = (now.old.min(old), now.new.min(new));
        now.removed += isize::from(!adds);
        now.added += isize::from(adds);
    }
}

enum Middle {
    Done(Vec<Change>),
    /// Both sides end here in the first half.
    At(isize, isize),
}

struct Search<'a> {
    old: Side<'a>,
    new: Side<'a>,
    clock: Clock,
    timed_out: bool,
}

/// The changes, and whether there was time for all of them.
pub(super) fn compare(old: Side, new: Side, clock: Clock) -> (Vec<Change>, bool) {
    let ends = (old.ids.len() as isize - 1, new.ids.len() as isize - 1);
    let mut search = Search {
        old,
        new,
        clock,
        timed_out: false,
    };
    let mut changes = search.find((0, 0), ends);
    search.tidy(&mut changes);
    (changes, !search.timed_out)
}

fn append(mut changes: Vec<Change>, next: Vec<Change>) -> Vec<Change> {
    let mut next = next.into_iter();
    if let Some(last) = changes.last_mut()
        && let Some(first) = next.next()
    {
        match last.join(first) {
            Some(one) => *last = one,
            None => changes.push(first),
        }
    }
    changes.extend(next);
    changes
}

impl Search<'_> {
    fn is(&self, old: isize, new: isize) -> bool {
        self.old.ids[old as usize] == self.new.ids[new as usize]
    }

    /// The same with its whitespace.
    fn is_exact(&self, old: isize, new: isize) -> bool {
        self.is(old, new)
            && match (self.old.lines, self.new.lines) {
                (Some((_, a)), Some((_, b))) => a[old as usize] == b[new as usize],
                _ => true,
            }
    }

    fn find(&mut self, start: (isize, isize), end: (isize, isize)) -> Vec<Change> {
        let ((mut old, mut new), (mut old_end, mut new_end)) = (start, end);
        while old <= old_end && new <= new_end && self.is(old, new) {
            (old, new) = (old + 1, new + 1);
        }
        while old <= old_end && new <= new_end && self.is(old_end, new_end) {
            (old_end, new_end) = (old_end - 1, new_end - 1);
        }
        if old > old_end && new > new_end {
            return vec![];
        }
        let rest = |old, new| Change::between([old, old_end + 1], [new, new_end + 1]);
        if old > old_end || new > new_end {
            return vec![rest(old, new)];
        }
        match self.middle((old - 1, new - 1), (old_end, new_end)) {
            Middle::Done(changes) => changes,
            Middle::At(a, b) => {
                let left = self.find((old, new), (a, b));
                let right = if self.timed_out {
                    vec![rest(a + 1, b + 1)]
                } else {
                    self.find((a + 1, b + 1), (old_end, new_end))
                };
                append(left, right)
            }
        }
    }

    /// Search from both ends until the ways meet.
    fn middle(&mut self, start: (isize, isize), end: (isize, isize)) -> Middle {
        let (width, height) = (end.0 - start.0, end.1 - start.1);
        let (most, size) = (width + height, width + height + 1);
        let mut ahead = Front::new(height, start.0 - start.1, size, start.0);
        let mut back = Front::new(width, end.0 - end.1, size, end.0);
        let even = (width - height) % 2 == 0;
        let mut history: (Vec<Kept>, Vec<Kept>) = Default::default();
        for step in 1..=most / 2 + 1 {
            let short = step <= STEPS + 1;
            let mut furthest = (0, 0);
            ahead.widen(step);
            for d in (ahead.from..=ahead.to).step_by(2) {
                let points = &ahead.points;
                let at = |d: isize| points[d as usize];
                let down = d == ahead.from || d < ahead.to && at(d - 1) < at(d + 1);
                let mut old = if down { at(d + 1) } else { at(d - 1) + 1 };
                let mut new = old - (d - ahead.base) - ahead.offset;
                let first = old;
                while old < end.0 && new < end.1 && self.is(old + 1, new + 1) {
                    (old, new) = (old + 1, new + 1);
                }
                ahead.points[d as usize] = old;
                if old + new > furthest.0 + furthest.1 {
                    furthest = (old, new);
                }
                if !even && (d - back.base).abs() < step && old >= back.points[d as usize] {
                    if first > back.points[d as usize] || !short {
                        return Middle::At(old, new);
                    }
                    let left = walk_ahead(&ahead, &history.0, (old, new));
                    let right = walk_back(&back, &history.1, (old, new), even);
                    return Middle::Done(append(left, right));
                }
            }
            let equal = furthest.0 - start.0 + furthest.1 - start.1 - step;
            if !self.clock.valid() {
                self.timed_out = true;
                let rest = |old, new| Change::between([old, end.0 + 1], [new, end.1 + 1]);
                if equal <= 0 || !short {
                    return Middle::Done(vec![rest(start.0 + 1, start.1 + 1)]);
                }
                let left = walk_ahead(&ahead, &history.0, furthest);
                let ends = left.last().map_or((0, 0), |last| last.ends());
                let from = (furthest.0 + 1, furthest.1 + 1);
                let right = rest(from.0.max(ends.0), from.1.max(ends.1));
                return Middle::Done(append(left, vec![right]));
            }
            back.widen(step);
            for d in (back.from..=back.to).step_by(2) {
                let points = &back.points;
                let at = |d: isize| points[d as usize];
                let up = d == back.from || d < back.to && at(d - 1) >= at(d + 1);
                let mut old = if up { at(d + 1) - 1 } else { at(d - 1) };
                let mut new = old - (d - back.base) - back.offset;
                let first = old;
                while old > start.0 && new > start.1 && self.is(old, new) {
                    (old, new) = (old - 1, new - 1);
                }
                back.points[d as usize] = old;
                if even && (d - ahead.base).abs() <= step && old <= ahead.points[d as usize] {
                    if first < ahead.points[d as usize] || !short {
                        return Middle::At(old, new);
                    }
                    let left = walk_ahead(&ahead, &history.0, (old, new));
                    let right = walk_back(&back, &history.1, (old, new), even);
                    return Middle::Done(append(left, right));
                }
            }
            if step <= STEPS {
                history.0.push(ahead.kept());
                history.1.push(back.kept());
            }
        }
        // Both ways meet after half of the steps, so nothing gets here.
        Middle::Done(vec![Change::between(
            [start.0 + 1, end.0 + 1],
            [start.1 + 1, end.1 + 1],
        )])
    }

    /// Move changes to where they start or end with an empty line.
    fn tidy(&self, changes: &mut Vec<Change>) {
        let size = (self.old.ids.len() as isize, self.new.ids.len() as isize);
        let mut i = 0;
        while i < changes.len() {
            let next = changes.get(i + 1).copied();
            let stop = next.map_or(size, |next| (next.old, next.new));
            let change = &mut changes[i];
            loop {
                let (old, new) = change.ends();
                if old >= stop.0
                    || new >= stop.1
                    || change.removed > 0 && !self.old.is(change.old, old)
                    || change.added > 0 && !self.new.is(change.new, new)
                    || self.is_exact(old, new) && !self.is_exact(change.old, change.new)
                {
                    break;
                }
                (change.old, change.new) = (change.old + 1, change.new + 1);
            }
            match next.and_then(|next| change.join(next)) {
                Some(one) => {
                    *change = one;
                    changes.remove(i + 1);
                }
                None => i += 1,
            }
        }
        for i in (0..changes.len()).rev() {
            let before = i.checked_sub(1).map(|before| changes[before]);
            let stop = before.map_or((0, 0), Change::ends);
            let change = changes[i];
            let score = |old, new| {
                isize::from(self.old.is_part(old, change.removed))
                    + isize::from(self.new.is_part(new, change.added))
            };
            let mut best = (score(change.old, change.new), change);
            for up in 1.. {
                let (old, new) = (change.old - up, change.new - up);
                if old < stop.0
                    || new < stop.1
                    || change.removed > 0 && !self.old.is(old, old + change.removed)
                    || change.added > 0 && !self.new.is(new, new + change.added)
                {
                    break;
                }
                let touches = 5 * isize::from((old, new) == stop);
                let score = touches + score(old, new);
                if score > best.0 {
                    best = (score, Change { old, new, ..change });
                }
            }
            changes[i] = best.1;
            if let Some(one) = before.and_then(|before| before.join(best.1)) {
                changes[i - 1] = one;
                changes.remove(i);
            }
        }
        if let (Some((words, _)), Some(_)) = (self.old.lines, self.new.lines) {
            for i in 1..changes.len() {
                let [a, b] = [changes[i - 1], changes[i]];
                [changes[i - 1], changes[i]] = self.keep_longer_lines(words, a, b);
            }
        }
    }

    /// Between two short changes, long lines say more than short ones.
    fn keep_longer_lines(&self, words: &[&str], a: Change, b: Change) -> [Change; 2] {
        let (equal, end) = (b.old - a.ends().0, b.ends());
        let sizes = (end.0 - a.old, end.1 - a.new);
        if equal >= 5 || sizes.0 >= 20 || sizes.1 >= 20 {
            return [a, b];
        }
        let length = |old: isize| words[old as usize].encode_utf16().count();
        let mut best = (0, a.ends());
        for old in a.old..=end.0 - equal {
            for new in a.new..=end.1 - equal {
                if (0..equal).all(|i| self.is(old + i, new + i)) {
                    let score = (old..old + equal).map(length).sum();
                    if score > best.0 {
                        best = (score, (old, new));
                    }
                }
            }
        }
        let (old, new) = best.1;
        if (old, new) == a.ends() {
            return [a, b];
        }
        [
            Change::between([a.old, old], [a.new, new]),
            Change::between([old + equal, end.0], [new + equal, end.1]),
        ]
    }
}

/// The changes from the start to a point.
fn walk_ahead(front: &Front, history: &[Kept], at: (isize, isize)) -> Vec<Change> {
    let mut steps = Steps::default();
    let mut diagonal = at.0 - at.1 - front.offset;
    let mut last = isize::MIN;
    let (mut base, mut from, mut to) = (front.base, front.from, front.to);
    let (mut points, mut history) = (&front.points, history.iter().rev());
    loop {
        let d = diagonal + base;
        let at = |d: isize| points[d as usize];
        let down = d == from || d < to && at(d - 1) < at(d + 1);
        let old = if down { at(d + 1) } else { at(d - 1) + 1 };
        let new = old - diagonal - front.offset;
        if old < last {
            steps.end();
        }
        if down {
            last = old;
            steps.step(old + 1, new, true);
            diagonal += 1;
        } else {
            last = old - 1;
            steps.step(old, new + 1, false);
            diagonal -= 1;
        }
        let Some(kept) = history.next() else {
            break;
        };
        (base, points) = (kept.base, &kept.points);
        (from, to) = (0, points.len() as isize - 1);
    }
    steps.end();
    steps.done.reverse();
    steps.done
}

/// The changes from a point to the end.
fn walk_back(front: &Front, history: &[Kept], at: (isize, isize), even: bool) -> Vec<Change> {
    let mut steps = Steps::default();
    let mut diagonal = at.0 - at.1 - front.offset;
    let mut last = isize::MAX;
    let (mut base, mut from, mut to) = (front.base, front.from, front.to);
    let mut history = history.iter().rev().skip(usize::from(!even));
    let mut points = &front.points;
    loop {
        let d = diagonal + base;
        let at = |d: isize| points[d as usize];
        let up = d == from || d < to && at(d - 1) >= at(d + 1);
        let old = if up { at(d + 1) - 1 } else { at(d - 1) };
        let new = old - diagonal - front.offset;
        if old > last {
            steps.end();
        }
        steps.step(old + 1, new + 1, !up);
        if up {
            last = old + 1;
            diagonal += 1;
        } else {
            last = old;
            diagonal -= 1;
        }
        let Some(kept) = history.next() else {
            break;
        };
        (base, points) = (kept.base, &kept.points);
        (from, to) = (0, points.len() as isize - 1);
    }
    steps.end();
    steps.done
}
