//! Arrows at the end of rows whose line goes on in the next row.
use super::*;
use gpui::{ShapedLine, TextAlign, TextRun};

const SIGN: &str = "↩";
/// What the component keeps free beside wrapped text. The scroll bar is there.
const MARGIN: f32 = 10.;

pub(super) struct Marks {
    sign: ShapedLine,
    places: Vec<Point<Pixels>>,
}

/// Where a mark begins: in the last column, or after text that reaches into it.
fn left(edge: Pixels, cell: Pixels, text: Option<Pixels>) -> Pixels {
    let column = edge - cell;
    text.map_or(column, |end| column.max(end.min(edge)))
}

impl Marks {
    pub(super) fn new(
        layout: &Layout,
        editor: &EditorState,
        rows: &[usize],
        letters: &Letters,
        w: &Window,
        cx: &App,
    ) -> Option<Self> {
        let places = places(layout, editor, rows);
        if places.is_empty() || layout.cell <= px(0.) {
            return None;
        }
        let space = theme::ink(cx, "editorWhitespace.foreground", 0xe3e4e229, 0x33333333);
        let color = theme::ink(cx, "editorWordWrapIndicator.foreground", space, space);
        let shape = |size| {
            let run = TextRun {
                len: SIGN.len(),
                font: letters.font.clone(),
                color: rgba(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            w.text_system().shape_line(SIGN.into(), size, &[run], None)
        };
        // Many fonts take it from another one, where it is wider than a letter.
        let mut sign = shape(letters.size);
        if sign.width > layout.cell {
            sign = shape(letters.size * (layout.cell / sign.width));
        }
        Some(Self { sign, places })
    }

    pub(super) fn paint(&self, height: Pixels, w: &mut Window, cx: &mut App) {
        for place in &self.places {
            let _ = (self.sign).paint(*place, height, TextAlign::Left, None, w, cx);
        }
    }
}

fn places(layout: &Layout, editor: &EditorState, rows: &[usize]) -> Vec<Point<Pixels>> {
    let (map, text) = (editor.display_map(), editor.text());
    let edge = layout.clip.right() - px(MARGIN);
    let mut places = vec![];
    for &row in rows {
        let Some((bounds, wraps)) = editor
            .row_bounds(row)
            .zip(map.buffer_line_to_display_row_range(row))
        else {
            continue;
        };
        let hidden = f32::from(layout.clip.top() - bounds.top()) / f32::from(layout.height);
        for visual in wraps.start + hidden.floor().max(0.) as usize..wraps.end.saturating_sub(1) {
            let top = bounds.top() + layout.height * (visual - wraps.start) as f32;
            if top >= layout.clip.bottom() {
                break;
            }
            // A row between two words ends with a space, so its last column
            // is free.
            let end = map.display_row_column_to_offset(visual + 1, 0);
            let last = text
                .slice(..end.min(text.len()))
                .chars_at(end)
                .reversed()
                .next();
            let after = last.filter(|c| !c.is_whitespace()).and_then(|c| {
                let start = end - c.len_utf8();
                let before = editor.range_to_bounds(&(start..start))?.left();
                let whole = editor.range_to_bounds(&(start..end))?;
                Some(if whole.size.height > layout.height {
                    before + layout.cell
                } else {
                    whole.right()
                })
            });
            places.push(point(left(edge, layout.cell, after), top));
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stay_in_one_column_unless_text_is_there() {
        let at = |text: Option<f32>| f32::from(left(px(100.), px(8.), text.map(px)));
        assert_eq!(at(None), 92.);
        assert_eq!(at(Some(40.)), 92.);
        assert_eq!(at(Some(96.)), 96.);
        assert_eq!(at(Some(130.)), 100.);
    }
}
