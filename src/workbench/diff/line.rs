//! One row of a comparison: line numbers, signs, and text with its changes.
use super::{
    LINE, Layout, Model, State,
    model::{Row, Side},
    row,
};
use crate::theme::Palette;
use gpui::{
    AnyElement, App, Div, FontId, HighlightStyle, LineFragment, LineWrapper, LineWrapperHandle,
    Pixels, SharedString, StyledText, div, font, pattern_slash, prelude::*, px, rgb, rgba,
};
use std::ops::Range;

pub(super) const TEXT: f32 = 13.;
pub(super) const SIGN: f32 = 20.;

/// Breaks lines at words like the text editors do.
pub(super) struct Wrapper {
    lines: LineWrapperHandle,
    width: Pixels,
    cell: Pixels,
}

impl Wrapper {
    pub fn new(family: SharedString, width: Pixels, cx: &App) -> Self {
        let font = font(family);
        let system = cx.text_system();
        let id: FontId = system.resolve_font(&font);
        let cell = system.layout_width(id, px(TEXT), 'm');
        Self {
            lines: system.line_wrapper(font, px(TEXT)),
            width: width.max(cell * 8.),
            cell,
        }
    }

    /// Whether some line of this many bytes can need a second row.
    pub fn breaks(&self, bytes: usize) -> bool {
        self.cell * bytes as f32 > self.width
    }

    /// The parts of a text and how far each one is indented.
    pub fn parts(&mut self, text: &str) -> Vec<(Range<usize>, usize)> {
        if !self.breaks(text.len()) {
            return vec![(0..text.len(), 0)];
        }
        let blank = text.len() - text.trim_start().len();
        // Deep indentation would leave no space for the text.
        let indent = if self.cell * blank as f32 > self.width / 2. {
            gpui::IndentAdjustment::NoIndent
        } else {
            gpui::IndentAdjustment::SameIndent
        };
        parts(&mut self.lines, text, self.width, indent)
    }
}

fn parts(
    wrapper: &mut LineWrapper,
    text: &str,
    width: Pixels,
    adjustment: gpui::IndentAdjustment,
) -> Vec<(Range<usize>, usize)> {
    let mut parts = Vec::new();
    let (mut start, mut indent) = (0, 0);
    for boundary in wrapper.wrap_line(&[LineFragment::text(text)], width, adjustment) {
        parts.push((start..boundary.ix, indent));
        (start, indent) = (boundary.ix, boundary.next_indent as usize);
    }
    parts.push((start..text.len(), indent));
    parts
}

/// What one pane shows in one row of the list.
struct Shown {
    text: String,
    marks: Vec<Range<usize>>,
    /// The sign and color of a changed line.
    change: Option<(&'static str, u32)>,
    first: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Style {
    pub colors: Palette,
    pub removed: u32,
    pub layout: Layout,
    pub gutter: Pixels,
    /// The numbers of the original in one column can be left out.
    pub old_gutter: Pixels,
    pub x: Pixels,
    pub current: Option<usize>,
    pub indicators: bool,
    pub empty_marks: bool,
    pub wrap: bool,
}

impl Style {
    /// Space for the text of one pane.
    pub fn text_width(&self, width: Pixels) -> Pixels {
        // The buttons that take changes back and the scroll bar are beside it.
        match self.layout {
            Layout::Split => (width - px(1.)) / 2. - self.gutter - px(SIGN + 22.),
            Layout::Unified => width - self.old_gutter - self.gutter - px(SIGN + 36.),
        }
    }

    pub fn max_x(&self, state: &State) -> Pixels {
        if self.wrap {
            return px(0.);
        }
        let model = state.model();
        let columns = model.old.columns.max(model.new.columns);
        let available = match self.layout {
            Layout::Split => state.width.get() / 2. - self.gutter,
            Layout::Unified => state.width.get() - self.old_gutter - self.gutter,
        };
        (px(8. * columns as f32 + 40.) - available).max(px(0.))
    }

    /// Where the pane of the modified text begins.
    pub fn modified_left(&self, width: Pixels) -> Pixels {
        match self.layout {
            Layout::Split => (width + px(1.)) / 2. + self.gutter,
            Layout::Unified => self.old_gutter + self.gutter,
        }
    }

    /// The sides that a row shows in this layout.
    fn sides(&self, item: &Row) -> [Option<usize>; 2] {
        match self.layout {
            Layout::Split => [item.old, item.new],
            Layout::Unified if item.changed && !item.insertion => [item.old, None],
            Layout::Unified => [None, item.new],
        }
    }

    /// Rows of the list that a wrapped line takes.
    pub fn height(&self, model: &Model, index: usize, wrapper: &mut Wrapper) -> usize {
        let item = model.row(index, self.layout);
        let [old, new] = self.sides(&item);
        let mut count = |source: &super::model::Source, line: Option<usize>| {
            let long = line.filter(|&i| wrapper.breaks(source.most_columns(i)));
            long.map_or(1, |i| wrapper.parts(&source.display(i, item.changed)).len())
        };
        count(&model.old, old).max(count(&model.new, new))
    }

    pub fn line(
        &self,
        model: &Model,
        index: usize,
        part: usize,
        mut wrapper: Option<&mut Wrapper>,
    ) -> Div {
        let item = model.row(index, self.layout);
        let [old, new] = self.sides(&item);
        let mut shown = |side: Side, line: Option<usize>| {
            let source = if side == Side::Old {
                &model.old
            } else {
                &model.new
            };
            line.map(|i| {
                let text = source.display(i, item.changed);
                let mut marks = model.marks(&item, side, &text);
                if !self.empty_marks {
                    marks.retain(|mark| !mark.is_empty());
                }
                let change = item.changed.then_some(match side {
                    Side::Old => ("−", self.removed),
                    Side::New => ("+", self.colors.added),
                });
                let (text, marks) = match wrapper.as_mut() {
                    Some(wrapper) => piece(&text, &marks, wrapper.parts(&text).get(part)),
                    None => (text, marks),
                };
                Shown {
                    text,
                    marks,
                    change,
                    first: part == 0,
                }
            })
        };
        let (old, new) = (shown(Side::Old, old), shown(Side::New, new));
        let line = row().relative().w_full().h(px(LINE)).whitespace_nowrap();
        let old_no =
            |number: Option<usize>, gutter| self.number(number.filter(|_| part == 0), gutter);
        let line = if self.layout == Layout::Split {
            line.child(self.pane(old_no(item.old, self.gutter), old))
                .child(
                    div()
                        .w(px(1.))
                        .flex_shrink_0()
                        .h_full()
                        .bg(rgb(self.colors.border)),
                )
                .child(self.pane(old_no(item.new, self.gutter), new))
        } else {
            let removed = old.is_some();
            let left = item.old.filter(|_| !item.insertion);
            let right = item.new.filter(|_| !removed);
            line.child(
                self.pane(
                    row()
                        .child(old_no(left, self.old_gutter))
                        .child(old_no(right, self.gutter)),
                    old.or(new),
                ),
            )
        };
        line.when(self.current == Some(index), |line| {
            line.child(
                div()
                    .absolute()
                    .left_0()
                    .w(px(2.))
                    .h_full()
                    .bg(rgb(self.colors.accent)),
            )
        })
    }

    fn number(&self, number: Option<usize>, gutter: Pixels) -> Div {
        if gutter == px(0.) {
            return div();
        }
        div()
            .w(gutter)
            .flex_shrink_0()
            .pr(px(4.))
            .text_right()
            .text_size(px(12.))
            .text_color(rgb(self.colors.line_number))
            .when_some(number, |el, i| el.child((i + 1).to_string()))
    }

    /// Nothing is on this side.
    fn hatched(&self, pane: Div) -> Div {
        pane.bg(pattern_slash(
            rgba(self.colors.line_number << 8 | 0x30),
            1.,
            5.,
        ))
    }

    fn pane(&self, numbers: Div, shown: Option<Shown>) -> Div {
        let pane = row().flex_1().min_w_0().h_full().overflow_hidden();
        let Some(shown) = shown else {
            return self.hatched(pane);
        };
        let mut sign = div().flex_shrink_0().w(px(SIGN)).text_center();
        let mut color = 0;
        let pane = match shown.change {
            Some((symbol, change)) => {
                color = change;
                if shown.first && self.indicators {
                    sign = sign.text_color(rgb(color)).child(symbol);
                }
                pane.bg(rgba(color << 8 | 0x27))
            }
            None => pane,
        };
        pane.child(numbers).child(sign).child(
            row().flex_1().min_w_0().overflow_hidden().child(
                row()
                    .relative()
                    .left(-self.x)
                    .flex_shrink_0()
                    .children(code(shown.text, shown.marks, color)),
            ),
        )
    }

    /// A label for one side in a row of its own.
    pub fn label(&self, side: Side, label: impl IntoElement) -> Div {
        let pane = || row().flex_1().min_w_0().h_full().overflow_hidden();
        let label = pane()
            .bg(rgba(self.colors.modified << 8 | 0x18))
            .child(div().w(self.gutter + px(SIGN)).flex_shrink_0())
            .child(label);
        let (left, right) = match side {
            Side::Old => (label, self.hatched(pane())),
            Side::New => (self.hatched(pane()), label),
        };
        row()
            .w_full()
            .h(px(LINE))
            .whitespace_nowrap()
            .child(left)
            .child(div().w(px(1.)).flex_shrink_0().h_full())
            .child(right)
    }
}

/// Cut a wrapped line, and move its marks along.
fn piece(
    text: &str,
    marks: &[Range<usize>],
    part: Option<&(Range<usize>, usize)>,
) -> (String, Vec<Range<usize>>) {
    let Some((range, indent)) = part else {
        return (String::new(), Vec::new());
    };
    let last = range.end == text.len();
    let marks = marks
        .iter()
        .filter_map(|mark| {
            let start = mark.start.max(range.start);
            let end = mark.end.min(range.end);
            // An empty mark between two parts belongs to the second one.
            let inside = mark.is_empty() && start == end && (end < range.end || last);
            (start < end || inside)
                .then(|| start - range.start + indent..end - range.start + indent)
        })
        .collect();
    (" ".repeat(*indent) + &text[range.clone()], marks)
}

// A mark without characters is a thin line between two pieces of text.
fn code(text: String, marks: Vec<Range<usize>>, color: u32) -> Vec<AnyElement> {
    let strong = rgba(color << 8 | 0x52);
    let mut pieces = Vec::new();
    let mut start = 0;
    let ends = marks
        .iter()
        .filter(|mark| mark.is_empty())
        .map(|mark| Some(mark.start))
        .chain([None])
        .collect::<Vec<_>>();
    for end in ends {
        let stop = end.unwrap_or(text.len());
        let highlights = marks
            .iter()
            .filter(|mark| !mark.is_empty() && mark.start < stop && mark.end > start)
            .map(|mark| {
                let range = mark.start.max(start) - start..mark.end.min(stop) - start;
                let style = HighlightStyle {
                    background_color: Some(strong.into()),
                    ..Default::default()
                };
                (range, style)
            })
            .collect::<Vec<_>>();
        if stop > start {
            let piece = StyledText::new(text[start..stop].to_owned());
            pieces.push(piece.with_highlights(highlights).into_any_element());
        }
        if end.is_some() {
            let bar = div().relative().flex_shrink_0().w(px(0.)).h(px(LINE - 4.));
            pieces.push(bar.child(mark(color)).into_any_element());
        }
        start = stop;
    }
    pieces
}

fn mark(color: u32) -> Div {
    div()
        .absolute()
        .left(px(-1.))
        .w(px(3.))
        .h_full()
        .bg(rgba(color << 8 | 0x90))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_parts_keep_their_marks_and_indentation() {
        let text = "    first second";
        let marks = [6..12, 10..10, 16..16];
        let (first, mut inside) = piece(text, &marks, Some(&(0..10, 0)));
        assert_eq!(first, "    first ");
        assert_eq!((inside.pop(), inside.len()), (Some(6..10), 0));
        let second = piece(text, &marks, Some(&(10..16, 4)));
        assert_eq!(second, ("    second".into(), vec![4..6, 4..4, 10..10]));
        assert_eq!(piece(text, &marks, None), (String::new(), vec![]));
    }

    #[test]
    fn empty_marks_split_the_text_without_changing_it() {
        assert_eq!(code("call(a)".into(), vec![0..4, 6..6], 0).len(), 3);
        let one = |text: &str, mark: Range<usize>| code(text.into(), Vec::from([mark]), 0).len();
        assert_eq!(one("call(a)", 0..4), 1);
        assert_eq!(one("", 0..0), 1);
    }
}
