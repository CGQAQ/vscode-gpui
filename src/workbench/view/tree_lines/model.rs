//! Which rows of a tree are inside of which. Each row has its depth.
use std::ops::Range;

/// The rows that this one is in, the outermost first.
fn parents(depths: &[usize], at: usize) -> Vec<usize> {
    let mut depth = depths[at];
    let mut found = vec![];
    for row in (0..at).rev() {
        if depth == 0 {
            break;
        }
        if depths[row] < depth {
            depth = depths[row];
            found.push(row);
        }
    }
    found.reverse();
    found
}

/// The open row whose contents belong to the selection.
pub fn owner(depths: &[usize], at: usize) -> Option<usize> {
    let next = depths.get(at + 1);
    if next.is_some_and(|next| *next > depths[at]) {
        return Some(at);
    }
    parents(depths, at).pop()
}

/// A line beside the visible rows that are inside of another.
#[derive(Debug, PartialEq)]
pub struct Guide {
    pub parent: usize,
    pub depth: usize,
    pub rows: Range<usize>,
}

pub fn guides(depths: &[usize], shown: Range<usize>) -> Vec<Guide> {
    let shown = shown.start..shown.end.min(depths.len());
    if shown.is_empty() {
        return vec![];
    }
    let guide = |parent: usize, from: usize| Guide {
        parent,
        depth: depths[parent],
        rows: from..from,
    };
    let above = parents(depths, shown.start).into_iter();
    let mut open: Vec<_> = above.map(|parent| guide(parent, shown.start)).collect();
    let mut done = vec![];
    for row in shown {
        while let Some(ended) = open.pop_if(|guide| guide.depth >= depths[row]) {
            done.push(ended);
        }
        for guide in &mut open {
            guide.rows.end = row + 1;
        }
        open.push(guide(row, row + 1));
    }
    done.extend(open);
    done.retain(|guide| !guide.rows.is_empty());
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ```text
    /// 0 a
    /// 1   b
    /// 2     c
    /// 3     d
    /// 4   e
    /// 5   f
    /// 6 g
    /// 7   h
    /// ```
    const TREE: [usize; 8] = [0, 1, 2, 2, 1, 1, 0, 1];

    #[test]
    fn the_selection_belongs_to_an_open_row_or_to_its_parent() {
        let owners = [0, 1, 3, 5, 7].map(|row| owner(&TREE, row));
        assert_eq!(owners, [Some(0), Some(1), Some(1), Some(0), Some(6)]);
        assert_eq!(owner(&[0], 0), None);
        assert!(parents(&TREE, 0).is_empty());
        assert_eq!(parents(&TREE, 3), [0, 1]);
    }

    #[test]
    fn lines_go_along_the_visible_contents() {
        let found = |shown| {
            let guides = guides(&TREE, shown).into_iter();
            let mut guides: Vec<_> = guides.map(|guide| (guide.parent, guide.rows)).collect();
            guides.sort_by_key(|guide| guide.0);
            guides
        };
        assert_eq!(found(0..8), [(0, 1..6), (1, 2..4), (6, 7..8)]);
        assert_eq!(found(3..5), [(0, 3..5), (1, 3..4)]);
        assert!(found(6..7).is_empty());
        assert_eq!(found(7..20), [(6, 7..8)]);
        assert!(found(9..12).is_empty());
    }

    #[test]
    fn a_missing_level_has_no_line() {
        let found = guides(&[0, 2, 2], 0..3);
        assert_eq!(
            found,
            [Guide {
                parent: 0,
                depth: 0,
                rows: 1..3
            }]
        );
    }
}
