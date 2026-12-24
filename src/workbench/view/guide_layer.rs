//! Non-interactive editor marks. Read geometry after the editor has laid out
//! wrapped rows, inlays, lens spacers and folds for this frame.
use super::*;
use fonts::Letters;
use gpui::{App, Bounds, ContentMask, PathBuilder, Pixels, Point, canvas, fill, point, rgba, size};
use gpui_kit::component::input::Rope;
use guides::{Guides, Indentation, Whitespace};
mod bracket_guides;
mod indent_guides;
mod wrap_marks;
use std::{collections::HashMap, ops::Range};

pub(super) fn visible_rows(
    editor: &EditorState,
    mut rows: Range<usize>,
) -> impl Iterator<Item = usize> + '_ {
    let map = editor.display_map();
    std::iter::from_fn(move || {
        let index = rows.next()?;
        // Jump directly across a folded span, even when it contains millions of lines.
        if rows.start < rows.end
            && map.is_buffer_line_hidden(rows.start)
            && let Some(span) = map.buffer_line_to_display_row_range(index)
        {
            let mut next = span.end;
            while next < map.display_row_count() && map.is_spacer_row(next) {
                next += 1;
            }
            rows.start = if next >= map.display_row_count() {
                rows.end
            } else {
                rows.start.max(map.display_row_to_buffer_line(next))
            };
        }
        Some(index)
    })
}

#[derive(Debug)]
struct Mark {
    center: Point<Pixels>,
    tab: bool,
}

pub(super) struct Layout {
    pub(super) clip: Bounds<Pixels>,
    pub(super) origin: Pixels,
    pub(super) cell: Pixels,
    column: Pixels,
    pub(super) height: Pixels,
}

impl Layout {
    pub(super) fn new(editor: &EditorState, letters: &Letters, window: &Window) -> Option<Self> {
        let viewport = editor.input_bounds();
        let offset = editor.text_origin_offset()?;
        if offset >= viewport.size.width {
            return None;
        }
        Some(Self {
            clip: Bounds::from_corners(
                viewport.origin + point(offset, px(0.)),
                viewport.bottom_right(),
            ),
            origin: editor.text_bounds()?.left() + offset,
            cell: letters.width(' ', window),
            column: letters.width('n', window),
            height: editor.line_height()?,
        })
    }

    /// Whether a line at this place stays left of the text of wrapped lines.
    /// GPUI may cap or drop their indentation.
    fn reaches_wraps(
        &self,
        editor: &EditorState,
        row: usize,
        bounds: Bounds<Pixels>,
        x: Pixels,
    ) -> bool {
        if bounds.size.height <= self.height {
            return true;
        }
        let map = editor.display_map();
        map.buffer_line_to_display_row_range(row)
            .filter(|span| span.len() > 1)
            .and_then(|span| {
                let offset = map.display_row_column_to_offset(span.start + 1, 0);
                editor.range_to_bounds(&(offset..offset))
            })
            .is_some_and(|caret| x + px(1.) <= caret.left())
    }

    fn paint_indents(
        &self,
        editor: &EditorState,
        style: Indentation,
        colors: &[[u32; 2]],
        rows: &[usize],
        taken: &HashMap<usize, bracket_guides::Taken>,
        window: &mut Window,
    ) {
        if colors.is_empty() || self.cell <= px(0.) {
            return;
        }
        let step = self.cell * style.step as f32;
        let start = (f32::from(self.clip.left() - self.origin) / f32::from(step))
            .floor()
            .max(0.) as usize;
        let caret = if style.highlight {
            editor.cursor_position().line as usize
        } else {
            usize::MAX
        };
        let guides = indent_guides::guides(
            editor.text(),
            style.tab_size,
            style.step,
            rows,
            caret,
            style.off_side,
        );
        for (&row, guide) in rows.iter().zip(guides) {
            if guide.depth <= start {
                continue;
            }
            let Some(bounds) = editor.row_bounds(row) else {
                continue;
            };
            let taken = taken.get(&row);
            let has_active = style.always || taken.is_none();
            for level in start..guide.depth {
                let column = level * style.step;
                if taken.is_some_and(|taken| taken.columns.contains(&column)) {
                    continue;
                }
                let x = self.origin + step * level as f32;
                if x >= self.clip.right() {
                    break;
                }
                // Never paint through the first glyph of a wrapped line.
                let height = if self.reaches_wraps(editor, row, bounds, x) {
                    bounds.size.height
                } else {
                    self.height.min(bounds.size.height)
                };
                let is_active = has_active && guide.active_depth == Some(level + 1);
                let active = usize::from(is_active);
                let color = colors[level % colors.len()][active];
                window.paint_quad(fill(
                    Bounds::new(point(x, bounds.top()), size(px(1.), height)),
                    rgba(color),
                ));
            }
        }
    }

    fn markers(&self, editor: &EditorState, mode: Whitespace) -> Vec<Mark> {
        let mut marks = Vec::new();
        if mode == Whitespace::None {
            return marks;
        }
        let mut selections = Vec::new();
        if mode == Whitespace::Selection {
            selections = editor
                .selections()
                .into_iter()
                .map(|(r, _)| r)
                .filter(|r| !r.is_empty())
                .collect();
            if selections.is_empty() {
                return marks;
            }
            selections.sort_by_key(|r| r.start);
        }
        let text = editor.text();
        let map = editor.display_map();
        let Some(visible) = editor.visible_row_range() else {
            return marks;
        };
        for index in visible_rows(editor, visible) {
            let Some(row) = editor.row_bounds(index) else {
                continue;
            };
            let Some(wraps) = map.buffer_line_to_display_row_range(index) else {
                continue;
            };
            let first = (f32::from(self.clip.top() - row.top()) / f32::from(self.height))
                .floor()
                .max(0.) as usize;
            for visual in (wraps.start + first)..wraps.end {
                let y = row.top() + self.height * (visual - wraps.start) as f32;
                if y >= self.clip.bottom() {
                    break;
                }
                let more = visual + 1 < wraps.end;
                if mode == Whitespace::Trailing && more {
                    continue;
                }
                let span = map.display_row_column_to_offset(visual, 0)
                    ..map.display_row_column_to_offset(visual, text.len());
                if span.is_empty() || span.end > text.len() {
                    continue;
                }
                let center = y + self.height / 2.;
                let mut scan = span.clone();
                // A single unwrapped line can be very long. Bound the scan by
                // the actual visible bytes, leaving room for partially shown cells.
                if span.len() > 256 {
                    let at = |x| editor.index_for_mouse_position(point(x, center)).0;
                    scan.start = scan.start.max(at(self.clip.left()).saturating_sub(4));
                    scan.end = scan.end.min(at(self.clip.right()).saturating_add(4));
                }
                if scan.is_empty() {
                    continue;
                }
                if mode == Whitespace::Selection
                    && !selections
                        .iter()
                        .any(|r| r.end > scan.start && r.start < scan.end)
                {
                    continue;
                }
                for index in spaces(text, span, scan, mode, &selections, more) {
                    let tab = text.byte(index) == b'\t';
                    let Some(bounds) = editor.range_to_bounds(&(index..index + 1)) else {
                        continue;
                    };
                    let mut x = bounds.left() + self.cell / 2.;
                    // A hint anchored to a space can be inside its caret range.
                    // Locate the text cell on the correct side of that hint.
                    if !tab
                        && bounds.size.width > self.cell * 1.25
                        && bounds.size.height <= self.height
                        && editor
                            .index_for_mouse_position(point(
                                bounds.left() + self.cell * 0.8,
                                center,
                            ))
                            .0
                            <= index
                    {
                        x = bounds.right() - self.cell / 2.;
                    }
                    if x + self.cell / 2. > self.clip.left()
                        && x - self.cell / 2. < self.clip.right()
                    {
                        marks.push(Mark {
                            center: point(x, center),
                            tab,
                        });
                    }
                }
            }
        }
        marks
    }
}

// As in Code OSS, cycle only through complete, nontransparent color pairs.
fn indent_palette(cx: &App) -> Vec<[u32; 2]> {
    let base = theme::ink(cx, "editorIndentGuide.background", 0x404040ff, 0xd3d3d3ff);
    let active = theme::ink(
        cx,
        "editorIndentGuide.activeBackground",
        0x707070ff,
        0x939393ff,
    );
    macro_rules! pair {
        ($n:literal, $bg:expr, $fg:expr) => {
            [
                theme::ink(cx, concat!("editorIndentGuide.background", $n), $bg, $bg),
                theme::ink(
                    cx,
                    concat!("editorIndentGuide.activeBackground", $n),
                    $fg,
                    $fg,
                ),
            ]
        };
    }
    [
        pair!("1", base, active),
        pair!("2", 0, 0),
        pair!("3", 0, 0),
        pair!("4", 0, 0),
        pair!("5", 0, 0),
        pair!("6", 0, 0),
    ]
    .into_iter()
    .filter(|pair| pair.iter().all(|c| c & 0xff != 0))
    .collect()
}

// The scan is clipped horizontally, but boundaries and trailing runs belong
// to the entire visual row, not the clipped substring.
fn spaces<'a>(
    text: &'a Rope,
    span: Range<usize>,
    scan: Range<usize>,
    mode: Whitespace,
    selections: &'a [Range<usize>],
    more: bool,
) -> impl Iterator<Item = usize> + 'a {
    let blank = |c: &u8| matches!(*c, b' ' | b'\t');
    let edges = matches!(mode, Whitespace::Trailing | Whitespace::Boundary);
    let leading = if mode == Whitespace::Boundary {
        text.bytes_at(span.start)
            .take(span.len())
            .take_while(blank)
            .count()
    } else {
        0
    };
    let trailing = if edges {
        text.bytes_at(span.end)
            .reversed()
            .take(span.len())
            .take_while(blank)
            .count()
    } else {
        0
    };
    let mut selected = selections.partition_point(|r| r.end <= scan.start);
    text.bytes_at(scan.start)
        .take(scan.len())
        .enumerate()
        .filter_map(move |(offset, b)| {
            if !blank(&b) {
                return None;
            }
            let i = scan.start + offset;
            let show = match mode {
                Whitespace::All => true,
                Whitespace::None => false,
                Whitespace::Selection => {
                    while selections.get(selected).is_some_and(|r| r.end <= i) {
                        selected += 1;
                    }
                    selections.get(selected).is_some_and(|r| r.contains(&i))
                }
                Whitespace::Trailing => !more && i >= span.end - trailing,
                Whitespace::Boundary if b == b'\t' => true,
                Whitespace::Boundary if more && i + 1 == span.end => {
                    i > span.start && blank(&text.byte(i - 1))
                }
                Whitespace::Boundary => {
                    i < span.start + leading
                        || i >= span.end - trailing
                        || text.byte(i - 1) == b' '
                        || text.byte(i + 1) == b' '
                }
            };
            show.then_some(i)
        })
}

pub(in crate::workbench) fn layer(
    state: &Entity<EditorState>,
    letters: Letters,
    guides: Guides,
    brackets: Option<Entity<brackets::Brackets>>,
    anchor: Option<usize>,
) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let editor = state.read(cx);
            let Some(layout) = Layout::new(editor, &letters, window) else {
                return;
            };
            let marks = layout.markers(editor, guides.whitespace);
            // A selection anchor is a bar in front of its character.
            let anchor = anchor
                .filter(|at| *at <= editor.text().len())
                .and_then(|at| editor.range_to_bounds(&(at..at)));
            if marks.is_empty()
                && guides.rulers.is_empty()
                && guides.indentation.is_none()
                && guides.brackets.is_none()
                && !guides.wraps
                && anchor.is_none()
            {
                return;
            }
            let rows: Vec<_> = match editor.visible_row_range() {
                Some(rows) => visible_rows(editor, rows).collect(),
                None => vec![],
            };
            let lines = guides.brackets.zip(brackets.as_ref());
            let lines = lines.and_then(|(style, brackets)| {
                bracket_guides::Lines::read(editor, brackets.read(cx), style)
            });
            let taken = lines.as_ref().map(|lines| lines.taken(&rows));
            let taken = taken.unwrap_or_default();
            let color = rgba(theme::ink(
                cx,
                "editorWhitespace.foreground",
                0xe3e4e229,
                0x33333333,
            ));
            let ruler = theme::ink(cx, "editorRuler.foreground", 0x5a5a5aff, 0xd3d3d3ff);
            let indent_colors = guides.indentation.map(|_| indent_palette(cx));
            let wraps = guides
                .wraps
                .then(|| wrap_marks::Marks::new(&layout, editor, &rows, &letters, window, cx));
            let clip = layout.clip;
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                if let (Some(style), Some(colors)) = (guides.indentation, &indent_colors) {
                    layout.paint_indents(editor, style, colors, &rows, &taken, window);
                }
                if let Some(lines) = &lines {
                    lines.paint(&layout, editor, &rows, window);
                }
                for guide in &guides.rulers {
                    let x = layout.origin + layout.column * guide.column as f32;
                    if x >= clip.right() {
                        break;
                    }
                    if x + px(1.) > clip.left() {
                        window.paint_quad(fill(
                            Bounds::new(point(x, clip.top()), size(px(1.), clip.size.height)),
                            rgba(guide.color.unwrap_or(ruler)),
                        ));
                    }
                }
                if let Some(at) = anchor {
                    window.paint_quad(fill(
                        Bounds::new(at.origin, size(px(2.), layout.height)),
                        rgba(0x007accff),
                    ));
                }
                let radius = (layout.cell / 7.).max(px(0.65));
                let mut arrows = PathBuilder::stroke(radius);
                let mut has_arrows = false;
                for Mark { center, tab } in marks {
                    if tab {
                        let tip = center + point(layout.cell * 0.4, px(0.));
                        let wing = layout.cell * 0.28;
                        arrows.move_to(center - point(layout.cell * 0.43, px(0.)));
                        arrows.line_to(tip);
                        arrows.move_to(tip - point(wing, wing));
                        arrows.line_to(tip);
                        arrows.line_to(tip + point(-wing, wing));
                        has_arrows = true;
                    } else {
                        let bounds = Bounds::new(
                            center - point(radius, radius),
                            size(radius * 2., radius * 2.),
                        );
                        window.paint_quad(fill(bounds, color).corner_radii(radius));
                    }
                }
                if has_arrows && let Ok(path) = arrows.build() {
                    window.paint_path(path, color);
                }
            });
            if let Some(wraps) = wraps.flatten() {
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    wraps.paint(layout.height, window, cx)
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_whitespace_preserves_byte_offsets_and_selection_boundaries() {
        let t = Rope::from("  x y  z\t🔵  ");
        let scan = |mode| {
            spaces(&t, 0..t.len(), 0..t.len(), mode, &[1..3, 6..14], false).collect::<Vec<_>>()
        };
        assert_eq!(scan(Whitespace::All), [0, 1, 3, 5, 6, 8, 13, 14]);
        assert_eq!(scan(Whitespace::Selection), [1, 6, 8, 13]);
        assert_eq!(scan(Whitespace::Trailing), [13, 14]);
        assert_eq!(scan(Whitespace::Boundary), [0, 1, 5, 6, 8, 13, 14]);
        assert!(scan(Whitespace::None).is_empty());
        assert_eq!(
            spaces(&t, 0..t.len(), 3..7, Whitespace::Boundary, &[], false).collect::<Vec<_>>(),
            [5, 6]
        );
    }

    #[test]
    fn soft_wrapping_does_not_invent_trailing_whitespace() {
        let t = Rope::from("foo bar   ");
        assert_eq!(
            spaces(&t, 0..4, 0..4, Whitespace::Boundary, &[], true).count(),
            0
        );
        assert_eq!(
            spaces(&t, 4..9, 4..9, Whitespace::Trailing, &[], true).count(),
            0
        );
        assert_eq!(
            spaces(&t, 9..10, 9..10, Whitespace::Trailing, &[], false).count(),
            1
        );
    }
}
