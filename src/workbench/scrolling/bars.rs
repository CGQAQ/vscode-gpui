//! The scroll bars of an editor, and what the ruler beside its text shows
//! about the cursor.
use super::*;
use gpui::{AnyElement, Bounds, ParentElement, div, fill, rgba, size};
use gpui_kit::base::{Scrollbar, ScrollbarMode, input::EditorScrollbarRenderer};
use std::ops::Range;

const LEAST: f64 = 20.;
const MARK: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Show {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bars {
    vertical: Show,
    horizontal: Show,
    /// How wide the vertical one is, and how high the other.
    width: f32,
    height: f32,
    by_page: bool,
    ignored: bool,
    border: bool,
    cursor: bool,
}

impl Bars {
    pub(super) fn new<'a>(get: impl Fn(&'static str) -> &'a Value) -> Self {
        let show = |key| match get(key).as_str() {
            Some("visible") => Show::Always,
            Some("hidden") => Show::Never,
            _ => Show::Auto,
        };
        let wide = |key, usual| {
            get(key)
                .as_f64()
                .map_or(usual, |value| value.trunc().clamp(0., 1000.) as f32)
        };
        Self {
            vertical: show("editor.scrollbar.vertical"),
            horizontal: show("editor.scrollbar.horizontal"),
            width: wide("editor.scrollbar.verticalScrollbarSize", 14.),
            height: wide("editor.scrollbar.horizontalScrollbarSize", 12.),
            by_page: get("editor.scrollbar.scrollByPage") == true,
            ignored: get("editor.scrollbar.ignoreHorizontalScrollbarInContentHeight") == true,
            border: get("editor.overviewRulerBorder") != false,
            cursor: get("editor.hideCursorInOverviewRuler") != true,
        }
    }

    /// No bars, and no ruler either.
    pub(super) fn hidden(self) -> Self {
        Self {
            vertical: Show::Never,
            horizontal: Show::Never,
            border: false,
            cursor: false,
            ..self
        }
    }

    pub(super) fn width(self) -> f32 {
        self.width
    }

    /// The height to keep free for a horizontal bar.
    pub(super) fn reserved(self) -> f32 {
        if self.ignored || self.horizontal == Show::Never {
            0.
        } else {
            self.height
        }
    }
}

/// The part of a track that the slider covers.
fn slider(track: f64, view: f64, content: f64, offset: f64) -> Range<f64> {
    let length = (view / content * track).max(LEAST).min(track);
    let start = (offset / (content - view)).clamp(0., 1.) * (track - length);
    start..start + length
}

pub(super) fn renderer(
    state: &Entity<EditorState>,
    bars: Bars,
    apart: bool,
    motion: &Motion,
) -> EditorScrollbarRenderer {
    // The editor keeps this, so it must not keep the editor.
    let (state, motion) = (state.downgrade(), motion.clone());
    Rc::new(move |context, _, cx| {
        if apart {
            motion.0.apart.replace(Some(context));
            return gpui::Empty.into_any_element();
        }
        draw(&context, bars, &state, &motion, cx)
    })
}

pub(super) fn draw(
    context: &EditorScrollbarContext,
    bars: Bars,
    state: &WeakEntity<EditorState>,
    motion: &Motion,
    cx: &App,
) -> AnyElement {
    let id = state.entity_id();
    let view = context.viewport_bounds();
    let content = context.content_size();
    let axis = context.axis();
    let tall = content.height > view.size.height;
    let wide = axis.has_horizontal() && content.width > view.size.width;
    let mut known = motion.0.wide.borrow_mut();
    if wide {
        known.insert(id);
    } else {
        known.remove(&id);
    }
    let vertical = tall && bars.vertical != Show::Never && bars.width > 0.;
    let horizontal = wide && bars.horizontal != Show::Never && bars.height > 0.;
    let mut root = div()
        .relative()
        .size_full()
        .child(ruler(context, bars, state.clone()));
    // The horizontal bar ends where the other one begins.
    let mut across = view;
    if vertical {
        across.size.width -= px(bars.width);
    }
    if bars.by_page {
        root = root.child(pages(context, bars, (vertical, horizontal), across, state));
    }
    let look = |bar: Scrollbar, width: f32, show: Show| {
        let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        let rest = color("scrollbarSlider.background", 0x79797966, 0x64646466);
        let hover = color("scrollbarSlider.hoverBackground", 0x646464b3, 0x646464b3);
        let active = color("scrollbarSlider.activeBackground", 0xbfbfbf66, 0x00000099);
        let bar = bar.styles(|styles| {
            styles
                .track(|track| track.width(px(width)).bg(gpui::transparent_black()))
                .track_hover(|track| track.bg(gpui::transparent_black()))
                .track_active(|track| {
                    track
                        .bg(gpui::transparent_black())
                        .border_color(gpui::transparent_black())
                })
                .thumb(|thumb| {
                    thumb
                        .bg(rest)
                        .width(px(width))
                        .inset(px(0.))
                        .radius(px(0.))
                        .min_length(px(LEAST as f32))
                })
                .thumb_hover(|thumb| thumb.bg(hover).width(px(width)).inset(px(0.)))
                .thumb_active(|thumb| thumb.bg(active).width(px(width)).inset(px(0.)))
        });
        match show {
            Show::Always => bar.mode(ScrollbarMode::Always),
            _ => bar,
        }
    };
    if horizontal {
        let mut content = content;
        content.width -= view.size.width - across.size.width;
        let bar = Scrollbar::horizontal(context)
            .id(("editor-scroll-x", id))
            .viewport_bounds(across)
            .scroll_size(content);
        root = root.child(look(bar, bars.height, bars.horizontal));
    }
    if vertical {
        let bar = Scrollbar::vertical(context)
            .id(("editor-scroll-y", id))
            .viewport_bounds(view)
            .scroll_size(content);
        root = root.child(look(bar, bars.width, bars.vertical));
    }
    root.into_any_element()
}

/// A click beside the slider goes one page on.
fn pages(
    context: &EditorScrollbarContext,
    bars: Bars,
    (vertical, horizontal): (bool, bool),
    across: Bounds<Pixels>,
    state: &WeakEntity<EditorState>,
) -> impl IntoElement + use<> {
    let view = context.viewport_bounds();
    let content = context.content_size();
    let offset = context.offset();
    let state = state.clone();
    let tracks = [
        vertical.then(|| {
            let left = view.right() - px(bars.width);
            let track = Bounds::from_corners(point(left, view.top()), view.bottom_right());
            let slider = slider(
                f64::from(f32::from(view.size.height)),
                f64::from(f32::from(view.size.height)),
                context.content_height_f64(),
                -context.scroll_y_f64(),
            );
            (track, slider)
        }),
        horizontal.then(|| {
            let top = across.bottom() - px(bars.height);
            let track = Bounds::from_corners(point(across.left(), top), across.bottom_right());
            let hidden = view.size.width - across.size.width;
            let slider = slider(
                f64::from(f32::from(across.size.width)),
                f64::from(f32::from(across.size.width)),
                f64::from(f32::from(content.width - hidden)),
                -f64::from(f32::from(offset.x)),
            );
            (track, slider)
        }),
    ];
    let boxes = tracks.clone();
    canvas(
        move |_, w, _| {
            boxes.map(|track| track.map(|(area, _)| w.insert_hitbox(area, HitboxBehavior::Normal)))
        },
        move |_, boxes, w, _| {
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                for (down, (track, area)) in
                    [true, false].into_iter().zip(tracks.iter().zip(&boxes))
                {
                    let (Some((track, slider)), Some(area)) = (track, area) else {
                        continue;
                    };
                    if !area.is_hovered(w) {
                        continue;
                    }
                    let at = event.position - track.origin;
                    let at = f64::from(f32::from(if down { at.y } else { at.x }));
                    if slider.contains(&at) {
                        return;
                    }
                    cx.stop_propagation();
                    let forward = at >= slider.end;
                    let _ = state.update(cx, |state, cx| {
                        let page = if down {
                            track.size.height
                        } else {
                            track.size.width
                        };
                        let by = if forward { -page } else { page };
                        if down {
                            state.scroll_by_y_f64(f64::from(f32::from(by)), cx);
                        } else {
                            let mut offset = state.scroll_offset();
                            offset.x += by;
                            state.set_scroll_offset(offset, cx);
                        }
                    });
                    return;
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// The edge of the ruler and a mark for each cursor. The editor draws all
/// other marks before this.
fn ruler(
    context: &EditorScrollbarContext,
    bars: Bars,
    state: WeakEntity<EditorState>,
) -> impl IntoElement + use<> {
    let view = context.viewport_bounds();
    let content = context.content_height_f64();
    let width = Scrollbar::width();
    let left = view.right() - width;
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            if bars.border {
                let color = theme::ink(cx, "editorOverviewRuler.border", 0x7f7f7f4d, 0x7f7f7f4d);
                let color = rgba(color);
                let origin = point(left, view.top());
                w.paint_quad(fill(
                    Bounds::new(origin, size(px(1.), view.size.height)),
                    color,
                ));
                w.paint_quad(fill(
                    Bounds::new(origin + point(px(1.), px(0.)), size(width - px(1.), px(1.))),
                    color,
                ));
            }
            let Some(state) = state.upgrade().filter(|_| bars.cursor) else {
                return;
            };
            let color = rgba(theme::ink(
                cx,
                "editorCursor.foreground",
                0xaeafadff,
                0x000000ff,
            ));
            for top in marks(state.read(cx), content, f32::from(view.size.height)) {
                w.paint_quad(fill(
                    Bounds::new(point(left, view.top() + px(top)), size(width, px(MARK))),
                    color,
                ));
            }
        },
    )
    .absolute()
    .size_0()
}

/// Where the marks of the cursors begin, from the top of the track.
fn marks(editor: &EditorState, content: f64, track: f32) -> Vec<f32> {
    let Some(line) = editor.line_height().filter(|_| content > 0.) else {
        return Vec::new();
    };
    let mut marks = editor
        .selections()
        .iter()
        .take(1000)
        .map(|(range, reversed)| {
            let caret = if *reversed { range.start } else { range.end };
            let middle = (row(editor, caret) as f64 + 0.5) * f64::from(f32::from(line)) / content;
            (middle as f32 * track - MARK / 2.).clamp(0., (track - MARK).max(0.))
        })
        .collect::<Vec<_>>();
    marks.sort_by(f32::total_cmp);
    marks.dedup_by(|next, last| *next - *last < 1.);
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_show_the_visible_part_and_stay_big_enough() {
        assert_eq!(slider(200., 200., 800., 0.), 0. ..50.);
        assert_eq!(slider(200., 200., 800., 300.), 75. ..125.);
        assert_eq!(slider(200., 200., 800., 600.), 150. ..200.);
        assert_eq!(slider(200., 200., 80_000., 0.), 0. ..20.);
        assert_eq!(slider(10., 10., 20., 0.), 0. ..10.);
    }

    #[test]
    fn settings_choose_when_bars_are_visible_and_their_size() {
        let values = json!({
            "editor.scrollbar.vertical": "hidden", "editor.scrollbar.horizontal": "visible",
            "editor.scrollbar.verticalScrollbarSize": 2000, "editor.overviewRulerBorder": false
        });
        let bars = Bars::new(|key| &values[key]);
        assert_eq!(
            (bars.vertical, bars.horizontal),
            (Show::Never, Show::Always)
        );
        assert_eq!((bars.width, bars.height), (1000., 12.));
        assert_eq!(
            (bars.border, bars.cursor, bars.by_page),
            (false, true, false)
        );
        assert_eq!(bars.reserved(), 12.);
    }
}
