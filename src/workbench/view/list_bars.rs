//! The scroll bars of lists. They show while the mouse is over the list, and
//! for a moment after it has scrolled.
use super::*;
use crate::{terminal::bar_look, workbench::scrolling::slider};
use gpui::{
    AnyElement, App, Bounds, Hitbox, HitboxBehavior, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    RenderOnce, UniformListDecoration, canvas, point,
};
use gpui_kit::base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use std::ops::Range;

const BY_PAGE: &str = "workbench.list.scrollByPage";
const WIDTH: f32 = 10.;
/// What a row leaves free at its end, so that none of its buttons is under the
/// bar.
pub(in crate::workbench) const ROOM: f32 = 12.;

/// One direction of a list, in pixels.
#[derive(Clone, Copy, Debug)]
struct Track {
    length: f64,
    view: f64,
    content: f64,
    at: f64,
}

impl Track {
    fn new(length: Pixels, view: Pixels, content: Pixels, offset: Pixels) -> Option<Self> {
        let [length, view, content, at] =
            [length, view, content, -offset].map(|side| f64::from(f32::from(side)));
        (content > view).then_some(Self {
            length,
            view,
            content,
            at,
        })
    }

    /// Where the list goes with a click in its bar, unless that hits the
    /// slider.
    fn page(&self, click: f64) -> Option<f64> {
        let slider = slider(self.length, self.view, self.content, self.at);
        if slider.contains(&click) {
            return None;
        }
        let by = if click < slider.start {
            -self.view
        } else {
            self.view
        };
        Some((self.at + by).clamp(0., self.content - self.view))
    }
}

/// The bars of what `handle` scrolls, on top of it.
#[derive(IntoElement)]
pub(in crate::workbench) struct Bars<H: ScrollbarHandle + Clone> {
    handle: H,
    by_page: bool,
}

impl<H: ScrollbarHandle + Clone> RenderOnce for Bars<H> {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { handle, by_page } = self;
        drag_scroll::pull(&handle, false, w, cx);
        let over = handle.viewport_bounds().contains(&w.mouse_position());
        let bar = Scrollbar::new(&handle).id("list-bars").mode(match over {
            true => ScrollbarMode::Always,
            false => ScrollbarMode::Scrolling,
        });
        div()
            .absolute()
            .size_0()
            .child(pages(handle, by_page, over))
            .child(bar_look(bar, px(WIDTH), cx))
    }
}

/// Sees the mouse come and go, and moves by a page with a click beside the
/// slider if `by_page` asks for that.
fn pages<H: ScrollbarHandle + Clone>(handle: H, by_page: bool, over: bool) -> impl IntoElement {
    let known = handle.clone();
    let tracks = move |w: &mut Window| -> [Option<(Track, Hitbox)>; 2] {
        let (area, content, offset) = (
            known.viewport_bounds(),
            known.content_size(),
            known.offset(),
        );
        let width = px(WIDTH);
        let down = Track::new(area.size.height, area.size.height, content.height, offset.y);
        let across = area.size.width;
        let across = Track::new(across - width, across, content.width, offset.x);
        let right =
            Bounds::from_corners(point(area.right() - width, area.top()), area.bottom_right());
        let below = Bounds::from_corners(
            point(area.left(), area.bottom() - width),
            area.bottom_right() - point(width, px(0.)),
        );
        let mut hit = |track: Option<Track>, place| {
            track.map(|track| (track, w.insert_hitbox(place, HitboxBehavior::Normal)))
        };
        [hit(down, right), hit(across, below)]
    };
    canvas(
        move |_, w, _| (by_page && over).then(|| tracks(w)),
        move |_, tracks, w, _| {
            let view = w.current_view();
            let area = handle.viewport_bounds();
            w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && area.contains(&event.position) != over {
                    cx.notify(view);
                }
            });
            let Some(tracks) = tracks else {
                return;
            };
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                for (down, track) in [true, false].into_iter().zip(&tracks) {
                    let Some((track, area)) = track.as_ref().filter(|(_, area)| area.is_hovered(w))
                    else {
                        continue;
                    };
                    let click = event.position - area.bounds.origin;
                    let click = f64::from(f32::from(if down { click.y } else { click.x }));
                    let Some(at) = track.page(click) else {
                        return;
                    };
                    let mut offset = handle.offset();
                    *(if down { &mut offset.y } else { &mut offset.x }) = px(-at as f32);
                    handle.set_offset(offset);
                    cx.stop_propagation();
                    cx.notify(view);
                    return;
                }
            });
        },
    )
    .absolute()
    .size_0()
}

impl UniformListDecoration for Bars<UniformListScrollHandle> {
    fn compute(
        &self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        _: &mut App,
    ) -> AnyElement {
        let bars = Bars {
            handle: self.handle.clone(),
            by_page: self.by_page,
        };
        bars.into_any_element()
    }
}

impl Workbench {
    /// The scroll bars of a list. They come after all else that is on top of
    /// its rows.
    pub(in crate::workbench) fn bars<H: ScrollbarHandle + Clone>(&self, handle: &H) -> Bars<H> {
        Bars {
            handle: handle.clone(),
            by_page: self.settings.get(BY_PAGE, "") == true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_beside_the_slider_moves_by_a_page() {
        let track = |offset| Track::new(px(100.), px(100.), px(1000.), px(offset)).unwrap();
        // The slider has its least length, 20 pixels.
        assert_eq!(track(0.).page(10.), None);
        assert_eq!(track(0.).page(20.), Some(100.));
        assert_eq!(track(-450.).page(30.), Some(350.));
        assert_eq!(track(-450.).page(50.), None);
        assert_eq!(track(-450.).page(70.), Some(550.));
        // It ends where the list does.
        assert_eq!(track(-850.).page(99.), Some(900.));
        assert_eq!(track(-50.).page(0.), Some(0.));
        assert_eq!(track(-50.).page(5.), None);
        assert!(Track::new(px(100.), px(100.), px(100.), px(0.)).is_none());
    }
}
