//! Shared presentation for local and provider-backed text editors.
use super::*;
use document::LineNumbers;
use gpui::{TextAlign, TextStyle, canvas, point};
use gpui_kit::{
    base::input::EditorLineNumberRenderer,
    component::{
        Sizable,
        input::{self, RopeExt},
    },
};

pub(super) const GAP: f32 = 10.;
// The fold affordance sits between the label and the text in gpui-base 0.13.
pub(super) const FOLD_COLUMN: f32 = 18.;

pub(super) fn label_for(
    mode: LineNumbers,
    line: usize,
    caret: usize,
    last: usize,
) -> Option<usize> {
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
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = self.source_editor_content(state, path, language, local, readonly, cx);
        self.with_minimap(state, path, language, local, content, cx)
    }

    fn source_editor_content(
        &self,
        state: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let metrics = self.metrics(path, language);
        let letters = self.letters(path, language, cx);
        let mode = if self.zen_option("hideLineNumbers") {
            LineNumbers::Off
        } else {
            local
                .map(|doc| doc.line_numbers)
                .unwrap_or_else(|| self.settings.line_numbers(path, language))
        };
        let folding =
            local.is_none() || self.settings.at(path, "editor.folding", language) != false;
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
            // Without space of its own above and below the text.
            .xsmall()
            .size_full()
            .text_color(rgb(colors.editor_text))
            .font(letters.font.clone())
            .text_size(letters.size)
            .line_height(px(metrics.height))
            .gutter_style(built_in);
        let target = state.entity_id();
        let review = self.comment_gutter(state, cx);
        let chosen = match local {
            Some(doc) => Some(doc.cursor_style),
            None => self.virtual_cursor(state),
        };
        let cursor = self.cursor_shape(path, language, chosen);
        let space = self.settings.space(path, language);
        let typed = state.clone();
        let content = div()
            .capture_action(cx.listener(move |app, action: &input::Enter, window, cx| {
                if action.secondary
                    || !app.extension_enter(&typed, window, cx)
                        && !app.enter_key(&typed, window, cx)
                {
                    cx.propagate();
                } else {
                    cx.stop_propagation();
                }
            }))
            .capture_action(self.editor_key_handler::<input::IndentInline>(state, Self::tab, cx))
            .capture_action(self.editor_key_handler::<input::Backspace>(state, Self::backspace, cx))
            .capture_any_mouse_down(cx.listener(move |app, _, _, _| {
                app.selection_input.mouse(target);
                // Clicking the same caret also clears the sticky column.
                if !app.cursor_goals.is_empty()
                    && let Some(tab) = app
                        .tabs
                        .iter()
                        .find(|t| t.editor().is_some_and(|e| e.entity_id() == target))
                {
                    app.cursor_goals.remove(&tab.tab_id());
                }
            }))
            .relative()
            .size_full()
            .when(review.is_some(), |s| s.pl(px(comment_gutter::WIDTH)))
            .children(cursor_layer::hide_native(state, cursor))
            .child(
                div()
                    .relative()
                    .size_full()
                    .pt(px(space.top))
                    .child(scrolling::prepare(
                        state,
                        space,
                        metrics.height,
                        &self.motion,
                    ))
                    .child(editor),
            )
            .child(self.motion.area(self.settings.editor_wheel(path, language)))
            .children(self.typing_layer(state, cx))
            .children(review)
            .children(self.comment_layer(state, cx))
            .children(self.inset_layer(state, cx))
            .child(guide_layer::layer(
                state,
                letters.clone(),
                self.settings
                    .guides(path, language, local.map(|doc| doc.indent)),
                self.brackets.of(state.entity_id()).cloned(),
                self.selection_anchor(state),
            ))
            .children(cursor_layer::layer(
                state,
                cursor,
                &letters,
                &self.cursor_blink,
            ));
        let zooms = self.settings.at(path, "editor.mouseWheelZoom", language) == true;
        let content = content.children(zooms.then(|| {
            let owner = cx.weak_entity();
            typography::wheel_zoom(self.wheel_rest.clone(), move |steps, cx| {
                let _ = owner.update(cx, |app, cx| app.zoom_editors(steps, cx));
            })
        }));
        let sticky = self.sticky_layer(state, mode, &letters, folding, cx);
        if matches!(mode, LineNumbers::On | LineNumbers::Off) {
            return content.children(sticky);
        }
        // The passive layer follows editor layout. Buffer bounds account for
        // wrapped lines, hidden folds, code lenses, scrolling and ghost text.
        let state = state.clone();
        content
            .child(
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
                            font_family: letters.font.family.clone(),
                            font_features: letters.font.features.clone(),
                            font_fallbacks: letters.font.fallbacks.clone(),
                            font_weight: letters.font.weight,
                            font_size: letters.size.into(),
                            ..Default::default()
                        };
                        let digits = (last.max(1).ilog10() as usize + 1).clamp(3, 9);
                        let (width, gap) = gutter.measure_line_numbers(digits, &style, window);
                        let right = viewport.left() + offset
                            - gap
                            - px(if folding { FOLD_COLUMN } else { 0. });
                        for index in guide_layer::visible_rows(editor, rows) {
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
            .children(sticky)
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
