//! The examples that VS Code has for its comparisons. `scripts/conform.mjs`
//! writes them.
use super::{Hunk, Spot, advanced, legacy};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixtures {
    cases: Vec<Case>,
}

/// Lines and columns from zero, the original first.
#[derive(Debug, Deserialize, PartialEq)]
struct Change {
    lines: [usize; 4],
    /// Whole lines have none in the older comparison.
    marks: Option<Vec<[usize; 8]>>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Move {
    lines: [usize; 4],
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    trim: bool,
    old: String,
    new: String,
    advanced: Vec<Change>,
    #[serde(default)]
    moves: Vec<Move>,
    legacy: Vec<Change>,
}

fn changes(hunks: &[Hunk], old: &[&str], new: &[&str]) -> Vec<Change> {
    let place = |lines: &[&str], spot: Spot| {
        let line = lines.get(spot.line).copied().unwrap_or_default();
        let before = line.chars().take(spot.column);
        [spot.line, before.map(char::len_utf16).sum()]
    };
    let marks = |hunk: &Hunk| {
        let mark = |mark: &super::Mark| {
            let [a, b] = [&mark.old, &mark.new];
            let places = [
                place(old, a.start),
                place(old, a.end),
                place(new, b.start),
                place(new, b.end),
            ];
            places.concat().try_into().unwrap()
        };
        hunk.marks.iter().map(mark).collect()
    };
    let change = |hunk: &Hunk| Change {
        lines: [hunk.old.start, hunk.old.end, hunk.new.start, hunk.new.end],
        marks: Some(marks(hunk)),
    };
    hunks.iter().map(change).collect()
}

#[test]
fn both_comparisons_find_the_same_as_in_vs_code() {
    let all: Fixtures = serde_json::from_str(include_str!("fixtures.json")).unwrap();
    assert!(all.cases.len() > 40);
    for case in all.cases {
        let old = case.old.split('\n').collect::<Vec<_>>();
        let new = case.new.split('\n').collect::<Vec<_>>();
        let found = advanced::compare(&old, &new, case.trim, 0, true);
        let name = &case.name;
        assert_eq!(changes(&found.hunks, &old, &new), case.advanced, "{name}");
        let moves = found.moves.iter().map(|m| Move {
            lines: [m.old.start, m.old.end, m.new.start, m.new.end],
            changes: changes(&m.changes, &old, &new),
        });
        assert_eq!(moves.collect::<Vec<_>>(), case.moves, "{name}");

        let found = legacy::compare(&old, &new, case.trim, 0);
        let mut hunks = changes(&found.hunks, &old, &new);
        assert_eq!(hunks.len(), case.legacy.len(), "{name}");
        for (hunk, wanted) in hunks.iter_mut().zip(&case.legacy) {
            if wanted.marks.is_none() {
                hunk.marks = None;
            }
        }
        assert_eq!(hunks, case.legacy, "{name}");
    }
}
