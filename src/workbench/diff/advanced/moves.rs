//! Blocks that were taken out in one place and put in at another
//! (`computeMovedLines` in VS Code).
use super::*;
use std::collections::HashSet;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(in super::super) struct Move {
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// What was also edited in the block.
    pub changes: Vec<Hunk>,
}

type Block = (Range<usize>, Range<usize>);

pub(super) fn find(search: &mut Search, hunks: &[Hunk], left: &[u32], right: &[u32]) -> Vec<Move> {
    let (mut moves, used) = whole_hunks(search, hunks);
    if !search.clock.valid() {
        return Vec::new();
    }
    let rest = hunks
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .map(|(_, hunk)| (hunk.old.clone(), hunk.new.clone()))
        .collect::<Vec<_>>();
    moves.extend(equal_lines(search, &rest, left, right));
    moves.sort_by_key(|(old, _)| old.start);
    let mut joined: Vec<Block> = Vec::new();
    for (old, new) in moves {
        if let Some(last) = joined.last_mut()
            && old.start >= last.0.end
            && new.start >= last.1.end
            && old.start - last.0.end + new.start - last.1.end <= 2
        {
            last.0.end = old.end;
            last.1.end = new.end;
            continue;
        }
        joined.push((old, new));
    }
    joined
        .into_iter()
        .filter(|(old, new)| {
            // Too little text to tell a move from a coincidence.
            let lines = search.old[old.clone()].iter().map(|line| line.trim());
            let lengths = lines.map(|line| line.encode_utf16().count());
            let (mut total, mut long) = (old.len() - 1, 0);
            for len in lengths {
                total += len;
                long += usize::from(len >= 2);
            }
            let before = hunks.partition_point(|hunk| hunk.old.start < old.end);
            let after = hunks.partition_point(|hunk| hunk.new.start < new.end);
            total >= 15 && long >= 2 && before != after
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(old, new)| {
            // Only the hunks of a comparison say if its time was over.
            let timed_out = search.timed_out;
            let marks = search.refine(old.clone(), new.clone());
            let changes = search.hunks(marks);
            search.timed_out = timed_out;
            Move { old, new, changes }
        })
        .collect()
}

/// How often each character occurs, to find a deletion among the insertions.
struct Histogram {
    counts: HashMap<char, usize>,
    total: usize,
}

impl Histogram {
    fn new(lines: &[&str]) -> Self {
        let mut counts = HashMap::new();
        let mut total = 0;
        for c in lines.iter().flat_map(|line| line.chars().chain(['\n'])) {
            *counts.entry(c).or_default() += 1;
            total += 1;
        }
        Self { counts, total }
    }

    fn similarity(&self, other: &Self) -> f64 {
        let count = |h: &Self, c| h.counts.get(c).copied().unwrap_or(0);
        let mut differences = 0;
        for (c, &n) in &self.counts {
            differences += n.abs_diff(count(other, c));
        }
        for (c, &n) in &other.counts {
            if !self.counts.contains_key(c) {
                differences += n;
            }
        }
        1. - differences as f64 / (self.total + other.total) as f64
    }
}

fn whole_hunks(search: &Search, hunks: &[Hunk]) -> (Vec<Block>, HashSet<usize>) {
    let long = |lines: &[&str], range: &Range<usize>, other: &Range<usize>| {
        (other.is_empty() && range.len() >= 3).then(|| Histogram::new(&lines[range.clone()]))
    };
    let mut added = hunks
        .iter()
        .enumerate()
        .filter_map(|(i, hunk)| Some((i, long(search.new, &hunk.new, &hunk.old)?)))
        .collect::<Vec<_>>();
    let mut moves = Vec::new();
    let mut used = HashSet::new();
    for (i, hunk) in hunks.iter().enumerate() {
        let Some(removed) = long(search.old, &hunk.old, &hunk.new) else {
            continue;
        };
        let mut best = (0.9, None);
        for (at, (_, histogram)) in added.iter().enumerate() {
            let similarity = removed.similarity(histogram);
            if similarity > best.0 {
                best = (similarity, Some(at));
            }
        }
        if let Some(at) = best.1 {
            let (j, _) = added.remove(at);
            moves.push((hunk.old.clone(), hunks[j].new.clone()));
            used.extend([i, j]);
        }
        if !search.clock.valid() {
            break;
        }
    }
    (moves, used)
}

fn equal_lines(search: &Search, hunks: &[Block], left: &[u32], right: &[u32]) -> Vec<Block> {
    let threes = |range: &Range<usize>| range.start..range.end.saturating_sub(2).max(range.start);
    let mut places: HashMap<&[u32], Vec<usize>> = HashMap::new();
    for (old, _) in hunks {
        for i in threes(old) {
            places.entry(&left[i..i + 3]).or_default().push(i);
        }
    }
    // Starts in both texts and a length, grown while the next lines are equal too.
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    for (_, new) in hunks {
        let mut last: Vec<usize> = Vec::new();
        for j in threes(new) {
            let mut next = Vec::new();
            for &i in places.get(&right[j..j + 3]).into_iter().flatten() {
                let grows = last.iter().copied().find(|&at| {
                    let (a, b, len) = blocks[at];
                    a + len == i + 2 && b + len == j + 2
                });
                next.push(grows.unwrap_or(blocks.len()));
                match grows {
                    Some(at) => blocks[at].2 += 1,
                    None => blocks.push((i, j, 3)),
                }
            }
            last = next;
        }
        if !search.clock.valid() {
            return Vec::new();
        }
    }
    blocks.sort_by_key(|block| std::cmp::Reverse(block.2));
    let mut taken = (vec![false; left.len()], vec![false; right.len()]);
    let mut moves: Vec<Block> = Vec::new();
    for (a, b, len) in blocks {
        let mut start = 0;
        for at in 0..=len {
            if at < len && !taken.0[a + at] && !taken.1[b + at] {
                continue;
            }
            if at - start >= 3 {
                taken.0[a + start..a + at].fill(true);
                taken.1[b + start..b + at].fill(true);
                moves.push((a + start..a + at, b + start..b + at));
            }
            start = at + 1;
        }
    }
    moves.sort_by_key(|(old, _)| old.start);
    // Lines around a block that were only edited a little belong to it.
    for (old, new) in &mut moves {
        let hunk = |count: usize| &hunks[count.max(1) - 1];
        let above = old.start
            - hunk(hunks.partition_point(|h| h.0.start <= old.start))
                .0
                .start;
        let above = above.max(
            new.start
                - hunk(hunks.partition_point(|h| h.1.start <= new.start))
                    .1
                    .start,
        );
        let below = |end: usize, other: usize| end.saturating_sub(other);
        let below = below(
            hunk(hunks.partition_point(|h| h.0.start < old.end)).0.end,
            old.end,
        )
        .max(below(
            hunk(hunks.partition_point(|h| h.1.start < new.end)).1.end,
            new.end,
        ));
        let mut free = |i: usize, j: usize| {
            let free =
                !taken.0[i] && !taken.1[j] && similar(search.old[i], search.new[j], search.clock);
            if free {
                (taken.0[i], taken.1[j]) = (true, true);
            }
            free
        };
        for _ in 0..above {
            if old.start == 0 || new.start == 0 || !free(old.start - 1, new.start - 1) {
                break;
            }
            old.start -= 1;
            new.start -= 1;
        }
        for _ in 0..below {
            if old.end >= left.len() || new.end >= right.len() || !free(old.end, new.end) {
                break;
            }
            old.end += 1;
            new.end += 1;
        }
    }
    moves
}

fn similar(a: &str, b: &str, clock: Clock) -> bool {
    if a.trim() == b.trim() {
        return true;
    }
    let (left, right) = (a.chars().collect::<Vec<_>>(), b.chars().collect::<Vec<_>>());
    if left.len() > 300 && right.len() > 300 {
        return false;
    }
    // VS Code leaves out the last character here and counts over the first line.
    let slice = |line: &str, len: usize| {
        let spot = |column| Spot { line: 0, column };
        Slice::new(&[line], &(spot(0)..spot(len.saturating_sub(1))), false)
    };
    let (pairs, _) = greedy(&slice(a, left.len()), &slice(b, right.len()), clock);
    let count = |line: &[char], range: Range<usize>| {
        range
            .filter(|&i| line.get(i).is_none_or(|&c| !blank(c)))
            .count()
    };
    let common: usize = invert(&pairs, left.len() as isize)
        .into_iter()
        .map(|pair| count(&left, pair.a.start as usize..pair.a.end.max(0) as usize))
        .sum();
    let longer = if left.len() > right.len() {
        &left
    } else {
        &right
    };
    let longer = count(longer, 0..left.len());
    longer > 10 && common as f64 / longer as f64 > 0.6
}
