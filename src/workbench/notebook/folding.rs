//! Headings in Markdown cells start sections, which can be folded. The cell
//! of the heading stays visible.
use super::*;
use std::ops::Range;

/// The section of each heading: from its cell to the next heading that is not
/// lower. A heading alone is no section.
pub(super) fn sections(levels: &[Option<u8>]) -> Vec<Range<usize>> {
    let headings = levels.iter().enumerate();
    headings
        .filter_map(|(start, level)| {
            let level = (*level)?;
            let next = levels[start + 1..]
                .iter()
                .position(|other| other.is_some_and(|other| other <= level));
            let end = next.map_or(levels.len(), |next| start + 1 + next);
            (end > start + 1).then_some(start..end)
        })
        .collect()
}

/// The headings of a section and of those inside it, up to a depth.
fn inside(sections: &[Range<usize>], own: &Range<usize>, depth: usize) -> Vec<usize> {
    let within = |a: &Range<usize>, b: &Range<usize>| a.start >= b.start && a.end <= b.end;
    let inner: Vec<_> = sections
        .iter()
        .filter(|section| within(section, own))
        .collect();
    let deep = |section: &Range<usize>| inner.iter().filter(|other| within(section, other)).count();
    let wanted = inner.iter().filter(|section| deep(section) <= depth.max(1));
    wanted.map(|section| section.start).collect()
}

impl Notebook {
    fn sections(&self) -> Vec<Range<usize>> {
        sections(&self.cells.iter().map(|cell| cell.level).collect::<Vec<_>>())
    }

    fn is_folded(&self, section: &Range<usize>) -> bool {
        self.folded.contains(&self.cells[section.start].handle)
    }

    /// The section that a heading starts, and whether it is folded.
    pub(super) fn section(&self, index: usize) -> Option<(Range<usize>, bool)> {
        self.cells.get(index)?.level?;
        let section = self.sections().into_iter().find(|s| s.start == index)?;
        let folded = self.is_folded(&section);
        Some((section, folded))
    }

    /// The sections by the index of their heading, and whether each is folded.
    pub(super) fn all_sections(&self) -> BTreeMap<usize, (Range<usize>, bool)> {
        let sections = self.sections().into_iter();
        sections
            .map(|section| (section.start, (section.clone(), self.is_folded(&section))))
            .collect()
    }

    /// Which cells are inside folded sections.
    pub(super) fn hidden(&self) -> std::collections::BTreeSet<usize> {
        if self.folded.is_empty() {
            return Default::default();
        }
        let sections = self.sections().into_iter();
        sections
            .filter(|section| self.is_folded(section))
            .flat_map(|section| section.start + 1..section.end)
            .collect()
    }

    /// Where a cell and what is folded below it end.
    pub(super) fn end_of(&self, index: usize) -> usize {
        match self.section(index) {
            Some((section, true)) => section.end,
            _ => index + 1,
        }
    }

    /// The cells with what is folded below them.
    pub(super) fn with_folded(
        &self,
        cells: std::collections::BTreeSet<usize>,
    ) -> std::collections::BTreeSet<usize> {
        let whole = cells
            .into_iter()
            .flat_map(|index| index..self.end_of(index));
        whole.filter(|&index| index < self.cells.len()).collect()
    }

    /// The nearest visible cell in one direction.
    pub(super) fn neighbor(&self, index: usize, down: bool) -> Option<usize> {
        let hidden = self.hidden();
        if down {
            (index + 1..self.cells.len()).find(|index| !hidden.contains(index))
        } else {
            (0..index).rev().find(|index| !hidden.contains(index))
        }
    }

    /// Fold or unfold the innermost section around a cell. This gives the
    /// index of its heading if anything changed.
    pub(super) fn fold(&mut self, index: usize, fold: bool) -> Option<usize> {
        let sections = self.sections().into_iter().rev();
        let section = { sections }.find(|section| section.contains(&index))?;
        if self.is_folded(&section) == fold {
            return None;
        }
        let handle = self.cells[section.start].handle;
        if fold {
            self.folded.insert(handle);
        } else {
            self.folded.remove(&handle);
        }
        Some(section.start)
    }

    /// Fold or unfold the section of a heading. As in VS Code, a lower heading
    /// takes more of the sections inside with it.
    pub(super) fn fold_down(&mut self, index: usize, fold: bool) {
        let sections = self.sections();
        let Some(own) = sections.iter().find(|section| section.start == index) else {
            return;
        };
        let level = self.cells[index].level.map_or(1, usize::from);
        for start in inside(&sections, own, level) {
            let handle = self.cells[start].handle;
            if fold {
                self.folded.insert(handle);
            } else {
                self.folded.remove(&handle);
            }
        }
    }

    /// The cells that are inside folded sections.
    pub(super) fn hidden_cells(&self) -> Vec<u64> {
        let hidden = self.hidden().into_iter();
        hidden.map(|index| self.cells[index].handle).collect()
    }

    /// Unfold what hides a selected cell since a change of the cells.
    pub(super) fn show_selected(&mut self, hidden: &[u64]) {
        for index in self.selection.indices() {
            if !hidden.contains(&self.cells[index].handle) {
                self.unfold_to(index);
            }
        }
    }

    /// Unfold what hides a cell.
    pub(super) fn unfold_to(&mut self, index: usize) {
        for section in self.sections() {
            if section.start < index && section.contains(&index) {
                self.folded.remove(&self.cells[section.start].handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_has_others_inside_up_to_a_depth() {
        let levels = [2, 0, 3, 0, 4, 0, 5, 0, 2, 0].map(|level| (level > 0).then_some(level));
        let sections = sections(&levels);
        let of = |ix: usize, depth| inside(&sections, &sections[ix], depth);
        assert_eq!(of(0, 1), [0]);
        assert_eq!(of(0, 2), [0, 2]);
        assert_eq!(of(0, 3), [0, 2, 4]);
        assert_eq!(of(1, 9), [2, 4, 6]);
        assert_eq!(of(4, 2), [8]);
    }

    #[test]
    fn sections_end_at_the_next_heading_that_is_not_lower() {
        let levels = [Some(1), None, Some(2), None, Some(2), Some(1), None];
        assert_eq!(sections(&levels), [0..5, 2..4, 5..7]);
        assert_eq!(sections(&[None, Some(3)]).len(), 0);
        assert_eq!(sections(&[]).len(), 0);
    }
}
