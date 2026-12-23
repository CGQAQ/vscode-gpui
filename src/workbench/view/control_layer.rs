//! Boxes with the names of control characters. The editor leaves room for
//! them, but has only one color for everything between letters. The boxes are
//! below its text, or they would hide a cursor next to them.
use super::*;
use fonts::Letters;
use gpui::{
    App, Bounds, ContentMask, Pixels, ShapedLine, TextAlign, TextRun, canvas, fill, point, size,
};

const INK: u32 = 0xffffff;
const BACKGROUND: u32 = 0x960000;

/// The names of characters on the screen and their places.
fn places(
    editor: &EditorState,
    layout: &guide_layer::Layout,
    rows: impl Iterator<Item = usize>,
) -> Vec<(Bounds<Pixels>, String)> {
    let text = editor.text();
    let mut places = vec![];
    for row in rows {
        let Some(bounds) = editor.row_bounds(row) else {
            continue;
        };
        // A single line can be far longer than the window.
        let half = layout.height / 2.;
        let top = bounds.top().max(layout.clip.top()) + half;
        let bottom = bounds.bottom().min(layout.clip.bottom()) - half;
        let at = |x, y| editor.index_for_mouse_position(point(x, y)).0;
        let mut start = at(layout.clip.left(), top).saturating_sub(4);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let end = at(layout.clip.right(), bottom.max(top)) + 4;
        let mut from = start;
        for c in text.slice(start..).chars() {
            if from >= end {
                break;
            }
            let range = from..from + c.len_utf8();
            from = range.end;
            if let Some(name) = control_letters::label(c)
                && let Some(place) = editor.range_to_bounds(&range)
                && place.size.height <= layout.height
            {
                places.push((place, name));
            }
        }
    }
    places
}

/// The boxes. They go below the editor.
pub(in crate::workbench) fn under(
    state: &Entity<EditorState>,
    letters: Letters,
) -> impl IntoElement + use<> {
    layer(state, letters, |place, _, letters, w, _| {
        let height = (letters.size * 1.35).min(place.size.height);
        let top = place.top() + (place.size.height - height) / 2.;
        let frame = Bounds::new(point(place.left(), top), size(place.size.width, height));
        w.paint_quad(fill(frame, rgb(BACKGROUND)));
    })
}

/// The names. They go above the editor.
pub(in crate::workbench) fn over(
    state: &Entity<EditorState>,
    letters: Letters,
) -> impl IntoElement + use<> {
    layer(state, letters, |place, name, _, w, cx| {
        let _ = name.paint(
            place.origin,
            place.size.height,
            TextAlign::Left,
            None,
            w,
            cx,
        );
    })
}

type Paint = fn(Bounds<Pixels>, &ShapedLine, &Letters, &mut Window, &mut App);

fn layer(state: &Entity<EditorState>, letters: Letters, paint: Paint) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            let editor = state.read(cx);
            let layout = guide_layer::Layout::new(editor, &letters, w);
            let Some((layout, rows)) = layout.zip(editor.visible_row_range()) else {
                return;
            };
            let places = places(editor, &layout, guide_layer::visible_rows(editor, rows));
            let clip = ContentMask {
                bounds: layout.clip,
            };
            w.with_content_mask(Some(clip), |w| {
                for (place, name) in places {
                    let name = shape(name, &letters, w);
                    // The editor makes room a moment after the character is
                    // there.
                    if name.width <= place.size.width + px(0.5) {
                        paint(place, &name, &letters, w, cx);
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn shape(name: String, letters: &Letters, w: &Window) -> ShapedLine {
    let run = TextRun {
        len: name.len(),
        font: letters.font.clone(),
        color: rgb(INK).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    w.text_system()
        .shape_line(name.into(), letters.size, &[run], None)
}
