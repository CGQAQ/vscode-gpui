//! How many rows the lines of the editors take when they wrap.
use super::*;
use align::Rules;
use std::ops::Range;

/// The rows before each line of an editor, and all of them at the end. Nothing
/// for an editor in which every line has one row.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Heights([Option<Rc<[usize]>>; 4]);

impl Heights {
    /// What the editors have now. One that has no rows yet stays as it was.
    pub fn read(&self, editors: &panes::Editors, cx: &gpui::App) -> Self {
        Self(std::array::from_fn(|ix| {
            let state = editors[ix].read(cx);
            let map = state.display_map();
            let lines = map.buffer_line_count();
            if map.wrap_row_count() == 0 || lines != state.text().lines_len() {
                return self.0[ix].clone();
            }
            (map.wrap_row_count() != lines).then(|| {
                let mut sum = 0;
                let next = |line| {
                    sum += map.visible_wrap_row_count_for_buffer_line(line);
                    sum
                };
                std::iter::once(0).chain((0..lines).map(next)).collect()
            })
        }))
    }

    #[cfg(test)]
    pub fn new(rows: [Option<&[usize]>; 4]) -> Self {
        Self(rows.map(|rows| {
            let mut sum = 0;
            let next = |rows: &usize| {
                sum += rows;
                sum
            };
            Some(std::iter::once(0).chain(rows?.iter().map(next)).collect())
        }))
    }

    /// The rows above a line. Lines after the end of the text have one each.
    pub fn before(&self, editor: usize, line: usize) -> usize {
        let Some(rows) = &self.0[editor] else {
            return line;
        };
        let last = rows.len() - 1;
        rows[line.min(last)] + line.saturating_sub(last)
    }

    fn of(&self, editor: usize, line: usize) -> usize {
        self.before(editor, line + 1) - self.before(editor, line)
    }

    /// The lines of the base that take more rows in one editor than in
    /// another one beside it. The others have these lines too, but at other
    /// places.
    pub fn uneven(
        &self,
        lines: Range<usize>,
        moved: [isize; 3],
        rules: Rules,
    ) -> impl Iterator<Item = [usize; 4]> {
        let wraps = self.0.iter().any(Option::is_some);
        let lines = if wraps { lines } else { 0..0 };
        lines.filter_map(move |line| {
            let place = |editor: usize| match moved.get(editor) {
                Some(by) => line.saturating_add_signed(*by),
                None => line,
            };
            let places: [usize; 4] = std::array::from_fn(place);
            let first = self.of(0, places[0]);
            let same = (1..4)
                .filter(|&editor| rules.joins(0, editor))
                .all(|editor| self.of(editor, places[editor]) == first);
            (!same).then_some(places)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_editors_beside_each_other_count() {
        let heights = Heights::new([Some(&[1, 3, 1]), Some(&[1, 3, 1]), Some(&[1, 1, 2]), None]);
        assert_eq!((heights.before(0, 2), heights.before(3, 2)), (4, 2));
        assert_eq!((heights.before(0, 3), heights.before(0, 5)), (5, 7));
        let mut rules = Rules::default();
        let lines = |heights: &Heights, rules, moved| -> Vec<_> {
            heights.uneven(0..3, moved, rules).collect()
        };
        assert!(lines(&heights, rules, [0; 3]).is_empty());
        rules.result = true;
        assert_eq!(lines(&heights, rules, [0; 3]), [[1; 4], [2; 4]]);
        // The result has one more line at its start.
        assert_eq!(lines(&heights, rules, [0, 0, 1]), [[1, 1, 2, 1]]);
        assert!(lines(&Heights::default(), rules, [0; 3]).is_empty());
    }
}
