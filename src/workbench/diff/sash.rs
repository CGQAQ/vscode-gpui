//! The line between the two sides, which the mouse can drag.
use super::{line::Style, *};
use crate::workbench::Resize;
use gpui::{MouseDownEvent, Window, relative};
use std::collections::HashMap;

/// The least width of a side.
const LEAST: Pixels = px(100.);

/// The group of the tab, and whether the tab has several files.
type Pane = (u64, bool);

/// Where the line is in the tabs of each group, if the user moved it.
#[derive(Default)]
pub(in crate::workbench) struct Splits(HashMap<Pane, f32>);

impl Splits {
    pub(super) fn get(&self, pane: Pane) -> Option<f32> {
        self.0.get(&pane).copied()
    }

    fn set(&mut self, pane: Pane, ratio: Option<f32>) {
        match ratio {
            Some(ratio) => self.0.insert(pane, ratio),
            None => self.0.remove(&pane),
        };
    }
}

#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    version: u64,
    pane: Pane,
    /// Where the pointer took the line.
    offset: Pixels,
}

/// The left edge of the line, for the part of the width that the original has.
pub(super) fn middle(ratio: Option<f32>, width: Pixels) -> Pixels {
    match ratio {
        Some(ratio) if width > LEAST * 2. => (width * ratio).clamp(LEAST, width - LEAST),
        _ => (width - px(1.)) / 2.,
    }
}

impl State {
    pub(super) fn middle(&self) -> Pixels {
        middle(self.split.get(), self.width.get())
    }

    /// What the rows need to know. Without space for two sides both are equal.
    pub(super) fn ratio(&self) -> Option<f32> {
        self.split.get().filter(|_| self.width.get() > LEAST * 2.)
    }
}

impl Style {
    /// The width of the texts and their numbers in both sides.
    pub fn halves(&self, width: Pixels) -> [Pixels; 2] {
        let middle = middle(self.split, width);
        [middle, width - middle - px(1.)]
    }

    /// The width without the arrows of moved code.
    pub fn panes(&self, width: Pixels) -> [Pixels; 2] {
        let [old, new] = self.halves(width);
        [old - self.lanes, new]
    }

    /// Put both sides into a row, with the line between them.
    pub fn columns(&self, row: Div, old: Div, new: Div) -> Div {
        let line = div().w(px(1.)).flex_shrink_0().h_full();
        let old = if self.lanes > px(0.) {
            let lanes = div().w(self.lanes).flex_shrink_0();
            div().flex().h_full().child(old).child(lanes)
        } else {
            old
        };
        row.child(self.share(Side::Old, old))
            .child(line.bg(gpui::rgba(self.inks.middle)))
            .child(self.share(Side::New, new))
    }

    /// Give a side its part of a row.
    pub fn share(&self, side: Side, pane: Div) -> Div {
        match (self.split, side) {
            (None, _) => pane.flex_1().min_w_0(),
            (Some(_), Side::New) => pane.flex_1().min_w(LEAST),
            (Some(ratio), Side::Old) => {
                let pane = pane.flex_grow_0().flex_shrink(1.);
                pane.flex_basis(relative(ratio)).min_w(LEAST)
            }
        }
    }

    /// Something on top of all rows: in the original, at the line between the
    /// sides, and in the modified one.
    pub fn over(&self, old: Div, line: Div, new: Div) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .child(self.share(Side::Old, old))
            .child(line.flex_shrink_0().w(px(1.)).h_full())
            .child(self.share(Side::New, new))
    }
}

impl Workbench {
    /// The line as something to drag, over all rows of a comparison.
    pub(super) fn compared_sash(
        &self,
        diff: &DiffEditor,
        style: &Style,
        pane: Pane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if style.layout != Layout::Split {
            return None;
        }
        let version = diff.version;
        let press = move |app: &mut Self,
                          event: &MouseDownEvent,
                          _: &mut Window,
                          cx: &mut Context<Self>| {
            cx.stop_propagation();
            app.resizing = None;
            if event.click_count == 2 {
                app.split_comparison(version, pane, None);
            } else if let Some(diff) = app.comparison(version) {
                let line = diff.state.origin.get().x + diff.state.middle();
                app.resizing = Some(Resize::Sides(Drag {
                    version,
                    pane,
                    offset: event.position.x - line,
                }));
            }
            cx.notify();
        };
        let sash = self
            .edge(("diff-sash", version as usize), true, press, cx)
            .absolute()
            .top_0()
            .bottom_0()
            .left(px((1. - self.sash_size()) / 2.));
        Some(style.over(div(), div().relative().child(sash), div()))
    }

    pub(in crate::workbench) fn drag_comparison(&mut self, drag: Drag, x: Pixels) {
        let Some(diff) = self.comparison(drag.version) else {
            return;
        };
        let state = &diff.state;
        let line = x - drag.offset - state.origin.get().x;
        let ratio = (line / state.width.get().max(px(1.))).clamp(0., 1.);
        self.split_comparison(drag.version, drag.pane, Some(ratio));
    }

    /// Move the line to its place, or back to the middle.
    fn split_comparison(&mut self, version: u64, pane: Pane, ratio: Option<f32>) {
        self.splits.set(pane, ratio);
        let pages = self.tabs.iter().filter_map(|tab| match tab {
            crate::workbench::Tab::Changes(page) => Some(page),
            _ => None,
        });
        // Alone if the others don't follow.
        if let Some(file) = pages.filter_map(|page| page.list.file_of(version)).next() {
            file.split.set(ratio);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_keep_some_width() {
        let at = |ratio, width: f32| f32::from(middle(ratio, px(width)));
        assert_eq!(at(None, 801.), 400.);
        assert_eq!(at(Some(0.25), 800.), 200.);
        assert_eq!(at(Some(0.), 800.), 100.);
        assert_eq!(at(Some(1.), 800.), 700.);
        // There is no space to move it.
        assert_eq!(at(Some(0.9), 200.), 99.5);
        assert_eq!(at(Some(0.9), 201.), 101.);
    }

    #[test]
    fn a_group_keeps_a_place_for_each_kind_of_tab() {
        let mut splits = Splits::default();
        splits.set((4, false), Some(0.3));
        splits.set((4, true), Some(0.6));
        assert_eq!(splits.get((4, false)), Some(0.3));
        assert_eq!(splits.get((4, true)), Some(0.6));
        assert_eq!(splits.get((5, false)), None);
        splits.set((4, false), None);
        assert_eq!(splits.get((4, false)), None);
        assert_eq!(splits.get((4, true)), Some(0.6));
    }
}
