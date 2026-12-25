//! The rows of a comparison of notebooks. Neighbors that did not change share
//! one row until the user wants to see them.
use super::Kind;
use std::{collections::BTreeSet, ops::Range};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    /// What the notebook has besides its cells.
    Metadata,
    /// Cells that did not change.
    Hidden(Range<usize>),
    Cell(usize),
}

impl Row {
    /// What the names of its buttons begin with, for the keyboard.
    pub fn keys(&self, version: u64) -> String {
        match self {
            Self::Metadata => format!("compared-{version}-metadata"),
            Self::Hidden(run) => format!("compared-{version}-hidden-{}", run.start),
            Self::Cell(index) => format!("compared-{version}-{index}"),
        }
    }
}

/// The first cells of the neighbors that did not change.
pub(super) fn runs(kinds: &[Kind]) -> Vec<Range<usize>> {
    let mut found = vec![];
    let mut start = 0;
    for run in kinds.chunk_by(|a, b| (*a == Kind::Unchanged) == (*b == Kind::Unchanged)) {
        if run[0] == Kind::Unchanged {
            found.push(start..start + run.len());
        }
        start += run.len();
    }
    found
}

/// `opened` has the first cells of the runs that are shown.
pub(super) fn rows(kinds: &[Kind], metadata: bool, opened: &BTreeSet<usize>) -> Vec<Row> {
    let mut rows = Vec::from_iter(metadata.then_some(Row::Metadata));
    let mut next = 0;
    for run in runs(kinds) {
        rows.extend((next..run.start).map(Row::Cell));
        next = run.end;
        if opened.contains(&run.start) {
            rows.extend(run.map(Row::Cell));
        } else {
            rows.push(Row::Hidden(run));
        }
    }
    rows.extend((next..kinds.len()).map(Row::Cell));
    rows
}

/// The row of a cell, or the one that hides it.
pub(super) fn find(rows: &[Row], at: &Row) -> Option<usize> {
    let has = |row: &Row| match (row, at) {
        (Row::Hidden(run), Row::Cell(index)) => run.contains(index),
        _ => row == at,
    };
    rows.iter().position(has)
}

/// The next or previous row with a change. After the last one comes the first.
pub(super) fn step(changed: &[bool], from: Option<usize>, next: bool) -> Option<usize> {
    let count = changed.len();
    let is_changed = |ix: &usize| changed[*ix];
    match (from, next) {
        (None, true) => (0..count).find(is_changed),
        (None, false) => (0..count).rev().find(is_changed),
        (Some(at), true) => (1..=count).map(|by| (at + by) % count).find(is_changed),
        (Some(at), false) => (1..=count)
            .map(|by| (at + count - by) % count)
            .find(is_changed),
    }
}

/// What to replace so that a list keeps its place: old rows, and how many new
/// ones come instead.
pub(super) fn difference(old: &[Row], new: &[Row]) -> (Range<usize>, usize) {
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (rest, more) = (old[same..].iter().rev(), new[same..].iter().rev());
    let end = rest.zip(more).take_while(|(a, b)| a == b).count();
    (same..old.len() - end, new.len() - end - same)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    const KINDS: [Kind; 6] = [Unchanged, Unchanged, Modified, Insert, Unchanged, Delete];

    #[test]
    fn unchanged_cells_share_a_row_until_they_are_shown() {
        let hidden = rows(&KINDS, true, &BTreeSet::new());
        assert_eq!(
            hidden,
            [
                Row::Metadata,
                Row::Hidden(0..2),
                Row::Cell(2),
                Row::Cell(3),
                Row::Hidden(4..5),
                Row::Cell(5),
            ]
        );
        let shown = rows(&KINDS, false, &BTreeSet::from([0]));
        assert_eq!(shown[..3], [Row::Cell(0), Row::Cell(1), Row::Cell(2)]);
        assert_eq!(shown[4], Row::Hidden(4..5));
        assert!(rows(&[], false, &BTreeSet::new()).is_empty());
        assert_eq!(find(&hidden, &Row::Cell(3)), Some(3));
        assert_eq!(find(&hidden, &Row::Cell(1)), Some(1));
        assert_eq!(find(&shown, &Row::Metadata), None);
        // Only the rows of the run are other ones.
        let opened = rows(&KINDS, true, &BTreeSet::from([0]));
        assert_eq!(difference(&hidden, &opened), (1..2, 2));
        assert_eq!(difference(&opened, &hidden), (1..3, 1));
        assert_eq!(difference(&hidden, &hidden), (6..6, 0));
    }

    #[test]
    fn steps_go_through_the_changes_and_around() {
        let changed = [false, false, true, true, false, true];
        assert_eq!(step(&changed, None, true), Some(2));
        assert_eq!(step(&changed, None, false), Some(5));
        assert_eq!(step(&changed, Some(3), true), Some(5));
        assert_eq!(step(&changed, Some(5), true), Some(2));
        assert_eq!(step(&changed, Some(2), false), Some(5));
        assert_eq!(step(&changed, Some(0), false), Some(5));
        assert_eq!(step(&[false], Some(0), true), None);
        assert_eq!(step(&[true], Some(0), true), Some(0));
        assert_eq!(step(&[], None, true), None);
    }
}
