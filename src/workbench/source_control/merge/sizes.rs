//! How much room each editor of a merge has. The mouse drags the edges
//! between them, and a double click makes them equal.
use super::*;
use crate::workbench::Resize;
use gpui::{Bounds, MouseDownEvent, Pixels, Point, Stateful, prelude::*, px, relative};

/// The least width and height of an editor, with its title.
const LEAST: [f32; 2] = [220., 70.];

/// The parts that the user has chosen, from the left and from the top. Another
/// arrangement of the editors starts without them.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Sizes {
    columns: Option<[f32; 3]>,
    rows: Option<[f32; 3]>,
}

/// Whether editors are beside each other or one above the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Axis {
    Columns,
    Rows,
}

impl Sizes {
    fn get(&self, axis: Axis) -> Option<[f32; 3]> {
        match axis {
            Axis::Columns => self.columns,
            Axis::Rows => self.rows,
        }
    }

    fn set(&mut self, axis: Axis, sizes: &[f32]) {
        let sum = sizes.iter().sum::<f32>();
        let part = |ix: usize| sizes.get(ix).map_or(0., |size| size / sum);
        let parts = Some(std::array::from_fn(part));
        match axis {
            Axis::Columns => self.columns = parts,
            Axis::Rows => self.rows = parts,
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    key: u64,
    axis: Axis,
    edge: usize,
    /// The sizes when the mouse was pressed, and where that was.
    start: [f32; 3],
    from: Point<Pixels>,
}

fn along(axis: Axis, x: Pixels, y: Pixels) -> f32 {
    f32::from(match axis {
        Axis::Columns => x,
        Axis::Rows => y,
    })
}

/// The size of each part of a length. None gets less than the least one if
/// there is room for that.
fn fit(parts: &[f32], length: f32, least: f32) -> Vec<f32> {
    let least = least.min(length / parts.len() as f32);
    let mut small = vec![false; parts.len()];
    loop {
        let rest = length - least * small.iter().filter(|small| **small).count() as f32;
        let others = parts.iter().zip(&small).filter(|(_, small)| !**small);
        let sum = others.map(|(part, _)| part).sum::<f32>();
        let size = |ix: usize| match small[ix] {
            true => least,
            false => rest * parts[ix] / sum,
        };
        let sizes: Vec<_> = (0..parts.len()).map(size).collect();
        let next = (0..parts.len()).find(|&ix| !small[ix] && sizes[ix] < least - 0.01);
        match next {
            Some(ix) => small[ix] = true,
            None => return sizes,
        }
    }
}

/// Move an edge. The part at the side it moves to gets smaller, and then those
/// behind it.
fn moved(sizes: &[f32], edge: usize, by: f32, least: f32) -> Vec<f32> {
    let mut sizes = sizes.to_vec();
    let (grows, others): (_, Vec<_>) = if by > 0. {
        (edge, (edge + 1..sizes.len()).collect())
    } else {
        (edge + 1, (0..=edge).rev().collect())
    };
    let mut left = by.abs();
    for ix in others {
        let part = left.min((sizes[ix] - least).max(0.));
        sizes[ix] -= part;
        sizes[grows] += part;
        left -= part;
    }
    sizes
}

impl Layout {
    /// The parts that VS Code starts with.
    fn first_parts(self, axis: Axis) -> Vec<f32> {
        match axis {
            Axis::Columns if self.columns || self.center() => vec![1.; 3],
            Axis::Columns => vec![1.; 2],
            Axis::Rows if self.columns && self.show_base => vec![0.4, 0.6],
            Axis::Rows if self.columns => vec![1.],
            Axis::Rows if self.show_base && self.base_at_top => vec![38., 38., 62.],
            Axis::Rows => vec![38., 62.],
        }
    }

    /// The parts of the whole that the editors have in a room.
    pub fn parts(self, axis: Axis, room: Bounds<Pixels>) -> Vec<f32> {
        let first = self.first_parts(axis);
        let own = self.sizes.get(axis);
        let own = own.map(|parts| parts[..first.len()].to_vec());
        let own = own.filter(|parts| parts.iter().all(|part| part.is_finite() && *part > 0.));
        let parts = own.unwrap_or(first);
        let length = along(axis, room.size.width, room.size.height);
        let sizes = match length > 0. {
            true => fit(&parts, length, LEAST[axis as usize]),
            false => parts,
        };
        let sum = sizes.iter().sum::<f32>();
        sizes.into_iter().map(|size| size / sum).collect()
    }
}

impl MergeEditor {
    pub(super) fn parts(&self, axis: Axis) -> Vec<f32> {
        self.layout.parts(axis, self.panes.area.get())
    }

    /// The width that the result had in the last frame.
    pub(in crate::workbench) fn result_width(&self, cx: &gpui::App) -> Option<f32> {
        self.width_of(RESULT, cx)
    }

    pub(super) fn width_of(&self, ix: usize, cx: &gpui::App) -> Option<f32> {
        let width = self.panes.editors[ix].read(cx).input_bounds().size.width;
        (width > px(0.)).then(|| f32::from(width))
    }
}

impl Workbench {
    /// The edges between the editors beside or above each other.
    pub(super) fn merge_edges(
        &self,
        merge: &MergeEditor,
        axis: Axis,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<gpui::Div>> {
        let key = merge.key();
        let parts = merge.parts(axis);
        let half = px(-self.sash_size() / 2.);
        let mut at = 0.;
        let edges = parts.iter().take(parts.len() - 1).enumerate();
        edges
            .map(|(edge, part)| {
                at += part;
                let press = move |app: &mut Self,
                                  event: &MouseDownEvent,
                                  _: &mut Window,
                                  cx: &mut Context<Self>| {
                    cx.stop_propagation();
                    app.press_merge_edge(key, axis, edge, event, cx);
                };
                let upright = axis == Axis::Columns;
                let own = edge * 2 + usize::from(upright);
                let id = (key as usize).wrapping_mul(8).wrapping_add(own);
                let sash = (self.edge(("merge-sash", id), upright, press, cx)).absolute();
                match axis {
                    Axis::Columns => sash.top_0().bottom_0().left(relative(at)).ml(half),
                    Axis::Rows => sash.left_0().right_0().top(relative(at)).mt(half),
                }
            })
            .collect()
    }

    fn press_merge_edge(
        &mut self,
        key: u64,
        axis: Axis,
        edge: usize,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.resizing = None;
        let Some(merge) = self.git_merges.get(&key) else {
            return;
        };
        let parts = merge.parts(axis);
        if event.click_count == 2 {
            self.size_merges(axis, &vec![1.; parts.len()]);
            return self.keep_merge_sizes(cx);
        }
        let size = merge.panes.area.get().size;
        let length = along(axis, size.width, size.height);
        self.resizing = Some(Resize::Merge(Drag {
            key,
            axis,
            edge,
            start: std::array::from_fn(|ix| parts.get(ix).map_or(0., |part| part * length)),
            from: event.position,
        }));
        cx.notify();
    }

    pub(in crate::workbench) fn drag_merge(&mut self, drag: Drag, at: Point<Pixels>) {
        let Some(merge) = self.git_merges.get(&drag.key) else {
            return;
        };
        let count = merge.layout.first_parts(drag.axis).len();
        if drag.edge + 1 >= count {
            return;
        }
        let by = at - drag.from;
        let by = along(drag.axis, by.x, by.y);
        let start = &drag.start[..count];
        let least = LEAST[drag.axis as usize].min(start.iter().sum::<f32>() / count as f32);
        self.size_merges(drag.axis, &moved(start, drag.edge, by, least));
    }

    /// All merges look the same.
    fn size_merges(&mut self, axis: Axis, sizes: &[f32]) {
        for merge in self.git_merges.values_mut() {
            merge.layout.sizes.set(axis, sizes);
        }
    }

    /// The mouse has left an edge where it is now.
    pub(in crate::workbench) fn keep_merge_sizes(&mut self, cx: &mut Context<Self>) {
        let layout = self.git_merges.values().next().map(|merge| merge.layout);
        if let Some(layout) = layout {
            self.keep_merge_layout(layout, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    fn room(width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)))
    }

    fn close(parts: &[f32], wanted: &[f32]) {
        let near = parts.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.001);
        assert!(near && parts.len() == wanted.len(), "{parts:?} {wanted:?}");
    }

    #[test]
    fn the_editors_start_with_the_sizes_of_vs_code() {
        let room = room(1200., 1000.);
        let mixed = Layout::default();
        close(&mixed.parts(Axis::Rows, room), &[0.38, 0.62]);
        close(&mixed.parts(Axis::Columns, room), &[0.5, 0.5]);
        let top = mixed.after(commands::BASE_TOP);
        let part = 38. / 138.;
        close(&top.parts(Axis::Rows, room), &[part, part, 62. / 138.]);
        assert_eq!(top.parts(Axis::Columns, room).len(), 2);
        let center = mixed.after(commands::BASE_CENTER);
        assert_eq!(center.parts(Axis::Columns, room).len(), 3);
        assert_eq!(center.parts(Axis::Rows, room).len(), 2);
        let columns = top.after(commands::COLUMNS);
        close(&columns.parts(Axis::Rows, room), &[0.4, 0.6]);
        assert_eq!(columns.parts(Axis::Columns, room).len(), 3);
        close(
            &columns.after(commands::BASE).parts(Axis::Rows, room),
            &[1.],
        );
    }

    #[test]
    fn another_arrangement_starts_anew() {
        let mut layout = Layout::default();
        layout.sizes.set(Axis::Rows, &[300., 100.]);
        layout.sizes.set(Axis::Columns, &[100., 300.]);
        let room = room(1200., 1000.);
        close(&layout.parts(Axis::Rows, room), &[0.75, 0.25]);
        close(&layout.parts(Axis::Columns, room), &[0.25, 0.75]);
        let same = layout.after(commands::ALL_CHANGES);
        assert_eq!(same.sizes, layout.sizes);
        assert_eq!(layout.after(commands::MIXED).sizes, layout.sizes);
        assert_eq!(layout.after(commands::BASE_TOP).sizes, Sizes::default());
        assert_eq!(layout.after(commands::COLUMNS).sizes, Sizes::default());
        // Nobody can drag an edge to such places.
        layout.sizes.rows = Some([0., f32::NAN, 1.]);
        close(&layout.parts(Axis::Rows, room), &[0.38, 0.62]);
    }

    #[test]
    fn every_editor_keeps_some_room() {
        close(&fit(&[0.1, 0.9], 1000., 220.), &[220., 780.]);
        close(&fit(&[0.1, 0.1, 0.8], 1000., 220.), &[220., 220., 560.]);
        close(&fit(&[0.3, 0.05, 0.65], 700., 220.), &[220., 220., 260.]);
        // There is less than all of them need.
        close(&fit(&[0.1, 0.9], 300., 220.), &[150., 150.]);
        close(&fit(&[1.], 300., 220.), &[300.]);
    }

    #[test]
    fn an_edge_pushes_the_next_ones() {
        let sizes = [300., 300., 300.];
        close(&moved(&sizes, 0, 50., 100.), &[350., 250., 300.]);
        close(&moved(&sizes, 0, 250., 100.), &[550., 100., 250.]);
        close(&moved(&sizes, 0, 900., 100.), &[700., 100., 100.]);
        close(&moved(&sizes, 1, -250., 100.), &[250., 100., 550.]);
        close(&moved(&sizes, 1, -900., 100.), &[100., 100., 700.]);
    }
}
