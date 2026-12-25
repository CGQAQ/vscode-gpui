//! What extensions draw in an editor and the component can't: boxes behind
//! the letters, texts and pictures between them, and icons in the gutter.
use super::*;
use decorations::{
    Drawing, Drawn, Icons, lines_of,
    look::{Badge, Border, Content, Inks, Outline, Scale, Skin, stroke},
    pictures::{Loader, Picture},
    rooms::{Fitted, Place, Ruler},
};
use fonts::Letters;
use gpui::{
    App, Bounds, ContentMask, Corners, CursorStyle, Edges, Hitbox, HitboxBehavior, Pixels, canvas,
    fill, point, quad, size,
};
use gpui_kit::{
    base::Scrollbar,
    component::input::{Rope, RopeExt},
};
use lines::Lines;
use selection_layer::{Piece, Rows};
use std::{ops::Range, sync::Arc};

/// How wide the column for icons is, as a part of the height of a line.
pub(in crate::workbench) const COLUMN: f32 = 0.8;

/// Ranges of one kind that touch each other share one box.
fn joined(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut joined = Vec::<Range<usize>>::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

fn paint_border(
    bounds: Bounds<Pixels>,
    background: Option<gpui::Hsla>,
    border: Option<(&Border, Edges<Pixels>)>,
    corners: Corners<Pixels>,
    inks: &Inks,
    opacity: f32,
    w: &mut Window,
) {
    let (widths, color, dashed) = match border {
        Some((border, widths)) => (widths, inks.or_text(border.color.as_ref()), border.dashed),
        None => (Edges::default(), gpui::transparent_black(), false),
    };
    let background = background.unwrap_or_else(gpui::transparent_black);
    if background.a == 0. && widths == Edges::default() {
        return;
    }
    w.paint_quad(quad(
        bounds,
        corners.clamp_radii_for_quad_size(bounds.size),
        background.opacity(opacity),
        widths,
        color.opacity(opacity),
        stroke(dashed),
    ));
}

fn paint_outline(
    bounds: Bounds<Pixels>,
    outline: &Outline,
    corners: Corners<Pixels>,
    scale: Scale,
    inks: &Inks,
    w: &mut Window,
) {
    let width = scale.get(outline.width);
    let around = width + scale.get(outline.offset);
    let bounds = bounds.dilate(around);
    let grown = |corner: Pixels| match corner > px(0.) {
        true => corner + around,
        false => corner,
    };
    let corners = Corners {
        top_left: grown(corners.top_left),
        top_right: grown(corners.top_right),
        bottom_right: grown(corners.bottom_right),
        bottom_left: grown(corners.bottom_left),
    };
    w.paint_quad(quad(
        bounds,
        corners,
        gpui::transparent_black(),
        Edges::all(width),
        inks.or_text(outline.color.as_ref()),
        stroke(outline.dashed),
    ));
}

/// The box behind a part of a line.
fn paint_box(mut bounds: Bounds<Pixels>, skin: &Skin, scale: Scale, inks: &Inks, w: &mut Window) {
    let border = skin.border.as_ref();
    let border = border.map(|border| (border, scale.edges(Some(border.width))));
    if let Some((_, widths)) = &border {
        // An empty range still has its border.
        bounds.size.width = bounds.size.width.max(widths.left + widths.right);
    }
    if bounds.size.width <= px(0.) {
        return;
    }
    let ink = |name: &Option<String>| name.as_deref().and_then(|name| inks.get(name));
    let corners = scale.corners(skin.radius);
    let background = ink(&skin.background);
    paint_border(bounds, background, border, corners, inks, 1., w);
    if let Some(outline) = &skin.outline {
        paint_outline(bounds, outline, corners, scale, inks, w);
    }
    if skin.line.as_ref().is_some_and(|line| line.over) {
        let line = size(bounds.size.width, px(1.));
        let color = ink(&skin.color).unwrap_or(inks.text);
        w.paint_quad(fill(Bounds::new(bounds.origin, line), color));
    }
}

/// The parts of the lines on the screen that a range covers.
fn parts(rows: &Rows, range: &Range<usize>, w: &Window) -> Vec<Bounds<Pixels>> {
    if range.is_empty() {
        return rows.caret(range.start).into_iter().collect();
    }
    let pieces = rows.pieces(range, false, w);
    pieces.iter().map(Piece::bounds).collect()
}

/// The contents on the screen, with the left edge and the top of each one.
fn contents(
    editor: &EditorState,
    shown: Range<usize>,
    drawn: &Drawn,
    letters: &Letters,
    w: &Window,
) -> Vec<(usize, Arc<Content>, gpui::Point<Pixels>)> {
    let mut rooms = drawn.rooms.borrow_mut();
    let list = rooms.within(shown, letters, w).into_iter();
    list.filter_map(|(at, x, content)| {
        let caret = editor.range_to_bounds(&(at..at))?;
        let content = rooms.lit(content);
        Some((at, content, point(caret.left() + x, caret.top())))
    })
    .collect()
}

/// Everything that needs to know the letters of an editor.
struct Fitter<'a> {
    letters: &'a Letters,
    height: Pixels,
}

impl Fitter<'_> {
    fn fit(
        &self,
        list: Vec<(usize, Arc<Content>, gpui::Point<Pixels>)>,
        w: &mut Window,
        cx: &mut App,
    ) -> Vec<(Fitted, Bounds<Pixels>)> {
        let ruler = Ruler::new(self.letters, self.height, w);
        let list = list.into_iter().map(|(_, content, at)| {
            let icon = content.icon.as_ref();
            let picture = icon.and_then(|icon| w.use_asset::<Loader>(icon, cx).flatten());
            let inks = Inks::new(cx);
            let fitted = Fitted::new(&content, picture, self.letters, self.height, &inks, w, cx);
            let bounds = fitted.bounds(at.x, at.y, &ruler);
            (fitted, bounds)
        });
        list.collect()
    }
}

/// Place this in front of the editor, so that it is behind the text.
pub(in crate::workbench) fn under(
    state: &Entity<EditorState>,
    letters: Letters,
    drawn: Drawn,
) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            let editor = state.read(cx);
            let Some(layout) = guide_layer::Layout::new(editor, &letters, w) else {
                return;
            };
            let rows = Rows::new(editor, &letters, w).cut(layout.clip);
            let shown = rows.shown();
            let mask = ContentMask {
                bounds: layout.clip,
            };
            w.with_content_mask(Some(mask), |w| {
                let inks = Inks::new(cx);
                paint_boxes(&rows, &layout, &drawn.kinds, &letters, &inks, w);
            });
            let list = contents(editor, shown, &drawn, &letters, w);
            let height = layout.height;
            let fitter = Fitter {
                letters: &letters,
                height,
            };
            let list = fitter.fit(list, w, cx);
            let inks = Inks::new(cx);
            w.with_content_mask(Some(mask), |w| {
                for (fitted, bounds) in list {
                    let skin = &fitted.content.skin;
                    let background = skin.background.as_deref();
                    let background = background.and_then(|name| inks.get(name));
                    let border = skin.border.as_ref().map(|border| (border, fitted.border));
                    let opacity = skin.opacity.unwrap_or(1.);
                    let corners = fitted.corners;
                    paint_border(bounds, background, border, corners, &inks, opacity, w);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// First whole lines and then parts of them, as in VS Code.
fn paint_boxes(
    rows: &Rows,
    layout: &guide_layer::Layout,
    kinds: &[Drawing],
    letters: &Letters,
    inks: &Inks,
    w: &mut Window,
) {
    let text = rows.text();
    let lines = lines_of(&rows.shown(), text);
    for (whole, shown) in [(true, lines), (false, rows.shown())] {
        for kind in kinds.iter().filter(|kind| kind.whole == whole) {
            let skin = &kind.look.skin;
            if !kind.look.has_box() {
                continue;
            }
            let spans = kind.spans.within(shown.clone());
            if whole {
                // The overview ruler has marks of its own.
                let mut area = layout.clip;
                area.size.width -= Scrollbar::width();
                for span in spans {
                    for line in rows.across(&lines_of(&span.range, text), area) {
                        let scale = Scale::new(letters, line.size.width, w);
                        paint_box(line, skin, scale, inks, w);
                    }
                }
                continue;
            }
            for range in joined(spans.map(|span| span.range.clone())) {
                for part in parts(rows, &range, w) {
                    let scale = Scale::new(letters, part.size.width, w);
                    paint_box(part, skin, scale, inks, w);
                }
            }
        }
    }
}

/// The lines on the screen with an icon, and the first kind that has one there.
fn badges<'a>(
    kinds: &'a [Drawing],
    text: &Rope,
    rows: impl Iterator<Item = usize>,
) -> Vec<(usize, &'a Badge)> {
    let mut kinds: Vec<_> = kinds.iter().collect();
    kinds.retain(|kind| kind.look.gutter.is_some());
    kinds.sort_by_key(|kind| kind.order);
    if kinds.is_empty() {
        return vec![];
    }
    let badge = |row: usize| {
        let line = text.line_start_offset(row)..text.line_end_offset(row);
        let kind = kinds
            .iter()
            .find(|kind| kind.spans.within(line.clone()).next().is_some())?;
        Some((row, kind.look.gutter.as_ref()?))
    };
    rows.filter_map(badge).collect()
}

impl Drawn {
    pub(in crate::workbench) fn has_icons(&self) -> bool {
        self.kinds.iter().any(|kind| kind.look.gutter.is_some())
    }

    /// Whether a picture is in a line that has a mark of its own already.
    pub(in crate::workbench) fn needs_lane(&self, text: &Rope, marked: &[usize]) -> bool {
        let marked = marked.iter().copied();
        let marked = marked.filter(|row| *row < text.lines_len());
        !badges(&self.kinds, text, marked).is_empty()
    }
}

struct Shown {
    contents: Vec<(Fitted, Bounds<Pixels>)>,
    icons: Vec<(Picture, Bounds<Pixels>)>,
    cursors: Vec<(CursorStyle, Hitbox)>,
    clip: Bounds<Pixels>,
    gutter: Bounds<Pixels>,
}

/// Ask for room again when a picture is loaded and when the letters have
/// another size.
fn refit(
    state: &Entity<EditorState>,
    letters: &Letters,
    drawn: &Drawn,
    w: &mut Window,
    cx: &mut App,
) {
    let height = state.read(cx).line_height();
    let waiting = drawn.rooms.borrow().waiting.clone();
    let mut is_loaded = !waiting.is_empty();
    for icon in &waiting {
        is_loaded &= w.use_asset::<Loader>(icon, cx).is_some();
    }
    let mut rooms = drawn.rooms.borrow_mut();
    if is_loaded {
        rooms.waiting.clear();
    }
    if height.is_some_and(|height| rooms.is_outdated(letters, height)) || is_loaded {
        drop(rooms);
        state.update(cx, |state, cx| state.refresh(cx));
    }
}

/// Place this over the editor. With a column of their own, the icons are at
/// the left edge of its container.
pub(in crate::workbench) fn over(
    state: &Entity<EditorState>,
    letters: Letters,
    lines: Lines,
    icons: Icons,
    tests: Vec<usize>,
    drawn: Drawn,
) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        move |area, w, cx| {
            refit(&state, &letters, &drawn, w, cx);
            let editor = state.read(cx);
            let layout = guide_layer::Layout::new(editor, &letters, w)?;
            let rows = Rows::new(editor, &letters, w).cut(layout.clip);
            let cursors = drawn.kinds.iter().flat_map(|kind| {
                let cursor = kind.look.cursor();
                let spans = cursor.map(|_| kind.spans.within(rows.shown()));
                let ranges = spans.into_iter().flatten().map(|span| match kind.whole {
                    true => lines_of(&span.range, rows.text()),
                    false => span.range.clone(),
                });
                let ranges = ranges.collect::<Vec<_>>();
                let parts = ranges.into_iter().flat_map(|range| parts(&rows, &range, w));
                cursor.into_iter().zip([parts.collect::<Vec<_>>()])
            });
            let cursors = cursors.collect::<Vec<_>>();
            let visible = editor.visible_row_range()?;
            let visible = guide_layer::visible_rows(editor, visible);
            let view = editor.input_bounds();
            let wide = layout.height * COLUMN;
            let column = match icons {
                Icons::Hidden => None,
                Icons::Column => {
                    let numbers = lines::numbers_left(editor, &lines, &letters, w);
                    numbers.map(|left| left - wide)
                }
                Icons::Beside => Some(area.left()),
            };
            // A test in the same line goes before them.
            let icons = badges(&drawn.kinds, editor.text(), visible)
                .into_iter()
                .filter(|(row, _)| !tests.contains(row))
                .filter_map(|(row, badge)| {
                    let top = editor.row_bounds(row)?.top();
                    let place = Bounds::new(point(column?, top), size(wide, layout.height));
                    Some((badge.clone(), place))
                })
                .collect::<Vec<_>>();
            let list = contents(editor, rows.shown(), &drawn, &letters, w);
            let height = layout.height;
            let scale = Scale::new(&letters, height, w);
            let icons = icons.into_iter().filter_map(|(badge, room)| {
                let picture = w.use_asset::<Loader>(&badge.picture, cx).flatten()?;
                let size = badge.size(picture.size, room.size, scale);
                let corner = room.center() - point(size.width / 2., size.height / 2.);
                Some((picture, Bounds::new(corner, size)))
            });
            let icons = icons.collect();
            let fitter = Fitter {
                letters: &letters,
                height,
            };
            let places: Vec<_> = list.iter().map(|(at, ..)| *at).collect();
            let contents = fitter.fit(list, w, cx);
            // The mouse can hover over them.
            let clip = layout.clip;
            let places = places.into_iter().zip(&contents);
            let places = places.map(|(at, (fitted, bounds))| Place {
                at,
                bounds: bounds.intersect(&clip),
                hint: fitted.content.hint,
            });
            let mut rooms = drawn.rooms.borrow_mut();
            rooms.places = places.collect();
            let link = rooms.link.filter(|(_, follows)| *follows);
            let link = link.and_then(|(key, _)| {
                let mut places = rooms.places.iter();
                let place = places.find(|place| place.hint == Some(key))?;
                Some((CursorStyle::PointingHand, vec![place.bounds]))
            });
            drop(rooms);
            let cursors = cursors.into_iter().chain(link);
            let cursors = cursors
                .flat_map(|(cursor, parts)| parts.into_iter().map(move |part| (cursor, part)));
            let cursors = cursors.map(|(cursor, part)| {
                let part = part.intersect(&clip);
                (cursor, w.insert_hitbox(part, HitboxBehavior::Normal))
            });
            Some(Shown {
                cursors: cursors.collect(),
                contents,
                icons,
                clip,
                gutter: Bounds::from_corners(
                    point(area.left(), view.top()),
                    point(clip.left(), view.bottom()),
                ),
            })
        },
        |_, shown, w, cx| {
            let Some(shown) = shown else {
                return;
            };
            for (cursor, hitbox) in &shown.cursors {
                w.set_cursor_style(*cursor, hitbox);
            }
            let mask = ContentMask { bounds: shown.clip };
            w.with_content_mask(Some(mask), |w| {
                for (fitted, bounds) in &shown.contents {
                    fitted.paint(*bounds, w, cx);
                }
            });
            let mask = ContentMask {
                bounds: shown.gutter,
            };
            w.with_content_mask(Some(mask), |w| {
                for (Picture { image, .. }, bounds) in shown.icons {
                    let corners = Corners::default();
                    let _ = w.paint_image(bounds, bounds, corners, image, 0, false);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use decorations::spans::{Span, Spans};
    use serde_json::json;
    use std::rc::Rc;

    fn kind(order: usize, ranges: &[Range<usize>]) -> Drawing {
        let look = json!({ "gutter": { "picture": order.to_string() } });
        let span = |range: &Range<usize>| Span {
            range: range.clone(),
            own: None,
            says: None,
        };
        Drawing {
            whole: false,
            order,
            light: false,
            look: Rc::new(serde_json::from_value(look).unwrap()),
            spans: Rc::new(Spans::new(ranges.iter().map(span).collect())),
            own: Rc::from(vec![]),
        }
    }

    #[test]
    fn ranges_that_touch_share_a_box() {
        let list = [0..4, 2..3, 4..6, 8..9, 8..8];
        assert_eq!(joined(list.into_iter()), [0..6, 8..9]);
    }

    #[test]
    fn the_first_kind_has_the_icon_of_a_line() {
        let text = Rope::from("ab\ncd\nef\ngh");
        let kinds = [kind(2, &[0..1, 7..7]), kind(1, &[1..4, 4..4])];
        let found = badges(&kinds, &text, 0..4);
        let found: Vec<_> = found.iter().map(|(row, b)| (*row, &*b.picture)).collect();
        assert_eq!(found, [(0, "1"), (1, "1"), (2, "2")]);
    }
}
