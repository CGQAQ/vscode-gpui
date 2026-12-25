//! What an editor shows beside and behind its lines: their numbers, the line
//! of the cursor, and controls to fold them.
use super::*;
use document::LineNumbers;
use fonts::Letters;
use gpui::{
    App, BorderStyle, Bounds, ContentMask, Empty, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, ShapedLine, TextAlign, TextStyle, TransformationMatrix, canvas, fill, outline, point,
    rgba, size,
};
use gpui_kit::{
    base::{Scrollbar, input::EditorLineNumberRenderer},
    component::input::{InputHitArea, RopeExt},
};
use source_editor::{FOLD_COLUMN, GAP, label_for};
use std::{collections::BTreeMap, rc::Rc};

const ICON: f32 = 16.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Controls {
    Always,
    Hover,
    Never,
}

/// The number of an empty last line.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ending {
    On,
    Off,
    Dimmed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Lines {
    pub(super) numbers: LineNumbers,
    least: usize,
    ending: Ending,
    /// Whether to mark the line of the cursor in the text and beside it.
    pub(super) text: bool,
    gutter: bool,
    only_focused: bool,
    pub(in crate::workbench) folding: bool,
    controls: Controls,
    shade_folds: bool,
    unfold_after_end: bool,
    /// Whether to underline problems.
    pub(super) underline: bool,
}

impl settings::Settings {
    /// Whether there is a column for breakpoints beside the numbers.
    pub(in crate::workbench) fn has_icon_column(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> bool {
        self.at(path, "editor.glyphMargin", language) != false
    }

    pub(in crate::workbench) fn lines(
        &self,
        path: Option<&Path>,
        language: &str,
        readonly: bool,
    ) -> Lines {
        let get = |key| self.at(path, key, language);
        let highlight = get("editor.renderLineHighlight").as_str();
        Lines {
            numbers: self.line_numbers(path, language),
            least: get("editor.lineNumbersMinChars")
                .as_u64()
                .map_or(5, |least| least.clamp(1, 300) as usize),
            ending: match get("editor.renderFinalNewline").as_str() {
                Some("on") => Ending::On,
                Some("off") => Ending::Off,
                Some("dimmed") => Ending::Dimmed,
                _ if cfg!(target_os = "linux") => Ending::Dimmed,
                _ => Ending::On,
            },
            text: !matches!(highlight, Some("none" | "gutter")),
            gutter: matches!(highlight, Some("gutter" | "all")),
            only_focused: get("editor.renderLineHighlightOnlyWhenFocus") == true,
            folding: get("editor.folding") != false,
            controls: match get("editor.showFoldingControls").as_str() {
                Some("always") => Controls::Always,
                Some("never") => Controls::Never,
                _ => Controls::Hover,
            },
            shade_folds: get("editor.foldingHighlight") != false,
            unfold_after_end: get("editor.unfoldOnClickAfterEndOfLine") == true,
            underline: match get("editor.renderValidationDecorations").as_str() {
                _ if get("problems.visibility") == false => false,
                Some("on") => true,
                Some("off") => false,
                _ => !readonly,
            },
        }
    }
}

impl Lines {
    /// A text with nothing around it, such as that of Output.
    pub(super) fn plain() -> Self {
        Self {
            numbers: LineNumbers::Off,
            least: 1,
            ending: Ending::On,
            text: false,
            gutter: false,
            only_focused: false,
            folding: false,
            controls: Controls::Never,
            shade_folds: false,
            unfold_after_end: false,
            underline: false,
        }
    }

    /// Whether there are arrows to fold code.
    pub(super) fn has_controls(&self) -> bool {
        self.folding && self.controls != Controls::Never
    }

    /// Two columns of numbers in place of its own, and nothing to fold.
    pub(super) fn for_comparison(self, digits: usize) -> Self {
        Self {
            least: digits,
            folding: false,
            ..self
        }
    }

    /// What VS Code always uses in the cells of a notebook.
    pub(in crate::workbench) fn in_cell(self, numbers: bool) -> Self {
        Self {
            numbers: if numbers {
                LineNumbers::On
            } else {
                LineNumbers::Off
            },
            least: 3,
            folding: false,
            only_focused: true,
            underline: true,
            ..self
        }
    }
}

fn digits(lines: usize) -> usize {
    (lines.max(1).ilog10() as usize + 1).clamp(3, 9)
}

/// Colors of the line with the cursor, and the width of its border.
#[derive(Debug, PartialEq)]
struct Current {
    background: u32,
    border: u32,
    width: f32,
}

impl Current {
    fn new(focused: bool, cx: &App) -> Self {
        let kind = cx.global::<theme::Active>().kind.as_str();
        let border = match kind {
            "hcDark" => 0xf38518ff,
            "hcLight" => 0x0f4a85ff,
            _ => 0x282828ff,
        };
        let light = if kind == "hcLight" {
            border
        } else {
            0xeeeeeeff
        };
        let active = theme::ink(cx, "editor.lineHighlightBackground", 0, 0);
        let key = "editor.lineHighlightBorder";
        // A border would hide a background, unless the theme asks for both.
        let bordered = active & 0xff != 0xff || theme::defines(cx, key);
        Self {
            background: if focused {
                active
            } else {
                theme::ink(cx, "editor.inactiveLineHighlightBackground", active, active)
            },
            border: if bordered {
                theme::ink(cx, key, border, light)
            } else {
                0
            },
            width: if kind.starts_with("hc") { 1. } else { 2. },
        }
    }
}

pub(super) fn is_focused(editor: &EditorState, w: &Window, cx: &App) -> bool {
    // Desktop checks run behind the user's own windows.
    editor.focus_handle(cx).is_focused(w) && (w.is_window_active() || services::smoke_test())
}

/// The gutter that the component draws itself. It keeps the space for the
/// numbers, but `over` draws them.
pub(in crate::workbench) fn gutter(lines: &Lines, count: usize, size: Pixels) -> GutterStyle {
    let clear = gpui::Hsla::transparent_black();
    let own = digits(count);
    let size = if lines.numbers == LineNumbers::Off {
        px(1.)
    } else {
        size * (own.max(lines.least) as f32 / own as f32)
    };
    GutterStyle::default()
        .with_gap(px(GAP))
        .with_line_number_color(clear)
        .with_active_line_number_color(clear)
        .with_line_number_font_size(size)
}

/// Place this in front of the editor, in the same container. It runs after
/// the editor has rendered and before it is painted.
pub(in crate::workbench) fn under(
    state: &Entity<EditorState>,
    lines: Lines,
    hide_caret: bool,
) -> impl IntoElement + use<> {
    let (editor, state) = (state.clone(), state.clone());
    canvas(
        move |_, _, cx| {
            let style = cursor_layer::style(hide_caret, &lines, cx);
            let shade = theme::ink(cx, "editor.foldBackground", 0, 0);
            let mark = match theme::ink(cx, "editor.foldPlaceholderForeground", 0, 0) {
                0 => theme::ink(cx, "editor.foreground", 0xffffffff, 0x000000ff),
                mark => mark,
            };
            editor.update(cx, |state, cx| {
                state.set_editor_style(style);
                // A comparison has a control in place of the lines it hides.
                let shades = lines.folding && lines.shade_folds;
                state.set_fold_background(shades.then(|| rgba(shade).into()), cx);
                let render = move |_| {
                    let mark = div().px(px(3.)).text_color(rgba(mark));
                    mark.child("⋯").into_any_element()
                };
                let render = lines.folding.then(|| Rc::new(render) as Rc<_>);
                state.set_fold_placeholder_renderer(render, cx);
            });
        },
        move |_, _, w, cx| highlight(state.read(cx), &lines, w, cx),
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn highlight(editor: &EditorState, lines: &Lines, w: &mut Window, cx: &App) {
    let focused = is_focused(editor, w, cx);
    let selecting = editor
        .selections()
        .iter()
        .any(|(range, _)| !range.is_empty());
    let text = lines.text && !selecting;
    if !text && !lines.gutter || lines.only_focused && !focused {
        return;
    }
    let (Some(offset), Some(height)) = (editor.text_origin_offset(), editor.line_height()) else {
        return;
    };
    let view = editor.input_bounds();
    let colors = Current::new(focused, cx);
    let edge = view.left() + offset;
    let left = if lines.gutter { view.left() } else { edge };
    let right = if text {
        view.right() - Scrollbar::width()
    } else {
        edge
    };
    // Each line with a cursor, and the rows of it that have one.
    let mut rows = BTreeMap::<usize, Vec<Pixels>>::new();
    for (range, reversed) in editor.selections().iter().take(1000) {
        let caret = if *reversed { range.start } else { range.end };
        let line = editor.text().offset_to_point(caret).row;
        if let Some(bounds) = editor.range_to_bounds(&(caret..caret)) {
            rows.entry(line).or_default().push(bounds.top());
        }
    }
    w.with_content_mask(Some(ContentMask { bounds: view }), |w| {
        for (line, mut tops) in rows {
            let Some(row) = editor.row_bounds(line) else {
                continue;
            };
            let across = |top, height| Bounds::new(point(left, top), size(right - left, height));
            if colors.background & 0xff != 0 {
                w.paint_quad(fill(
                    across(row.top(), row.size.height),
                    rgba(colors.background),
                ));
            }
            tops.dedup();
            for top in tops.into_iter().filter(|_| colors.border & 0xff != 0) {
                let frame = outline(across(top, height), rgba(colors.border), BorderStyle::Solid);
                w.paint_quad(frame.border_widths(px(colors.width)));
            }
        }
    });
}

/// One number, and where it goes.
type Label = (ShapedLine, gpui::Point<Pixels>);

/// Place this over the editor.
pub(in crate::workbench) fn over(
    state: &Entity<EditorState>,
    lines: Lines,
    letters: Letters,
) -> impl IntoElement + use<> {
    let (editor, state) = (state.clone(), state.clone());
    canvas(
        move |_, w, cx| labels(editor.read(cx), &lines, &letters, w, cx),
        move |_, labels, w, cx| {
            let editor = state.read(cx);
            let (view, height) = (editor.input_bounds(), editor.line_height());
            let folds = folds(editor, &lines, w);
            w.with_content_mask(Some(ContentMask { bounds: view }), |w| {
                for (text, origin) in labels {
                    let height = height.unwrap_or_default();
                    let _ = text.paint(origin, height, TextAlign::Left, None, w, cx);
                }
                let color = theme::ink(
                    cx,
                    "editorGutter.foldingControlForeground",
                    0xc5c5c5ff,
                    0x424242ff,
                );
                for (_, bounds, folded) in folds {
                    let (name, data) = if folded {
                        ("editor-fold-closed", icons::CHEVRON_RIGHT)
                    } else {
                        ("editor-fold-open", icons::CHEVRON_DOWN)
                    };
                    let turn = TransformationMatrix::default();
                    let _ = w.paint_svg(
                        bounds,
                        name.into(),
                        Some(data),
                        turn,
                        rgba(color).into(),
                        cx,
                    );
                }
            });
            listen(&state, &lines, w);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Where the numbers are.
pub(super) fn column(
    editor: &EditorState,
    lines: &Lines,
    letters: &Letters,
    w: &Window,
) -> Option<(Pixels, Pixels)> {
    let offset = editor.text_origin_offset()?;
    if lines.numbers == LineNumbers::Off {
        return None;
    }
    let style = TextStyle {
        font_family: letters.font.family.clone(),
        font_features: letters.font.features.clone(),
        font_fallbacks: letters.font.fallbacks.clone(),
        font_weight: letters.font.weight,
        font_size: letters.size.into(),
        ..Default::default()
    };
    let wanted = digits(editor.text().lines_len()).max(lines.least);
    let (width, _) = GutterStyle::default().measure_line_numbers(wanted, &style, w);
    let fold = if lines.folding { FOLD_COLUMN } else { 0. };
    let right = editor.input_bounds().left() + offset - px(GAP + fold);
    Some((right - width, right))
}

/// The left edge of the numbers, or where they would be.
pub(super) fn numbers_left(
    editor: &EditorState,
    lines: &Lines,
    letters: &Letters,
    w: &Window,
) -> Option<Pixels> {
    if let Some((left, _)) = column(editor, lines, letters, w) {
        return Some(left);
    }
    let fold = if lines.folding { FOLD_COLUMN } else { 0. };
    let text = editor.input_bounds().left() + editor.text_origin_offset()?;
    Some(text - px(GAP + fold))
}

fn labels(
    editor: &EditorState,
    lines: &Lines,
    letters: &Letters,
    w: &mut Window,
    cx: &App,
) -> Vec<Label> {
    let mut labels = Vec::new();
    let (Some(rows), Some(height), Some(offset)) = (
        editor.visible_row_range(),
        editor.line_height(),
        editor.text_origin_offset(),
    ) else {
        return labels;
    };
    if lines.numbers == LineNumbers::Off {
        return labels;
    }
    let view = editor.input_bounds();
    let last = editor.text().lines_len();
    let caret = editor.cursor_position().line as usize + 1;
    let colors = theme::palette(cx);
    let opaque = |color: u32| color << 8 | 0xff;
    let color = |key, usual| rgba(theme::ink(cx, key, usual, usual));
    let usual = color("editorLineNumber.foreground", opaque(colors.line_number));
    let active = color("editorLineNumber.activeForeground", opaque(colors.text));
    let mut faint = usual;
    faint.a *= 0.4;
    let faint = theme::named_color(cx, "editorLineNumber.dimmedForeground", colors.editor)
        .map_or(faint, |color| rgba(opaque(color)));
    let gutter = |current: gpui::Rgba| {
        GutterStyle::default()
            .with_line_number_color(usual.into())
            .with_active_line_number_color(current.into())
    };
    let style = TextStyle {
        font_family: letters.font.family.clone(),
        font_features: letters.font.features.clone(),
        font_fallbacks: letters.font.fallbacks.clone(),
        font_weight: letters.font.weight,
        font_size: letters.size.into(),
        ..Default::default()
    };
    let wanted = digits(last).max(lines.least);
    let (width, _) = gutter(active).measure_line_numbers(wanted, &style, w);
    let fold = if lines.folding { FOLD_COLUMN } else { 0. };
    let right = view.left() + offset - px(GAP + fold);
    // Without anything after the last line break, there is no real line.
    let empty = last > 1 && editor.text().line_start_offset(last - 1) == editor.text().len();
    for index in guide_layer::visible_rows(editor, rows) {
        let line = index + 1;
        let is_ending = empty && line == last;
        if is_ending && lines.ending == Ending::Off {
            continue;
        }
        let Some(number) = label_for(lines.numbers, line, caret, last) else {
            continue;
        };
        let Some(bounds) = editor.row_bounds(index) else {
            continue;
        };
        if bounds.top() >= view.bottom() || bounds.top() + height <= view.top() {
            continue;
        }
        let current = line == caret;
        let text = if is_ending && lines.ending == Ending::Dimmed {
            gutter(faint).shape_line_number(number, true, &style, w, cx)
        } else {
            gutter(active).shape_line_number(number, current, &style, w, cx)
        };
        let x = if current && lines.numbers == LineNumbers::Relative {
            right - width
        } else {
            right - text.width
        };
        labels.push((text, point(x, bounds.top())));
    }
    labels
}

/// Where the controls to fold are, as far as they are visible.
pub(super) fn folds(
    editor: &EditorState,
    lines: &Lines,
    w: &Window,
) -> Vec<(usize, Bounds<Pixels>, bool)> {
    let (Some(rows), Some(height), Some(offset)) = (
        editor.visible_row_range(),
        editor.line_height(),
        editor.text_origin_offset(),
    ) else {
        return Vec::new();
    };
    if !lines.has_controls() {
        return Vec::new();
    }
    let view = editor.input_bounds();
    let beside = Bounds::new(view.origin, size(offset, view.size.height));
    let all = lines.controls == Controls::Always || beside.contains(&w.mouse_position());
    let left = view.left() + offset - px(GAP + FOLD_COLUMN) + px((FOLD_COLUMN - ICON) / 2.);
    let known = editor.fold_candidates();
    guide_layer::visible_rows(editor, rows)
        .filter(|row| {
            known
                .binary_search_by_key(row, |fold| fold.start_line)
                .is_ok()
        })
        .filter_map(|row| {
            let folded = editor.display_map().is_folded_at(row);
            let bounds = editor.row_bounds(row).filter(|_| all || folded)?;
            let top = bounds.top() + (height - px(ICON)) / 2.;
            let bounds = Bounds::new(point(left, top), size(px(ICON), px(ICON)));
            Some((row, bounds, folded))
        })
        .collect()
}

fn listen(state: &Entity<EditorState>, lines: &Lines, w: &mut Window) {
    if lines.folding && lines.controls == Controls::Never {
        let state = state.clone();
        w.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            let editor = state.read(cx);
            let Some(offset) = editor.text_origin_offset().filter(|_| phase.capture()) else {
                return;
            };
            let view = editor.input_bounds();
            let right = view.left() + offset - px(GAP);
            let at = event.position;
            if view.contains(&at) && at.x < right && at.x >= right - px(FOLD_COLUMN) {
                cx.stop_propagation();
            }
        });
    }
    if lines.folding && lines.unfold_after_end {
        let state = state.clone();
        w.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if !phase.bubble() || event.button != MouseButton::Left || event.click_count != 1 {
                return;
            }
            if let Some(line) = folded_end(state.read(cx), event.position) {
                state.update(cx, |state, cx| state.set_folded(line, false, cx));
            }
        });
    }
}

/// The folded line behind whose end a click has set the cursor.
fn folded_end(editor: &EditorState, at: gpui::Point<Pixels>) -> Option<usize> {
    let hit = editor.hit_test(at)?;
    let InputHitArea::Text { offset, .. } = hit.area else {
        return None;
    };
    let line = hit.row.filter(|_| !hit.spacer)?;
    let end = editor.text().line_end_offset(line);
    let clicked = editor.selected_range() == (end..end) && offset == end;
    let behind = at.x > editor.range_to_bounds(&(end..end))?.right();
    (clicked && behind && editor.display_map().is_folded_at(line)).then_some(line)
}

/// The component draws its controls only near the mouse, so leave them out.
pub(super) fn no_fold_icon() -> gpui_kit::base::input::FoldIconRenderer {
    Rc::new(|_, _| Empty.into_any_element())
}

/// The settings of this file that take a number.
pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    fonts::typed(vec![
        (
            "editor.lineNumbersMinChars",
            "Editor · Line Numbers Min Chars",
            "Digits to keep space for beside the text.",
            json!(5),
            Some((1., 300.)),
        ),
        (
            "editor.cursorHeight",
            "Editor · Cursor Height",
            "Height of a line cursor in pixels. With 0 it is as high as the line.",
            json!(0),
            Some((0., 100.)),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_choose_what_is_shown_beside_lines() {
        let mut settings = settings::Settings::default();
        let lines = settings.lines(None, "", false);
        assert_eq!((lines.text, lines.gutter, lines.least), (true, false, 5));
        assert_eq!(lines.controls, Controls::Hover);
        assert!(lines.shade_folds && lines.underline && !lines.unfold_after_end);
        assert!(!settings.lines(None, "", true).underline);

        settings.user = json!({
            "editor.renderLineHighlight": "all", "editor.renderFinalNewline": "off",
            "editor.showFoldingControls": "never", "editor.lineNumbersMinChars": 0,
            "[rust]": {"editor.renderLineHighlight": "none", "editor.renderValidationDecorations": "on"}
        });
        let lines = settings.lines(None, "", false);
        assert_eq!((lines.text, lines.gutter, lines.least), (true, true, 1));
        assert_eq!(lines.ending, Ending::Off);
        assert_eq!(lines.controls, Controls::Never);
        let lines = settings.lines(None, "rust", true);
        assert!(!lines.text && !lines.gutter && lines.underline);
        settings.user = json!({"editor.renderLineHighlight": "gutter"});
        let lines = settings.lines(None, "", false);
        assert_eq!((lines.text, lines.gutter), (false, true));
        settings.user =
            json!({"editor.renderValidationDecorations": "on", "problems.visibility": false});
        assert!(!settings.lines(None, "", false).underline);
    }

    #[test]
    fn numbers_take_at_least_the_wanted_space() {
        let mut lines = settings::Settings::default().lines(None, "", false);
        let size = |lines: &Lines, count| gutter(lines, count, px(12.)).line_number_font_size();
        assert_eq!(size(&lines, 10), Some(px(20.).into()));
        assert_eq!(size(&lines, 100_000), Some(px(12.).into()));
        lines.least = 1;
        assert_eq!(size(&lines, 10), Some(px(12.).into()));
        lines.numbers = LineNumbers::Off;
        assert_eq!(size(&lines, 10), Some(px(1.).into()));
    }
}
