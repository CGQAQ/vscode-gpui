//! Resize the nearest horizontal and vertical split around the active group.
//! Consecutive splits on the same axis represent one Code OSS split view.
use super::*;

struct Item {
    end_group: usize,
    size: f32,
    minimum: f32,
}

impl Layout {
    /// Return which axes moved, including a partial step up to a minimum.
    /// The caller can resize the surrounding workbench on unchanged axes.
    pub(in crate::workbench) fn resize_group(
        &mut self,
        group: usize,
        extent: [f32; 2],
        delta: [f32; 2],
    ) -> [bool; 2] {
        if group >= self.count() {
            return [false; 2];
        }
        std::array::from_fn(|axis| {
            let length = extent[axis].round();
            let step = delta[axis].round();
            length.is_finite()
                && length > 0.
                && step.is_finite()
                && step != 0.
                && self
                    .resize_axis(group, axis == 1, length, step, false)
                    .unwrap_or(false)
        })
    }

    fn child_lengths(&self, stacked: bool, length: f32) -> [f32; 2] {
        if matches!(self, Self::Split { stacked: s, .. } if *s == stacked) {
            let first = (length * self.split_fraction(length)).round();
            [first, length - first]
        } else {
            [length; 2]
        }
    }

    // None means this path has no split on the requested axis. A blocked
    // inner split returns Some(false) so we don't resize an unrelated ancestor.
    fn resize_axis(
        &mut self,
        group: usize,
        stacked: bool,
        length: f32,
        step: f32,
        same_parent: bool,
    ) -> Option<bool> {
        let lengths = self.child_lengths(stacked, length);
        let Self::Split {
            stacked: axis,
            children,
            ..
        } = self
        else {
            return None;
        };
        let same = *axis == stacked;
        let count = children[0].count();
        let side = usize::from(group >= count);
        let inner =
            children[side].resize_axis(group - side * count, stacked, lengths[side], step, same);
        if inner.is_some() || !same || same_parent {
            return inner;
        }
        if length <= self.minimum()[usize::from(stacked)] {
            return Some(false);
        }

        let mut items = Vec::new();
        self.measure_items(stacked, length, &mut items);
        let target = items.partition_point(|item| item.end_group <= group);
        let selected = &items[target];
        let change = step.clamp(selected.minimum - selected.size, length - selected.size);
        let mut remaining = change;
        // SplitView.relayout gives the last sibling first priority, skipping
        // the requested item and moving backward when a minimum is reached.
        for (index, item) in items.iter_mut().enumerate().rev() {
            if remaining == 0. {
                break;
            }
            if index != target {
                let transfer = remaining.min(item.size - item.minimum);
                item.size -= transfer;
                remaining -= transfer;
            }
        }
        if change == remaining {
            return Some(false);
        }
        items[target].size += change - remaining;
        self.apply_sizes(stacked, &mut items.iter());
        Some(true)
    }

    fn measure_items(&self, stacked: bool, length: f32, items: &mut Vec<Item>) {
        if let Self::Split {
            stacked: axis,
            children,
            ..
        } = self
            && *axis == stacked
        {
            let [first, second] = self.child_lengths(stacked, length);
            children[0].measure_items(stacked, first, items);
            children[1].measure_items(stacked, second, items);
        } else {
            items.push(Item {
                end_group: items.last().map_or(0, |item| item.end_group) + self.count(),
                size: length,
                minimum: self.minimum()[usize::from(stacked)],
            });
        }
    }

    // Recombine logical siblings without changing the tree or any other axis.
    fn apply_sizes(&mut self, stacked: bool, items: &mut std::slice::Iter<'_, Item>) -> f32 {
        if let Self::Split {
            stacked: axis,
            children,
            fraction,
        } = self
            && *axis == stacked
        {
            let first = children[0].apply_sizes(stacked, items);
            let total = first + children[1].apply_sizes(stacked, items);
            *fraction = first / total;
            total
        } else {
            items.next().expect("one size per logical sibling").size
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Layout::Leaf;

    fn split(stacked: bool, fraction: f32, a: Layout, b: Layout) -> Layout {
        Layout::Split {
            stacked,
            fraction,
            children: Box::new([a, b]),
        }
    }

    fn columns() -> Layout {
        split(false, 1. / 3., Leaf, split(false, 0.5, Leaf, Leaf))
    }

    fn sizes(layout: &Layout, extent: [f32; 2]) -> Vec<[f32; 2]> {
        let Layout::Split {
            stacked, children, ..
        } = layout
        else {
            return vec![extent];
        };
        let axis = usize::from(*stacked);
        let mut first = extent;
        let mut second = extent;
        first[axis] = (extent[axis] * layout.split_fraction(extent[axis])).round();
        second[axis] -= first[axis];
        let mut result = sizes(&children[0], first);
        result.extend(sizes(&children[1], second));
        result
    }

    #[test]
    fn three_columns_redistribute_from_the_far_edge() {
        let extent = [900., 500.];
        for (group, step, expected) in [
            (0, 60., [360., 300., 240.]),
            (1, 60., [300., 360., 240.]),
            (2, 60., [300., 240., 360.]),
            (2, -60., [300., 360., 240.]),
        ] {
            let mut layout = columns();
            assert_eq!(
                layout.resize_group(group, extent, [step, 60.]),
                [true, false]
            );
            assert_eq!(sizes(&layout, extent), expected.map(|width| [width, 500.]));
        }
    }

    #[test]
    fn partial_step_uses_remaining_space_then_falls_back() {
        let mut layout = columns();
        let extent = [600., 300.];
        assert_eq!(layout.resize_group(1, extent, [60., 0.]), [true, false]);
        assert_eq!(
            sizes(&layout, extent),
            [[190., 300.], [220., 300.], [190., 300.]]
        );
        let full = layout.clone();
        assert_eq!(layout.resize_group(1, extent, [60., 0.]), [false; 2]);
        assert_eq!(layout.resize_group(0, extent, [-60., 0.]), [false; 2]);
        assert_eq!(layout.resize_group(0, [450., 300.], [60.; 2]), [false; 2]);
        assert_eq!(layout, full);
    }

    #[test]
    fn mixed_axes_resize_the_selected_row_and_its_column() {
        let mut layout = split(false, 0.5, Leaf, split(true, 0.5, Leaf, Leaf));
        let extent = [900., 600.];
        assert_eq!(layout.resize_group(2, extent, [60., -60.]), [true; 2]);
        assert_eq!(
            sizes(&layout, extent),
            [[390., 600.], [510., 360.], [510., 240.]]
        );
        assert_eq!(layout.resize_group(1, extent, [0., 300.]), [false, true]);
        assert_eq!(sizes(&layout, extent)[2], [510., 110.]);
        assert_eq!(layout.resize_group(0, extent, [0., 60.]), [false; 2]);
    }

    #[test]
    fn blocked_inner_split_does_not_steal_width_from_outer_column() {
        let nested = split(false, 0.5, Leaf, Leaf);
        let mut layout = split(false, 0.5, Leaf, split(true, 0.5, Leaf, nested));
        let extent = [800., 600.];
        assert_eq!(layout.resize_group(2, extent, [60., 0.]), [true, false]);
        assert_eq!(layout.resize_group(2, extent, [60., 0.]), [false; 2]);
        assert_eq!(
            sizes(&layout, extent),
            [[400., 600.], [400., 300.], [210., 300.], [190., 300.]]
        );
        assert_eq!(layout.resize_group(4, extent, [60.; 2]), [false; 2]);
        assert_eq!(Leaf.resize_group(0, extent, [60.; 2]), [false; 2]);
    }
}
