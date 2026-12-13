//! Shared presentation for local and provider-backed text editors.
use super::*;
use document::LineNumbers;
use gpui::{TextAlign, TextStyle, canvas, point};
use gpui_kit::{
    base::input::EditorLineNumberRenderer,
    component::{ActiveTheme, input::RopeExt},
};
use typography::Metrics;

const GAP: f32 = 10.;
// The fold affordance sits between the label and the text in gpui-base 0.13.
const FOLD_COLUMN: f32 = 18.;

fn label_for(mode: LineNumbers, line: usize, caret: usize, last: usize) -> Option<usize> {
    match mode {
        LineNumbers::Off => None,
        LineNumbers::Relative if line != caret => Some(line.abs_diff(caret)),
        LineNumbers::Interval if line != caret && line != last && !line.is_multiple_of(10) => None,
        _ => Some(line),
    }
}

impl Workbench {
    pub(super) fn source_editor(
        &self,
        state: &Entity<EditorState>,
        metrics: Metrics,
        mode: LineNumbers,
        folding: bool,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let owner = cx.weak_entity();
        let gutter = GutterStyle::default()
            .with_gap(px(GAP))
            .with_line_number_color(rgb(colors.line_number).into())
            .with_active_line_number_color(rgb(colors.text).into());
        // Disabling GPUI's entire number lane would also disable breakpoint hit
        // targets. Hide just the digits and collapse their reservation for Off.
        let built_in = if mode == LineNumbers::On {
            gutter.clone()
        } else {
            let hidden = GutterStyle::default()
                .with_gap(px(GAP))
                .with_line_number_color(gpui::Hsla::transparent_black())
                .with_active_line_number_color(gpui::Hsla::transparent_black());
            if mode == LineNumbers::Off {
                hidden.with_line_number_font_size(px(1.))
            } else {
                hidden
            }
        };
        let editor = Editor::new(state)
            .readonly(readonly)
            .context_menu(move |menu, _, cx| {
                owner
                    .upgrade()
                    .map(|wb| wb.read(cx).editor_menu(false, cx))
                    .unwrap_or(menu)
            })
            .appearance(false)
            .bordered(false)
            .size_full()
            .text_color(rgb(colors.editor_text))
            .text_size(px(metrics.font))
            .line_height(px(metrics.height))
            .gutter_style(built_in);
        let content = div().relative().size_full().child(editor);
        if matches!(mode, LineNumbers::On | LineNumbers::Off) {
            return content;
        }
        // The passive layer follows editor layout. Buffer bounds account for
        // wrapped lines, hidden folds, code lenses, scrolling and ghost text.
        let state = state.clone();
        content.child(
            canvas(
                move |_, window, cx| {
                    let mut labels = Vec::new();
                    let editor = state.read(cx);
                    let (Some(rows), Some(height), Some(offset)) = (
                        editor.visible_row_range(),
                        editor.line_height(),
                        editor.text_origin_offset(),
                    ) else {
                        return labels;
                    };
                    let viewport = editor.input_bounds();
                    let last = editor.text().lines_len();
                    let caret = editor.cursor_position().line as usize + 1;
                    let style = TextStyle {
                        font_family: cx.theme().mono_font_family.clone(),
                        font_size: px(metrics.font).into(),
                        ..Default::default()
                    };
                    let digits = (last.max(1).ilog10() as usize + 1).clamp(3, 9);
                    let (width, gap) = gutter.measure_line_numbers(digits, &style, window);
                    let right =
                        viewport.left() + offset - gap - px(if folding { FOLD_COLUMN } else { 0. });
                    let map = editor.display_map();
                    let mut row = rows.start;
                    while row < rows.end {
                        let index = row;
                        row += 1;
                        // Skip folded spans instead of walking every hidden buffer line.
                        if row < rows.end
                            && map.is_buffer_line_hidden(row)
                            && let Some(span) = map.buffer_line_to_display_row_range(index)
                        {
                            row = if span.end >= map.display_row_count() {
                                rows.end
                            } else {
                                row.max(map.display_row_to_buffer_line(span.end))
                            };
                        }
                        let line = index + 1;
                        let Some(number) = label_for(mode, line, caret, last) else {
                            continue;
                        };
                        let Some(bounds) = editor.row_bounds(index) else {
                            continue;
                        };
                        if bounds.top() >= viewport.bottom()
                            || bounds.top() + height <= viewport.top()
                        {
                            continue;
                        }
                        let active = line == caret;
                        let text = gutter.shape_line_number(number, active, &style, window, cx);
                        let x = if active && mode == LineNumbers::Relative {
                            right - width
                        } else {
                            right - text.width
                        };
                        labels.push((text, point(x, bounds.top()), height));
                    }
                    labels
                },
                |_, labels, window, cx| {
                    for (text, origin, height) in labels {
                        let _ = text.paint(origin, height, TextAlign::Left, None, window, cx);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_numbers_use_one_based_document_lines() {
        let labels = |mode| {
            (1..=12)
                .filter_map(|n| label_for(mode, n, 4, 12))
                .collect::<Vec<_>>()
        };
        assert!(labels(LineNumbers::Off).is_empty());
        assert_eq!(labels(LineNumbers::Interval), [4, 10, 12]);
        assert_eq!(
            labels(LineNumbers::Relative),
            [3, 2, 1, 4, 1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(labels(LineNumbers::On), (1..=12).collect::<Vec<_>>());
    }
}
