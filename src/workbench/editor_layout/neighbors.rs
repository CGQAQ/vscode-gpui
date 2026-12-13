//! Match shared edges of the laid-out editor groups, including across a wrap.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub(in crate::workbench) fn positive(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }

    pub(in crate::workbench) fn stacked(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    pub(in crate::workbench) fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
}

#[derive(Clone, Copy)]
struct GroupBounds {
    start: [f32; 2],
    end: [f32; 2],
}

impl GroupBounds {
    fn edge(self, direction: Direction) -> f32 {
        let axis = usize::from(direction.stacked());
        if direction.positive() {
            self.end[axis]
        } else {
            self.start[axis]
        }
    }
}

impl Layout {
    /// Group indices follow leaf order. Supply recent group indices newest first.
    /// Only the outer boundary wraps, preserving the source's perpendicular span.
    pub(in crate::workbench) fn directional_neighbor(
        &self,
        group: usize,
        extent: [f32; 2],
        direction: Direction,
        wrap: bool,
        recent_groups: &[usize],
    ) -> Option<usize> {
        let end = extent.map(f32::round);
        if end.iter().any(|v| !v.is_finite() || *v <= 0.) {
            return None;
        }
        let root = GroupBounds {
            start: [0.; 2],
            end,
        };
        let mut boxes = Vec::with_capacity(self.count());
        self.group_bounds(root, &mut boxes);
        let source = *boxes.get(group)?;
        let opposite = direction.opposite();
        let mut edge = source.edge(direction);
        if wrap && edge == root.edge(direction) {
            edge = root.edge(opposite);
        }
        let cross = 1 - usize::from(direction.stacked());
        let adjacent = |other: &GroupBounds| {
            other.edge(opposite) == edge
                && source.start[cross] < other.end[cross]
                && other.start[cross] < source.end[cross]
        };
        recent_groups
            .iter()
            .copied()
            .find(|&i| boxes.get(i).is_some_and(adjacent))
            .or_else(|| boxes.iter().position(adjacent))
    }

    fn group_bounds(&self, bounds: GroupBounds, boxes: &mut Vec<GroupBounds>) {
        let Self::Split {
            stacked, children, ..
        } = self
        else {
            boxes.push(bounds);
            return;
        };
        let axis = usize::from(*stacked);
        let length = bounds.end[axis] - bounds.start[axis];
        // Use the same rounded, minimum-constrained split as getEditorLayout.
        // Both sides share the exact boundary so no epsilon matching is needed.
        let cut = bounds.start[axis] + (length * self.split_fraction(length)).round();
        let mut first = bounds;
        let mut second = bounds;
        first.end[axis] = cut;
        second.start[axis] = cut;
        children[0].group_bounds(first, boxes);
        children[1].group_bounds(second, boxes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;
    use Layout::Leaf;

    const SIZE: [f32; 2] = [1200., 800.];

    fn split(stacked: bool, fraction: f32, a: Layout, b: Layout) -> Layout {
        Layout::Split {
            stacked,
            fraction,
            children: Box::new([a, b]),
        }
    }

    #[test]
    fn strict_intersection_excludes_diagonal_groups_even_when_recent() {
        let rows = split(true, 0.5, Leaf, Leaf);
        let grid = split(false, 0.5, rows.clone(), rows);
        for (from, direction, to) in [
            (0, Right, 2),
            (0, Down, 1),
            (3, Left, 1),
            (3, Up, 2),
            (0, Left, 2),
            (0, Up, 1),
            (3, Right, 1),
            (3, Down, 2),
        ] {
            assert_eq!(
                grid.directional_neighbor(from, SIZE, direction, true, &[3, 0]),
                Some(to)
            );
        }
    }

    #[test]
    fn partial_edges_prefer_group_history_then_grid_order() {
        let left = split(true, 0.75, Leaf, Leaf);
        let right = split(true, 0.25, Leaf, Leaf);
        let grid = split(false, 0.5, left, right);
        assert_eq!(
            grid.directional_neighbor(0, SIZE, Right, false, &[3, 2]),
            Some(3)
        );
        assert_eq!(
            grid.directional_neighbor(0, SIZE, Right, false, &[5, 1]),
            Some(2)
        );
        assert_eq!(
            grid.directional_neighbor(1, SIZE, Right, false, &[2, 3]),
            Some(3)
        );
        assert_eq!(
            grid.directional_neighbor(0, SIZE, Left, true, &[3, 2]),
            Some(3)
        );
    }

    #[test]
    fn wrap_only_at_outer_edge_and_can_return_to_source() {
        let grid = split(false, 0.5, Leaf, split(false, 0.5, Leaf, Leaf));
        assert_eq!(
            grid.directional_neighbor(0, SIZE, Right, true, &[2]),
            Some(1)
        );
        assert_eq!(grid.directional_neighbor(2, SIZE, Right, false, &[]), None);
        assert_eq!(
            grid.directional_neighbor(2, SIZE, Right, true, &[]),
            Some(0)
        );
        assert_eq!(grid.directional_neighbor(1, SIZE, Up, true, &[]), Some(1));
        assert_eq!(grid.directional_neighbor(1, SIZE, Up, false, &[]), None);
        assert_eq!(grid.directional_neighbor(3, SIZE, Down, true, &[]), None);
    }

    #[test]
    fn minimum_sizes_align_dividers_that_have_different_raw_fractions() {
        let left = split(true, 0.1, Leaf, Leaf);
        let right = split(true, 0.2, Leaf, Leaf);
        let grid = split(false, 0.5, left, right);
        assert_eq!(
            grid.directional_neighbor(1, [800., 300.], Right, false, &[2]),
            Some(3)
        );
        assert_eq!(
            grid.directional_neighbor(1, SIZE, Right, false, &[2]),
            Some(2)
        );
    }
}
