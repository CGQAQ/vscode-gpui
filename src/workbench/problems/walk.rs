//! Going from one problem to the next with the keyboard, in one file or in
//! all files, and the problem at the cursor.
use super::filter::level;
use crate::{host::Problem, workbench::Pos};
use std::{collections::HashSet, path::Path};

fn start(problem: &Problem) -> Pos {
    Pos {
        line: problem.line,
        character: problem.character,
    }
}

pub(super) fn contains(problem: &Problem, at: Pos) -> bool {
    let end = Pos {
        line: problem.end_line,
        character: problem.end_character,
    };
    start(problem) <= at && at <= end
}

/// The order that `problems.sortOrder` asks for, one file after the other.
pub(super) fn order(
    items: &[Problem],
    ids: &[u64],
    by_position: bool,
    only: Option<&Path>,
) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut order: Vec<_> = (0..items.len())
        .filter(|&ix| only.is_none_or(|path| items[ix].path == path))
        .filter(|&ix| ids.get(ix).is_none_or(|id| seen.insert(*id)))
        .collect();
    order.sort_by_key(|&ix| {
        let problem = &items[ix];
        let level = level(problem);
        let (first, last) = if by_position { (0, level) } else { (level, 0) };
        let end = (problem.end_line, problem.end_character);
        (&problem.path, first, start(problem), end, last)
    });
    order
}

/// Where the user is.
pub(super) struct Here<'a> {
    pub path: Option<&'a Path>,
    pub at: Pos,
    /// The problem that the last step went to, while the cursor is still on it.
    pub on: Option<usize>,
}

/// The place in the order to go to. From a problem this is the next one.
/// From other text it is the problem under the cursor or the closest one.
pub(super) fn step(items: &[Problem], order: &[usize], here: &Here, back: bool) -> Option<usize> {
    let len = order.len();
    if len == 0 {
        return None;
    }
    let turn = |place: usize| {
        if back {
            (place + len - 1) % len
        } else {
            place % len
        }
    };
    let on = here.on.and_then(|on| order.iter().position(|&ix| ix == on));
    if let Some(place) = on {
        return Some(order[turn(if back { place } else { place + 1 })]);
    }
    let Some(path) = here.path else {
        return Some(order[turn(0)]);
    };
    let first = order.partition_point(|&ix| items[ix].path.as_path() < path);
    let past = order.partition_point(|&ix| items[ix].path.as_path() <= path);
    for (place, &ix) in order.iter().enumerate().take(past).skip(first) {
        let problem = &items[ix];
        if contains(problem, here.at) {
            return Some(ix);
        }
        if here.at <= start(problem) {
            return Some(order[turn(place)]);
        }
    }
    Some(order[turn(past)])
}

/// The most severe problem at a place, then the one that starts first.
pub(in crate::workbench) fn at<'a>(
    items: &'a [Problem],
    path: &Path,
    at: Pos,
) -> Option<&'a Problem> {
    (items.iter())
        .filter(|problem| problem.path == path && contains(problem, at))
        .min_by_key(|problem| {
            let end = (problem.end_line, problem.end_character);
            (level(problem), start(problem), end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    fn sample() -> Vec<Problem> {
        [
            ("b.rs", "info", 1),
            ("b.rs", "error", 5),
            ("a.rs", "warn", 2),
            ("d.rs", "warn", 0),
            ("b.rs", "error", 9),
        ]
        .into_iter()
        .map(|(path, severity, line)| Problem {
            path: path.into(),
            severity: severity.into(),
            line,
            character: 4,
            end_line: line,
            end_character: 8,
            ..Default::default()
        })
        .collect()
    }

    fn order(items: &[Problem], by_position: bool, only: Option<&str>) -> Vec<usize> {
        let ids: Vec<_> = items.iter().map(super::super::filter::id).collect();
        super::order(items, &ids, by_position, only.map(Path::new))
    }

    #[test]
    fn severity_or_position_orders_the_problems_of_a_file() {
        let mut items = sample();
        items.push(items[1].clone());
        assert_eq!(order(&items, false, None), [2, 1, 4, 0, 3]);
        assert_eq!(order(&items, true, None), [2, 0, 1, 4, 3]);
        assert_eq!(order(&items, true, Some("b.rs")), [0, 1, 4]);
    }

    #[test]
    fn steps_start_at_the_cursor_and_go_around() {
        let items = sample();
        let all = order(&items, true, None);
        let go = |path: Option<&str>, at, on, back| {
            let path = path.map(Path::new);
            step(&items, &all, &Here { path, at, on }, back)
        };
        // Before, on, between and after the problems of a file.
        assert_eq!(go(Some("b.rs"), pos(0, 0), None, false), Some(0));
        assert_eq!(go(Some("b.rs"), pos(5, 6), None, false), Some(1));
        assert_eq!(go(Some("b.rs"), pos(5, 6), None, true), Some(1));
        assert_eq!(go(Some("b.rs"), pos(6, 0), None, false), Some(4));
        assert_eq!(go(Some("b.rs"), pos(6, 0), None, true), Some(1));
        assert_eq!(go(Some("b.rs"), pos(20, 0), None, false), Some(3));
        assert_eq!(go(Some("b.rs"), pos(20, 0), None, true), Some(4));
        // The next one after a step, and around the ends.
        assert_eq!(go(Some("b.rs"), pos(5, 8), Some(1), false), Some(4));
        assert_eq!(go(Some("b.rs"), pos(5, 8), Some(1), true), Some(0));
        assert_eq!(go(Some("d.rs"), pos(0, 8), Some(3), false), Some(2));
        assert_eq!(go(Some("a.rs"), pos(2, 4), Some(2), true), Some(3));
        // A file without problems, and no file at all.
        assert_eq!(go(Some("c.rs"), pos(3, 0), None, false), Some(3));
        assert_eq!(go(Some("c.rs"), pos(3, 0), None, true), Some(4));
        assert_eq!(go(Some("e.rs"), pos(3, 0), None, false), Some(2));
        assert_eq!(go(None, pos(0, 0), None, true), Some(3));
        let here = Here {
            path: None,
            at: pos(0, 0),
            on: None,
        };
        assert_eq!(step(&items, &[], &here, false), None);
    }

    #[test]
    fn the_worst_problem_at_the_cursor_counts() {
        let mut items = sample();
        let mut warning = items[1].clone();
        warning.severity = "warn".into();
        warning.character = 0;
        items.insert(0, warning);
        let found = |line, character| {
            at(&items, Path::new("b.rs"), pos(line, character)).map(|p| p.severity.as_str())
        };
        assert_eq!(found(5, 6), Some("error"));
        assert_eq!(found(5, 2), Some("warn"));
        assert_eq!(found(5, 9), None);
        assert_eq!(found(6, 5), None);
    }
}
