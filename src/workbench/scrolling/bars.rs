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
            ..self.without_ruler()
        }
    }

    pub(super) fn without_ruler(self) -> Self {
        Self {
            border: false,
            cursor: false,
            ..self
        }
    }

    pub(super) fn width(self) -> f32 {
        self.width
    }

    pub(super) fn edge(self) -> f32 {
        match self.vertical {
            Show::Never => 0.,
            _ => self.width,
        }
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
pub(in crate::workbench) fn slider(track: f64, view: f64, content: f64, offset: f64) -> Range<f64> {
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
        root = root.child(pages_of(
            context,
            bars,
            (vertical, horizontal),
            across,
            state,
        ));
    }
    if horizontal {
        let mut content = content;
        content.width -= view.size.width - across.size.width;
        let bar = Scrollbar::horizontal(context)
            .id(("editor-scroll-x", id))
            .viewport_bounds(across)
            .scroll_size(content);
        root = root.child(look(bar, bars.height, bars.horizontal, cx));
    }
    if vertical {
        let bar = Scrollbar::vertical(context)
            .id(("editor-scroll-y", id))
            .viewport_bounds(view)
            .scroll_size(content);
        root = root.child(look(bar, bars.width, bars.vertical, cx));
    }
    root.into_any_element()
}

fn look(bar: Scrollbar, width: f32, show: Show, cx: &App) -> Scrollbar {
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
}

/// The scroll bars of lines that are no editor. Each handle says whether it
/// goes down. Place this over the lines.
pub(in crate::workbench) fn over<H: ScrollbarHandle + Clone>(
    space: Space,
    key: usize,
    handles: Vec<(H, bool)>,
    moved: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let bars = space.bars;
    let way = |down| match down {
        true => (bars.vertical, bars.width),
        false => (bars.horizontal, bars.height),
    };
    let mut shown = handles;
    shown.retain(|(_, down)| way(*down).0 != Show::Never && way(*down).1 > 0.);
    let clicks = bars.by_page.then(|| {
        let (all, known) = (shown.clone(), shown.clone());
        let track = move |(handle, down): &(H, bool)| {
            let (view, content) = (handle.viewport_bounds(), handle.content_size());
            let (mut area, offset) = (view, handle.offset());
            let (long, at) = if *down {
                area.origin.x = view.right() - px(bars.width);
                area.size.width = px(bars.width);
                (content.height, offset.y)
            } else {
                area.origin.y = view.bottom() - px(bars.height);
                area.size.height = px(bars.height);
                (content.width, offset.x)
            };
            let [long, at] = [long, -at].map(|size| f64::from(f32::from(size)));
            let track = Track::new(area, *down, long, at);
            (long > track.length()).then_some(track)
        };
        pages(
            move || all.iter().map(track).collect(),
            move |ix, by, cx| {
                let (handle, down) = &known[ix];
                let mut at = handle.offset();
                let (view, content) = (handle.viewport_bounds().size, handle.content_size());
                if *down {
                    at.y = (at.y + by).max(view.height - content.height).min(px(0.));
                } else {
                    at.x = (at.x + by).max(view.width - content.width).min(px(0.));
                }
                handle.set_offset(at);
                moved(cx);
            },
        )
    });
    let bars = shown.iter().enumerate().map(|(ix, (handle, down))| {
        let (bar, id) = match down {
            true => (Scrollbar::vertical(handle), "lines-scroll-y"),
            false => (Scrollbar::horizontal(handle), "lines-scroll-x"),
        };
        let (show, width) = way(*down);
        look(bar.id((id, key + ix)), width, show, cx)
    });
    div()
        .absolute()
        .inset_0()
        .children(clicks)
        .children(bars)
        .into_any_element()
}

/// Where the slider of a bar moves, and the part that it covers.
struct Track {
    area: Bounds<Pixels>,
    down: bool,
    slider: Range<f64>,
}

impl Track {
    fn new(area: Bounds<Pixels>, down: bool, content: f64, offset: f64) -> Self {
        let mut track = Self {
            area,
            down,
            slider: 0. ..0.,
        };
        track.slider = slider(track.length(), track.length(), content, offset);
        track
    }

    fn length(&self) -> f64 {
        let size = self.area.size;
        f64::from(f32::from(if self.down { size.height } else { size.width }))
    }
}

fn pages_of(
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
    let tracks = vec![
        vertical.then(|| {
            let left = view.right() - px(bars.width);
            let area = Bounds::from_corners(point(left, view.top()), view.bottom_right());
            let (height, top) = (context.content_height_f64(), -context.scroll_y_f64());
            Track::new(area, true, height, top)
        }),
        horizontal.then(|| {
            let top = across.bottom() - px(bars.height);
            let area = Bounds::from_corners(point(across.left(), top), across.bottom_right());
            let hidden = view.size.width - across.size.width;
            let width = f64::from(f32::from(content.width - hidden));
            Track::new(area, false, width, -f64::from(f32::from(offset.x)))
        }),
    ];
    pages(
        || tracks,
        move |ix, by, cx| {
            let _ = state.update(cx, |state, cx| {
                if ix == 0 {
                    state.scroll_by_y_f64(f64::from(f32::from(by)), cx);
                } else {
                    let mut offset = state.scroll_offset();
                    offset.x += by;
                    state.set_scroll_offset(offset, cx);
                }
            });
        },
    )
}

/// A click beside a slider goes one page on.
fn pages(
    tracks: impl FnOnce() -> Vec<Option<Track>> + 'static,
    turn: impl Fn(usize, Pixels, &mut App) + 'static,
) -> gpui::AnyElement {
    canvas(
        move |_, w, _| {
            let tracks = tracks().into_iter().map(|track| {
                let track = track?;
                let hitbox = w.insert_hitbox(track.area, HitboxBehavior::Normal);
                Some((track, hitbox))
            });
            tracks.collect::<Vec<_>>()
        },
        move |_, tracks, w, _| {
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                let mut tracks = tracks.iter().enumerate();
                let Some((ix, track)) = tracks.find_map(|(ix, track)| {
                    let (track, hitbox) = track.as_ref()?;
                    hitbox.is_hovered(w).then_some((ix, track))
                }) else {
                    return;
                };
                let at = event.position - track.area.origin;
                let at = f64::from(f32::from(if track.down { at.y } else { at.x }));
                if track.slider.contains(&at) {
                    return;
                }
                cx.stop_propagation();
                let page = px(track.length() as f32);
                turn(ix, if at >= track.slider.end { -page } else { page }, cx);
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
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
