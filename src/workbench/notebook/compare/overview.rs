//! The ruler beside the cells: where the changes are, and which part of the
//! notebooks is on the screen.
use super::*;
use crate::theme;
use gpui::{Bounds, Div, Rgba, canvas, div, fill, point, prelude::*, rgba, size};
use gpui_kit::base::{Scrollbar, ScrollbarMode};

pub(super) const SETTING: &str = "notebook.diff.overviewRuler";
pub(super) const WIDTH: f32 = 30.;
const LANE: f32 = WIDTH / 2.;
/// The least height of the slider.
const LEAST: f32 = 20.;

/// The side of a change, where it begins and how high it is.
type Mark = (usize, f32, f32);

/// `rows` have their height and the sides on which they changed.
fn marks(rows: impl Iterator<Item = (f32, [bool; 2])> + Clone, height: f32) -> Vec<Mark> {
    let all: f32 = rows.clone().map(|row| row.0).sum();
    let mut top = 0.;
    let mut marks = vec![];
    for (own, changed) in rows.filter(|_| all > 0.) {
        let share = (own / all * height).round();
        let sides = (0..2).filter(|side| changed[*side]);
        marks.extend(sides.map(|side| (side, top, share)));
        top += share;
    }
    marks
}

/// How high the rows are. The list tells it only for those below its top.
fn heights(list: &ListState) -> Vec<f32> {
    let top = list.logical_scroll_top();
    list.scroll_to(ListOffset::default());
    let bounds = (0..list.item_count()).map(|ix| list.bounds_for_item(ix));
    let heights = bounds.map(|row| row.map_or(0., |row| row.size.height.into()));
    let heights = heights.collect();
    list.scroll_to(top);
    heights
}

/// The color of the changes on a side, twice as strong as behind their text.
fn color(side: usize, cx: &App) -> Rgba {
    let kind = ["removed", "inserted"][side];
    let own = format!("diffEditorOverview.{kind}Foreground");
    let named = theme::ink(cx, &own, 0, 0);
    if named != 0 {
        return rgba(named);
    }
    let usual = [(0xff000033, 0xff000033), (0x9ccc2c33, 0x9ccc2c40)][side];
    let text = format!("diffEditor.{kind}TextBackground");
    let text = theme::ink(cx, &text, usual.0, usual.1);
    rgba(text & !0xff | ((text & 0xff) * 2).min(0xff))
}

impl Shown {
    /// The sides on which a row changed.
    fn sides(&self, row: &Row) -> [bool; 2] {
        match row {
            Row::Metadata => [self.metadata.changed; 2],
            Row::Hidden(_) => [false; 2],
            Row::Cell(index) => match self.pairs[*index].kind {
                Kind::Unchanged => [false; 2],
                Kind::Modified => [true; 2],
                Kind::Delete => [true, false],
                Kind::Insert => [false, true],
            },
        }
    }
}

impl Cells {
    /// The ruler is the scroll bar too.
    pub(super) fn ruler(&self, cx: &App) -> Div {
        let list = self.list.state.clone();
        let rows = self.list.rows.borrow();
        let sides = (self.shown.as_ref()).map(|shown| rows.iter().map(|row| shown.sides(row)));
        let sides: Vec<_> = sides.into_iter().flatten().collect();
        let colors = [0, 1].map(|side| color(side, cx));
        let draw = canvas(
            move |area, _, _| {
                let rows = heights(&list).into_iter().zip(sides);
                marks(rows, area.size.height.into())
            },
            move |area: Bounds<_>, marks, w, _| {
                for (side, top, height) in marks {
                    let at = area.origin + point(px(LANE * side as f32), px(top));
                    let mark = Bounds::new(at, size(px(LANE), px(height)));
                    w.paint_quad(fill(mark, colors[side]));
                }
            },
        );
        let ruler = div();
        #[cfg(feature = "smoke")]
        let ruler = ruler.child(probe::mark("overview", None));
        ruler
            .relative()
            .flex_shrink_0()
            .w(px(WIDTH))
            .h_full()
            .overflow_hidden()
            .child(draw.absolute().size_full())
            .child(slider(&self.list.state, cx))
    }
}

fn slider(list: &ListState, cx: &App) -> Scrollbar {
    let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
    let rest = color("scrollbarSlider.background", 0x79797966, 0x64646466);
    let hover = color("scrollbarSlider.hoverBackground", 0x646464b3, 0x646464b3);
    let active = color("scrollbarSlider.activeBackground", 0xbfbfbf66, 0x00000099);
    let clear = gpui::transparent_black();
    Scrollbar::vertical(list)
        .id("compared-overview")
        .viewport_from_layout()
        .mode(ScrollbarMode::Always)
        .styles(|styles| {
            styles
                .track(|track| track.width(px(WIDTH)).bg(clear))
                .track_hover(|track| track.bg(clear))
                .track_active(|track| track.bg(clear).border_color(clear))
                .thumb(|thumb| {
                    let thumb = thumb.bg(rest).width(px(WIDTH)).inset(px(0.));
                    thumb.radius(px(0.)).min_length(px(LEAST))
                })
                .thumb_hover(|thumb| thumb.bg(hover).width(px(WIDTH)).inset(px(0.)))
                .thumb_active(|thumb| thumb.bg(active).width(px(WIDTH)).inset(px(0.)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_share_the_height_by_the_rows() {
        let rows = [
            (100., [true; 2]),
            (300., [false; 2]),
            (50., [false, true]),
            (50., [true, false]),
        ];
        let found = marks(rows.into_iter(), 100.);
        let changed = [(0, 0., 20.), (1, 0., 20.), (1, 80., 10.), (0, 90., 10.)];
        assert_eq!(found, changed);
        // Nothing has a height before the first frame.
        assert!(marks([(0., [true; 2])].into_iter(), 100.).is_empty());
        assert!(marks([].into_iter(), 100.).is_empty());
    }
}
