//! Parts of a text that someone chose to fold, and the way from one fold to
//! another. They win over what a language finds, as in Code - OSS.
use super::*;
use crate::document::Tracked;
use gpui::{EntityId, WeakEntity};
use gpui_kit::component::input::Rope;
use std::collections::HashMap;
use std::ops::Range;

pub(super) const CREATE: &str = "editor.createFoldingRangeFromSelection";
pub(super) const REMOVE: &str = "editor.removeManualFoldingRanges";
const NEXT: &str = "editor.gotoNextFold";
const PREVIOUS: &str = "editor.gotoPreviousFold";
const PARENT: &str = "editor.gotoParentFold";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, CREATE | REMOVE) || goes(id)
}

/// Whether a command only moves the cursor.
pub(super) fn goes(id: &str) -> bool {
    matches!(id, NEXT | PREVIOUS | PARENT)
}

/// The first line and the one after the last.
pub(super) type Lines = Range<usize>;

/// The end of the first line and of the last one, in bytes. So a new line
/// inside or at the end makes the part longer.
type Ends = (usize, usize);

/// The parts of each editor.
#[derive(Default)]
pub(super) struct Store(HashMap<EntityId, (WeakEntity<EditorState>, Vec<Ends>)>);

fn lines((start, end): Ends, text: &Rope) -> Lines {
    let row = |at: usize| text.offset_to_point(at.min(text.len())).row;
    row(start)..row(end) + 1
}

impl Store {
    pub fn of(&self, editor: &Entity<EditorState>, text: &Rope) -> Vec<Lines> {
        let own = self.0.get(&editor.entity_id());
        let mut own: Vec<_> = (own.iter())
            .flat_map(|(_, own)| own)
            .map(|ends| lines(*ends, text))
            .filter(|lines| lines.len() > 1)
            .collect();
        own.sort_unstable_by_key(|lines| lines.start);
        own.dedup_by_key(|lines| lines.start);
        own
    }

    pub fn set(&mut self, editor: &Entity<EditorState>, own: &[Lines], text: &Rope) {
        self.0.retain(|_, (editor, _)| editor.is_upgradable());
        let end = |row: usize| text.line_end_offset(row);
        let own: Vec<_> = (own.iter())
            .map(|lines| (end(lines.start), end(lines.end - 1)))
            .collect();
        match own.is_empty() {
            true => _ = self.0.remove(&editor.entity_id()),
            false => _ = (self.0).insert(editor.entity_id(), (editor.downgrade(), own)),
        }
    }

    /// Each of two editors gets the parts of the other one.
    pub fn exchange(&mut self, a: &Entity<EditorState>, b: &Entity<EditorState>) {
        let [x, y] = [a, b].map(|editor| self.0.remove(&editor.entity_id()));
        for (editor, parts) in [(a, y), (b, x)] {
            if let Some((_, parts)) = parts {
                (self.0).insert(editor.entity_id(), (editor.downgrade(), parts));
            }
        }
    }

    pub fn follow(&mut self, editor: EntityId, edits: &Tracked) {
        if let Some((_, own)) = self.0.get_mut(&editor) {
            for (start, end) in own {
                *start = edits.place(*start, true);
                *end = edits.place(*end, false);
            }
        }
    }
}

/// Own parts take the place of those that they overlap. Returns all, and
/// which of the own ones are left.
pub(super) fn merge(
    found: &[FoldRange],
    own: &[Lines],
    count: usize,
) -> (Vec<FoldRange>, Vec<Lines>) {
    let (mut a, mut b) = (0, 0);
    let (mut all, mut left) = (Vec::<FoldRange>::new(), vec![]);
    let mut open = Vec::<usize>::new();
    loop {
        let (next, is_own) = match (found.get(a), own.get(b)) {
            (fold, Some(mine)) if fold.is_none_or(|fold| fold.start_line >= mine.start) => {
                a += usize::from(fold.is_some_and(|fold| fold.start_line == mine.start));
                b += 1;
                (mine.clone(), true)
            }
            (Some(fold), _) => {
                a += 1;
                let mut later = own[b..]
                    .iter()
                    .take_while(|mine| mine.start < fold.end_line);
                if later.any(|mine| mine.end > fold.end_line) {
                    continue;
                }
                (fold.start_line..fold.end_line, false)
            }
            (None, _) => break,
        };
        while open.pop_if(|end| *end <= next.start).is_some() {}
        if next.len() > 1
            && next.end <= count
            && all.last().is_none_or(|last| last.start_line < next.start)
            && open.last().is_none_or(|end| *end >= next.end)
        {
            open.push(next.end);
            all.push(FoldRange::new(next.start, next.end));
            left.extend(is_own.then_some(next));
        }
    }
    (all, left)
}

/// The lines of each selection that has several.
pub(super) fn chosen(selections: &[Range<usize>], text: &Rope) -> Vec<Lines> {
    let parts = selections.iter().filter_map(|range| {
        let (start, end) = (
            text.offset_to_point(range.start),
            text.offset_to_point(range.end),
        );
        let last = end.row - usize::from(end.column == 0 && end.row > start.row);
        (last > start.row).then_some(start.row..last + 1)
    });
    parts.collect()
}

/// What stays when the parts at these selections go. A cursor outside of all
/// of them means all.
pub(super) fn without(own: &[Lines], selections: &[Range<usize>], text: &Rope) -> Vec<Lines> {
    let row = |at| text.offset_to_point(at).row;
    let mut gone = BTreeSet::new();
    for range in selections {
        let (first, last) = (row(range.start), row(range.end));
        if range.is_empty() {
            match own.iter().rposition(|part| part.contains(&first)) {
                Some(ix) => _ = gone.insert(ix),
                None => return vec![],
            }
        } else {
            let hits = |part: &Lines| first < part.end && part.start <= last;
            gone.extend(
                own.iter()
                    .enumerate()
                    .filter(|(_, part)| hits(part))
                    .map(|(ix, _)| ix),
            );
        }
    }
    let stays = own.iter().enumerate().filter(|(ix, _)| !gone.contains(ix));
    stays.map(|(_, part)| part.clone()).collect()
}

/// The line that a command goes to.
pub(super) fn target(id: &str, folds: &[FoldRange], line: usize) -> Option<usize> {
    let parent = |ix: usize| {
        let inside = |other: &FoldRange| other.end_line >= folds[ix].end_line;
        folds[..ix].iter().rposition(inside)
    };
    let here = folds.iter().rposition(|fold| contains(fold, line));
    let at_start = here.filter(|ix| folds[*ix].start_line == line);
    let found = match (id, at_start) {
        (PARENT, Some(ix)) => parent(ix),
        (PARENT, None) => here,
        // Between folds the next one is on any level.
        (NEXT, None) => folds.iter().position(|fold| fold.start_line > line),
        (NEXT, Some(ix)) => {
            let level = parent(ix);
            (ix + 1..folds.len())
                .take_while(|next| {
                    level.is_none_or(|up| folds[*next].start_line < folds[up].end_line)
                })
                .find(|next| parent(*next) == level)
        }
        (_, None) => folds.iter().rposition(|fold| fold.start_line < line),
        (_, Some(ix)) => {
            let level = parent(ix);
            let first = level.map_or(0, |up| up + 1);
            (first..ix)
                .rev()
                .find(|previous| parent(*previous) == level)
        }
    };
    found.map(|ix| folds[ix].start_line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(ends: &[(usize, usize)]) -> Vec<Lines> {
        ends.iter().map(|&(start, end)| start..end).collect()
    }

    fn folds(ends: &[(usize, usize)]) -> Vec<FoldRange> {
        let one = |&(start, end): &_| FoldRange::new(start, end);
        ends.iter().map(one).collect()
    }

    #[test]
    fn own_parts_win() {
        let found = folds(&[(0, 10), (2, 5), (6, 9)]);
        let (all, left) = merge(&found, &parts(&[(1, 4)]), 20);
        // The one that it overlaps is gone.
        assert_eq!(all, folds(&[(0, 10), (1, 4), (6, 9)]));
        assert_eq!(left, parts(&[(1, 4)]));
        let (all, _) = merge(&found, &parts(&[(2, 3), (2, 4), (8, 12)]), 20);
        assert_eq!(all, folds(&[(2, 4), (8, 12)]));
        assert_eq!(merge(&found, &[], 20).0, found);
        // One of two own parts that cross each other.
        assert_eq!(
            merge(&[], &parts(&[(1, 5), (3, 8)]), 20).1,
            parts(&[(1, 5)])
        );
        assert_eq!(merge(&found, &parts(&[(12, 30)]), 20).0, found);
        // Doing it again changes nothing.
        let once = merge(&found, &parts(&[(1, 4)]), 20).0;
        assert_eq!(merge(&once, &parts(&[(1, 4)]), 20).0, once);
    }

    #[test]
    fn a_selection_makes_a_part_of_its_lines() {
        let text = Rope::from("a\nb\nc\nd\n");
        assert_eq!(chosen(&parts(&[(0, 5)]), &text), parts(&[(0, 3)]));
        // The last line only counts with a letter of it.
        assert_eq!(chosen(&parts(&[(0, 4)]), &text), parts(&[(0, 2)]));
        assert!(chosen(&parts(&[(0, 2), (3, 3), (4, 5)]), &text).is_empty());
    }

    #[test]
    fn a_cursor_or_a_selection_removes_parts() {
        let text = Rope::from("a\nb\nc\nd\ne\nf\ng\n");
        let own = parts(&[(0, 6), (1, 3), (4, 6)]);
        assert_eq!(
            without(&own, &parts(&[(2, 2)]), &text),
            parts(&[(0, 6), (4, 6)])
        );
        assert_eq!(
            without(&own, &parts(&[(6, 6)]), &text),
            parts(&[(1, 3), (4, 6)])
        );
        assert!(without(&own, &parts(&[(12, 12)]), &text).is_empty());
        assert!(without(&own, &parts(&[(0, 12)]), &text).is_empty());
        assert_eq!(
            without(&own[1..], &parts(&[(4, 6)]), &text),
            parts(&[(4, 6)])
        );
    }

    #[test]
    fn the_cursor_goes_from_fold_to_fold() {
        let folds = folds(&[(0, 10), (1, 4), (5, 9), (6, 8), (12, 15)]);
        let go = |id, line| target(id, &folds, line);
        assert_eq!(
            [go(PARENT, 7), go(PARENT, 6), go(PARENT, 0)],
            [Some(6), Some(5), None]
        );
        assert_eq!(go(PARENT, 11), None);
        assert_eq!(
            [go(NEXT, 1), go(NEXT, 5), go(NEXT, 0)],
            [Some(5), None, Some(12)]
        );
        assert_eq!([go(NEXT, 4), go(NEXT, 13)], [Some(5), None]);
        assert_eq!(
            [go(PREVIOUS, 5), go(PREVIOUS, 1), go(PREVIOUS, 12)],
            [Some(1), None, Some(0)]
        );
        assert_eq!([go(PREVIOUS, 11), go(PREVIOUS, 0)], [Some(6), None]);
    }
}
