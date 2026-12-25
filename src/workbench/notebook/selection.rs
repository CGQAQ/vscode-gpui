//! Extension ranges are half-open, ordered and may overlap. Preserve them
//! verbatim for the API, but visit each selected cell only once for actions.
use std::{collections::BTreeSet, ops::Range};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Selection {
    pub(in crate::workbench) focus: usize,
    pub(in crate::workbench) ranges: Vec<Range<usize>>,
    anchor: usize,
    /// Whether an arrow key led here from the text of another cell. Then it
    /// goes on like that.
    pub(super) walked: bool,
}

impl Selection {
    pub(super) fn single(index: usize, len: usize) -> Self {
        let index = index.min(len.saturating_sub(1));
        Self::new(
            std::iter::once(index..(index + 1).min(len)).collect(),
            Some(index),
            len,
        )
    }

    pub(super) fn new(mut ranges: Vec<Range<usize>>, preferred: Option<usize>, len: usize) -> Self {
        if ranges.is_empty() {
            return Self::single(preferred.unwrap_or(0), len);
        }
        for range in &mut ranges {
            range.start = range.start.min(len);
            range.end = range.end.clamp(range.start, len);
        }
        let focus = preferred
            .filter(|index| ranges[0].contains(index))
            .unwrap_or(ranges[0].start)
            .min(len.saturating_sub(1));
        Self {
            focus,
            ranges,
            anchor: focus,
            walked: false,
        }
    }

    pub(super) fn indices(&self) -> BTreeSet<usize> {
        let mut ranges = self.ranges.clone();
        ranges.sort_unstable_by_key(|range| range.start);
        let mut end = 0;
        let mut indices = BTreeSet::new();
        for range in ranges {
            indices.extend(range.start.max(end)..range.end);
            end = end.max(range.end);
        }
        indices
    }

    // Native gestures merge adjacent ranges. Keep the range containing
    // the focused cell first, including when extending a selection upward.
    pub(super) fn from_indices(indices: BTreeSet<usize>, focus: usize, anchor: usize) -> Self {
        let mut ranges = Vec::<Range<usize>>::new();
        for index in indices {
            if let Some(last) = ranges.last_mut()
                && last.end == index
            {
                last.end += 1;
            } else {
                ranges.push(index..index + 1);
            }
        }
        if let Some(primary) = ranges.iter().position(|range| range.contains(&focus)) {
            ranges[..=primary].rotate_right(1);
        }
        Self {
            ranges,
            focus,
            anchor,
            walked: false,
        }
    }

    pub(super) fn click(&self, index: usize, extend: bool, toggle: bool, len: usize) -> Self {
        if index >= len {
            return self.clone();
        }
        if !extend && !toggle {
            return Self::single(index, len);
        }
        let mut cells = if toggle {
            self.indices()
        } else {
            BTreeSet::new()
        };
        if extend {
            cells.extend(self.anchor.min(index)..=self.anchor.max(index));
            return Self::from_indices(cells, index, self.anchor);
        }
        let focus = if cells.contains(&index) && cells.len() > 1 {
            cells.remove(&index);
            if cells.contains(&self.focus) {
                self.focus
            } else {
                *cells
                    .range(index..)
                    .next()
                    .or_else(|| cells.last())
                    .unwrap()
            }
        } else {
            cells.insert(index);
            index
        };
        Self::from_indices(cells, focus, focus)
    }

    // Recompute positions by handle. A splice can split a selection, and
    // inserting a new cell inside a selection must not opt it into execution.
    pub(super) fn remap(&self, before: &[u64], after: impl Iterator<Item = u64>) -> Self {
        let selected = self
            .indices()
            .into_iter()
            .map(|index| before[index])
            .collect::<BTreeSet<_>>();
        let mut indices = BTreeSet::new();
        let mut focus = None;
        let mut anchor = None;
        let mut len = 0;
        for (ix, handle) in after.enumerate() {
            len += 1;
            if selected.contains(&handle) {
                indices.insert(ix);
                if before.get(self.focus) == Some(&handle) {
                    focus = Some(ix);
                }
                if before.get(self.anchor) == Some(&handle) {
                    anchor = Some(ix);
                }
            }
        }
        if indices.is_empty() {
            if selected.is_empty() && !before.is_empty() {
                let pos = self.ranges[0].start.min(len);
                return Self::new(std::iter::once(pos..pos).collect(), None, len);
            }
            return Self::single(self.focus, len);
        }
        let focus = focus.unwrap_or_else(|| *indices.first().unwrap());
        Self::from_indices(indices, focus, anchor.unwrap_or(focus))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_extends_in_either_direction_and_toggle_keeps_primary_first() {
        let focus = Selection::single(3, 8);
        let selection = focus.click(1, true, false, 8);
        assert_eq!(selection.ranges, vec![1..4]);
        assert_eq!(selection.focus, 1);
        assert_eq!(selection.click(6, true, false, 8).ranges, vec![3..7]);
        let split = selection.click(2, false, true, 8);
        assert_eq!(split.ranges, vec![1..2, 3..4]);
        let extra = split.click(7, false, true, 8);
        assert_eq!(extra.ranges, vec![7..8, 1..2, 3..4]);
        assert_eq!(extra.click(5, true, true, 8).ranges, vec![5..8, 1..2, 3..4]);
        assert_eq!(split.click(1, false, true, 8).ranges, vec![3..4]);
        assert_eq!(focus.click(3, false, true, 8), focus);
    }

    #[test]
    fn handles_survive_insertions_and_removals_and_do_not_select_new_cells() {
        let selected = Selection::new(vec![3..5, 0..2], None, 5);
        let shift = selected.remap(&[0, 1, 2, 3, 4], [0, 6, 1, 3, 7, 4].into_iter());
        assert_eq!(shift.ranges, vec![2..4, 0..1, 5..6]);
        assert_eq!(shift.focus, 3);
        let partial = selected.remap(&[0, 1, 2, 3, 4], [2, 4].into_iter());
        assert_eq!(partial.focus, 1);
        let empty = selected.remap(&[0, 1, 2, 3, 4], std::iter::empty());
        assert!(empty.indices().is_empty());
        assert_eq!(empty.focus, 0);
    }

    #[test]
    fn api_preserves_order_duplicates_empty_and_clamped_half_open_ranges() {
        let selected = Selection::new(vec![3..9, 1..4, 0..0, 3..5], None, 5);
        assert_eq!(selected.focus, 3);
        assert_eq!(selected.ranges, [3..5, 1..4, 0..0, 3..5]);
        assert_eq!(selected.indices(), BTreeSet::from([1, 2, 3, 4]));
        let end = Selection::new(std::iter::once(8..9).collect(), None, 3);
        assert!(end.indices().is_empty());
        assert_eq!(end.focus, 2);
    }
}
