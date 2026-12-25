//! Discussions in windows over the text of an editor.
use super::*;
use comment_threads::floating::{Place, Side, Wish};
use comment_threads_view::notes_height;
use gpui::{
    AnyElement, AvailableSpace, Bounds, MouseMoveEvent, MouseUpEvent, Pixels, canvas, fill, point,
    size,
};
use gpui_kit::component::input::RopeExt;
use host::review_comments::Key;

/// How much of an edge the mouse can hold.
const EDGE: f32 = 5.;
const SIDES: [Side; 8] = [
    [-1, 0],
    [1, 0],
    [0, -1],
    [0, 1],
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
];

impl Workbench {
    /// A part of a window that the mouse can hold. Without a side it is the
    /// title, which moves the window.
    pub(super) fn comment_edge(
        &self,
        key: Key,
        [x, y]: Side,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let place = div().absolute();
        let size = px(if x != 0 && y != 0 { 2. * EDGE } else { EDGE });
        let place = match x {
            -1 => place.left_0().w(size),
            1 => place.right_0().w(size),
            _ => place.left_0().right_0(),
        };
        let place = match y {
            -1 => place.top_0().h(size),
            1 => place.bottom_0().h(size),
            _ => place.top_0().bottom_0(),
        };
        let place = match (x, y) {
            (0, 0) => place.cursor_grab(),
            (_, 0) => place.cursor_ew_resize(),
            (0, _) => place.cursor_ns_resize(),
            _ if x == y => place.cursor_nwse_resize(),
            _ => place.cursor_nesw_resize(),
        };
        let id = ((y + 1) * 3 + x + 1) as usize;
        place.id(("comment-edge", id)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let floating = &mut app.comments.floating;
                if event.click_count == 2 && [x, y] == [0, 0] {
                    floating.restore(key);
                } else {
                    floating.hold(key, [x, y], event.position);
                }
                cx.notify();
            }),
        )
    }

    pub(super) fn comment_windows(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.open_reviews(editor, cx);
        let state = editor.read(cx);
        let height = f32::from(state.line_height()?);
        let left = state.line_number_width();
        let area = state.input_bounds().size;
        let row = |line| scrolling::row(state, state.text().line_start_offset(line));
        let mut wishes: Vec<_> = (open.iter())
            .map(|(line, px, thread)| Wish {
                key: thread.key(),
                line: row(*line) as f32 * height,
                height: *px,
            })
            .collect();
        if wishes.is_empty() {
            return None;
        }
        let floating = &self.comments.floating;
        wishes.sort_by(|one, other| one.line.total_cmp(&other.line));
        let room = (f32::from(area.width - left) - 12., f32::from(area.height));
        let places = floating.arrange(&wishes, room);
        let drawn = wishes.iter().map(|wish| wish.key).zip(places);
        let drawn: std::collections::BTreeMap<Key, Place> = drawn.collect();
        floating.drawn.borrow_mut().extend(&drawn);
        floating.order(&mut wishes);
        let colors = theme::palette(cx);
        let cards: Vec<_> = (wishes.into_iter())
            .filter_map(|wish| {
                let (line, _, thread) = open.iter().find(|(.., t)| t.key() == wish.key)?;
                let (key, place) = (wish.key, drawn[&wish.key]);
                let scroll = self.comments.scroll[&key].clone();
                let edges: Vec<_> = (SIDES.into_iter())
                    .map(|side| self.comment_edge(key, side, cx))
                    .collect();
                let card = div()
                    .relative()
                    .size_full()
                    .shadow_lg()
                    .capture_any_mouse_down(cx.listener(move |app, _, _, cx| {
                        if app.comments.floating.raise(key) {
                            cx.notify();
                        }
                    }))
                    .child(self.comment_widget(thread, (editor.entity_id(), true), cx))
                    .children(edges);
                let color = match self.comments.focused == Some(key) {
                    true => colors.accent,
                    false => colors.dim,
                };
                let measured = (key, thread.comments.len(), scroll);
                Some((*line, wish.line, place, rgb(color), measured, card))
            })
            .collect();
        let (editor, owner, app) = (editor.clone(), cx.weak_entity(), cx.weak_entity());
        let layer = canvas(
            move |_, w, cx| {
                let mut layers = vec![];
                let mut heights = vec![];
                for (line, top, place, color, (key, count, scroll), card) in cards {
                    let state = editor.read(cx);
                    let bounds = state.input_bounds();
                    let above = bounds.top() + px(state.scroll_y_f64() as f32 + top);
                    let above = state.row_bounds(line).map_or(above, |row| row.top());
                    let origin =
                        point(bounds.left() + left + px(place.left), above + px(place.top));
                    let whole = Bounds::new(origin, size(px(place.width), px(place.height)));
                    if whole.bottom() <= bounds.top() || whole.top() >= bounds.bottom() {
                        continue;
                    }
                    let under = above + px(height);
                    let mut card = card.into_any_element();
                    card.prepaint_as_root(origin, whole.size.map(AvailableSpace::Definite), w, cx);
                    let wire = wire(bounds.left() + left, under, whole);
                    layers.push((card, wire, color));
                    heights.extend(notes_height(&scroll, count).map(|height| (key, height)));
                }
                if !heights.is_empty() {
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |app, cx| app.measured_comments(heights, cx));
                    });
                }
                layers
            },
            move |_, layers: Vec<(AnyElement, Vec<Bounds<Pixels>>, gpui::Rgba)>, w, cx| {
                for (mut card, wire, color) in layers {
                    for part in wire {
                        w.paint_quad(fill(part, color));
                    }
                    card.paint(w, cx);
                }
                let owner = app.clone();
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && event.dragging() {
                        let _ = owner.update(cx, |app, cx| {
                            if app.comments.floating.drag(event.position) {
                                cx.notify();
                            }
                        });
                    }
                });
                w.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = app.update(cx, |app, _| app.comments.floating.release());
                    }
                });
            },
        );
        Some(
            layer
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
        )
    }
}

/// The line that leads from the code to its window.
fn wire(start: Pixels, under: Pixels, window: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let thin = px(1.);
    let end = window.left().max(start);
    let mut parts = vec![Bounds::new(
        point(start, under),
        size(end - start + thin, thin),
    )];
    let (from, to) = if window.top() > under {
        (under, window.top())
    } else {
        (window.bottom(), under)
    };
    if to > from {
        parts.push(Bounds::new(point(end, from), size(thin, to - from)));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_reaches_the_window_wherever_it_is() {
        let window = |x, y| Bounds::new(point(px(x), px(y)), size(px(300.), px(100.)));
        let of = |x, y| {
            let parts = wire(px(50.), px(200.), window(x, y)).into_iter();
            let numbers =
                |b: Bounds<Pixels>| [b.left(), b.top(), b.size.width, b.size.height].map(f32::from);
            parts.map(numbers).collect::<Vec<_>>()
        };
        assert_eq!(of(400., 180.), [[50., 200., 351., 1.]]);
        assert_eq!(
            of(400., 260.),
            [[50., 200., 351., 1.], [400., 200., 1., 60.]]
        );
        assert_eq!(
            of(400., 40.),
            [[50., 200., 351., 1.], [400., 140., 1., 60.]]
        );
        assert_eq!(of(10., 180.), [[50., 200., 1., 1.]]);
    }
}
