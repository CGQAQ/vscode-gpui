//! The scroll bar of a terminal, and the marks of commands beside it.
use super::{signs::State, *};
use crate::theme;
use gpui::{fill, point, rgba, size};
use gpui_kit::base::{Scrollbar, ScrollbarHandle};

pub(super) const WIDTH: f32 = 14.;
/// The height of a mark.
const MARK: f32 = 6.;
/// The least height of the slider.
const LEAST: f32 = 20.;

/// Scrolls line by line.
#[derive(Clone)]
struct Lines {
    parser: Arc<Mutex<Buffer>>,
    bounds: Bounds<Pixels>,
    cell: Pixels,
}

impl Lines {
    /// How many lines are above the view, and how many there can be.
    fn above(&self) -> (f32, f32) {
        let mut buffer = self.parser.lock().unwrap();
        let oldest = buffer.oldest();
        let (view, top) = (buffer.view(), buffer.top());
        ((view - oldest) as f32, (top - oldest) as f32)
    }
}

impl ScrollbarHandle for Lines {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), -self.cell * self.above().0)
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let lines = (-offset.y / self.cell).round().max(0.) as u64;
        let mut buffer = self.parser.lock().unwrap();
        let line = buffer.oldest() + lines;
        buffer.scroll_to(line);
    }

    fn content_size(&self) -> Size<Pixels> {
        let more = self.cell * self.above().1;
        self.bounds.size + size(px(0.), more)
    }
}

/// Where a mark begins, for one of so many lines.
fn mark(line: u64, lines: u64, height: f32) -> f32 {
    let middle = line as f32 / lines.max(1) as f32 * height;
    (middle - MARK / 2.)
        .round()
        .clamp(0., (height - MARK).max(0.))
}

impl Terminal {
    /// Nothing while a program uses the whole screen.
    pub(super) fn ruler(&self, buffer: &mut Buffer, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if buffer.screen().alternate_screen() {
            return None;
        }
        let oldest = buffer.oldest();
        let lines = buffer.newest() + 1 - oldest;
        let mut marks = vec![];
        if self.options.signs.ruler {
            let color = |state: State| (state == State::Badly, state.color(cx));
            let marked = buffer.marks();
            let now = marked.now().filter(|now| now.has_input());
            for command in marked.commands().iter().chain(now) {
                let (right, color) = color(State::of(command));
                marks.push((command.row().saturating_sub(oldest), right, color));
            }
        }
        let border = theme::ink(cx, "editorOverviewRuler.border", 0x7f7f7f4d, 0x7f7f7f4d);
        let border = theme::ink(cx, "terminalOverviewRuler.border", border, border);
        let handle = Lines {
            parser: self.session.parser.clone(),
            // The bar covers the space around the rows as well.
            bounds: self.place.extend(gpui::Edges {
                top: px(5.),
                right: px(16.),
                bottom: px(5.),
                left: px(16.),
            }),
            cell: self.look.cell.height,
        };
        let weak = cx.weak_entity();
        let scrolls = lines > u64::from(buffer.screen().size().0);
        let ruler = div()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(WIDTH))
            .capture_any_mouse_down(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.dismiss_suggestions(cx));
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, _, w, _| {
                        let line = Bounds::new(area.origin, size(px(1.), area.size.height));
                        w.paint_quad(fill(line, rgba(border)));
                        for (line, right, color) in marks {
                            let top = mark(line, lines, area.size.height.into());
                            let left = if right { WIDTH - 5. } else { 1. };
                            let at = area.origin + point(px(left), px(top));
                            let mark = Bounds::new(at, size(px(4.), px(MARK)));
                            w.paint_quad(fill(mark, color));
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        let bar = || Scrollbar::vertical(&handle).id("terminal-scroll");
        Some(ruler.children(scrolls.then(|| styled(bar(), px(WIDTH), cx))))
    }
}

/// The look of a scroll bar in the colors of the theme.
pub(crate) fn styled(bar: Scrollbar, width: Pixels, cx: &App) -> Scrollbar {
    let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
    let rest = color("scrollbarSlider.background", 0x79797966, 0x64646466);
    let hover = color("scrollbarSlider.hoverBackground", 0x646464b3, 0x646464b3);
    let active = color("scrollbarSlider.activeBackground", 0xbfbfbf66, 0x00000099);
    let clear = gpui::transparent_black();
    bar.styles(|styles| {
        styles
            .track(|track| track.width(width).bg(clear))
            .track_hover(|track| track.bg(clear))
            .track_active(|track| track.bg(clear).border_color(clear))
            .thumb(|thumb| {
                let thumb = thumb.bg(rest).width(width).inset(px(0.));
                thumb.radius(px(0.)).min_length(px(LEAST))
            })
            .thumb_hover(|thumb| thumb.bg(hover).width(width).inset(px(0.)))
            .thumb_active(|thumb| thumb.bg(active).width(width).inset(px(0.)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_scrolls_by_whole_lines() {
        let mut buffer = Buffer::new(5, 10, 100, mpsc::channel().0);
        for _ in 0..24 {
            buffer.process(b"x\r\n");
        }
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(104.)));
        let lines = Lines {
            parser: Arc::new(Mutex::new(buffer)),
            bounds,
            cell: px(20.),
        };
        assert_eq!(lines.offset().y, px(-400.));
        assert_eq!(lines.content_size().height, px(504.));
        lines.set_offset(point(px(0.), px(-131.)));
        assert_eq!(lines.parser.lock().unwrap().view(), 7);
        assert_eq!(lines.offset().y, px(-140.));
        lines.set_offset(point(px(0.), px(9.)));
        assert_eq!(lines.parser.lock().unwrap().view(), 0);
        lines.set_offset(point(px(0.), px(-9000.)));
        assert_eq!(lines.parser.lock().unwrap().view(), 20);
    }

    #[test]
    fn marks_stay_inside_the_bar() {
        assert_eq!(mark(0, 100, 200.), 0.);
        assert_eq!(mark(50, 100, 200.), 97.);
        assert_eq!(mark(99, 100, 200.), 194.);
        assert_eq!(mark(5, 0, 3.), 0.);
    }
}
