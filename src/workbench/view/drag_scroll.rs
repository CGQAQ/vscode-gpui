//! While something is held near an end of a list or of the tabs, they scroll.
use super::*;
use gpui::{App, RenderOnce};
use gpui_kit::base::ScrollbarHandle;

const EDGE: f32 = 35.;

/// How far it scrolls in one frame.
fn step(at: f32, length: f32) -> f32 {
    let beyond = at - (length - EDGE);
    if at < EDGE {
        (0.3 * (at - EDGE)).floor().max(-14.)
    } else if beyond > 0. {
        (0.3 * beyond).floor().min(14.)
    } else {
        0.
    }
}

pub(super) fn pull<H: ScrollbarHandle>(handle: &H, across: bool, w: &mut Window, cx: &mut App) {
    if !cx.has_active_drag() {
        return;
    }
    let area = handle.viewport_bounds();
    let mouse = w.mouse_position();
    if !area.contains(&mouse) {
        return;
    }
    let inside = mouse - area.origin;
    let content = handle.content_size();
    let (at, length, content) = match across {
        true => (inside.x, area.size.width, content.width),
        false => (inside.y, area.size.height, content.height),
    };
    let by = px(step(at.into(), length.into()));
    let mut offset = handle.offset();
    let place = if across { &mut offset.x } else { &mut offset.y };
    let next = (*place - by).clamp((length - content).min(px(0.)), px(0.));
    if by != px(0.) && next != *place {
        *place = next;
        handle.set_offset(offset);
        w.request_animation_frame();
    }
}

/// The same for what has no scroll bar of a list.
#[derive(IntoElement)]
pub(super) struct Pull(pub gpui::ScrollHandle);

impl RenderOnce for Pull {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        pull(&self.0, true, w, cx);
        div().absolute().size_0()
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn it_is_faster_the_closer_the_mouse_is_to_the_end() {
        assert_eq!(step(100., 200.), 0.);
        assert_eq!(step(35., 200.), 0.);
        assert_eq!(step(30., 200.), -2.);
        assert_eq!(step(0., 200.), -11.);
        assert_eq!(step(165., 200.), 0.);
        assert_eq!(step(175., 200.), 3.);
        assert_eq!(step(200., 200.), 10.);
    }
}
