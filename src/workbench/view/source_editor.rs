//! Shared presentation for local and provider-backed text editors.
use super::*;
use document::LineNumbers;
use gpui_kit::component::{
    Sizable,
    input::{self, RopeExt},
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
        // The editors of a merge and of the playground have none of these.
        if local.is_some_and(|doc| self.merge_for(doc).is_some()) || self.in_playground(state) {
            return content;
        }
        let content = self.with_quick_diff(state, content, cx);
        let content = self.with_exception(state, content, cx);
        let content = self.with_point_widget(state, content, cx);
        let content = self.with_minimap(state, path, language, local, content, cx);
        self.with_letter_banner(state, content, cx)
    }

    /// An editor without a minimap.
    pub(in crate::workbench) fn source_editor_content(
        &self,
        state: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        // Its lines are beside those of another text, with their numbers.
        let fit = self.fit_of(state);
        let (metrics, letters) = self.look_of(state, path, language, cx);
        let mode = if fit.is_some() || self.zen_option("hideLineNumbers") {
            LineNumbers::Off
        } else {
            local
                .map(|doc| doc.line_numbers)
                .unwrap_or_else(|| self.settings.line_numbers(path, language))
        };
        let folding = fit.is_none()
            && local.is_none_or(|doc| {
                self.merge_for(doc).is_none()
                    && !doc.large
                    && self.settings.at(path, "editor.folding", language) != false
            });
        let colors = theme::palette(cx);
        let owner = cx.weak_entity();
        let target = state.entity_id();
        // Someone can change the text of a file in each of its editors, also in
        // one that only follows the others at the moment.
        let kept = match local {
            Some(doc) if self.source_behind(target).is_some() => doc.readonly.is_some(),
            _ => readonly,
        };
        let mut lines = self.settings.lines(path, language, kept);
        lines.text &= !self.in_change(state, cx);
        lines.numbers = mode;
        lines.folding = folding;
        let compared = self.compared_lines(state);
        if let Some(inline) = &compared {
            lines = lines.for_comparison(quick_diff::digits(inline));
        }
        let count = state.read(cx).text().lines_len();
        let editor = || {
            let owner = owner.clone();
            Editor::new(state)
                .when_some(self.text_words(state, path, language), |s, name| {
                    s.aria_label(name)
                })
                .readonly(readonly)
                .context_menu(move |menu, w, cx| match owner.upgrade() {
                    Some(app) => app.read(cx).text_menu(target, w, cx).in_text(w, cx),
                    None => menu,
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
                .gutter_style(lines::gutter(&lines, count, letters.size))
        };
        let has_controls = self.control_letters.is_shown(target);
        let review = self.comment_gutter(state, cx);
        let drawn = self.decorations.drawn(target, cx);
        // A comparison draws them beside its own numbers.
        let tests = match fit {
            Some(_) => vec![],
            None => self.test_rows(target),
        };
        // The texts of a merge have no column for icons.
        let has_icons = drawn.is_some() && self.merge_with(target).is_none();
        let icons = match has_icons || !tests.is_empty() {
            true => {
                let text = state.read(cx).text();
                self.decoration_lane(drawn.as_ref(), &tests, text, path, language)
            }
            false => decorations::Icons::Hidden,
        };
        let mut beside = px(0.);
        if review.is_some() {
            beside += px(comment_gutter::WIDTH);
        }
        if icons == decorations::Icons::Beside {
            beside += px(metrics.height * decoration_layer::COLUMN);
        }
        let chosen = match local {
            Some(doc) => Some(doc.cursor_style),
            None => self.virtual_cursor(state),
        };
        let cursor = self.cursor_shape(path, language, chosen);
        let cursor = cursor.at_rest(state.read(cx));
        let wraps = match local {
            Some(doc) => doc.wraps,
            None => self.virtual_wrap(state),
        };
        let space = self.settings.space(path, language).wrapping(wraps);
        let space = match self.in_playground(state) {
            true => space.as_high_as_the_text(),
            false => space,
        };
        let space = fit
            .as_ref()
            .map_or(space, |fit| space.beside(fit.wrap, fit.after));
        let letter = letters.column(cx);
        let width = space
            .column
            .map(|column| word_wrap::column::width(state.read(cx), column, letter));
        let wheel = self.settings.editor_wheel(path, language);
        let editor = if wheel.is_smooth(cx) {
            let editor = self.motion.follow(state, space, metrics.height, editor);
            let editor = editor.size_full();
            let editor = editor.when_some(width, |s, width| s.w(width).max_w_full());
            editor.into_any_element()
        } else {
            let editor = editor();
            let editor = editor.when_some(width, |s, width| s.w(width).max_w_full());
            editor.into_any_element()
        };
        let margin = width.map(|_| word_wrap::column::beside(state, space.bar_width()));
        let bar = width.map(|width| scrolling::bar(state, space, (width, letter), &self.motion));
        let (typed, held) = (state.clone(), state.clone());
        let mut style = self.settings.selection_style(path, language);
        if local.is_some_and(|doc| doc.large) {
            style.echo = None;
        }
        let tab = match local {
            Some(doc) => doc.indent.tab_size,
            None => self.settings.tab_size(path, language).tab_size,
        };
        let mouse = self.settings.mouse(path, language, tab);
        let (edit_marks, edit) = self.edit_layers(state, &letters, tab, cx).unzip();
        let grey = self.grey_layer(state, &letters, tab);
        let text = pointer::Text {
            owner: cx.weak_entity(),
            brackets: self.brackets.of(target).cloned(),
            has_link: {
                let owner = cx.weak_entity();
                std::rc::Rc::new(move |at, cx| {
                    owner
                        .upgrade()
                        .is_some_and(|app| app.read(cx).has_link(target, at))
                })
            },
        };
        let below =
            (drawn.clone()).map(|drawn| decoration_layer::under(state, letters.clone(), drawn));
        let above = drawn.map(|drawn| {
            decoration_layer::over(state, letters.clone(), lines, icons, tests, drawn)
        });
        let marks = (fit.is_none())
            .then(|| self.test_marks_layer(state, &letters, lines, icons, cx))
            .flatten();
        let points = (fit.is_none())
            .then(|| self.point_marks_layer(state, &letters, lines, icons, cx))
            .flatten();
        let note_lines = self.test_notes_lines(state, &letters, cx);
        let notes = self.test_notes_layer(state, &letters, cx);
        let content = pointer::keys(&self.pointer, state, div());
        let content = self
            .keys_of(state, cx)
            .typing(content)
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
            .capture_action(cx.listener(move |app, _: &input::Escape, window, cx| {
                match app.leave_cursors(&held, window, cx) {
                    true => cx.stop_propagation(),
                    false => cx.propagate(),
                }
            }))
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
            .pl(beside)
            .children(margin)
            .child(lines::under(state, lines, !cursor.is_native()))
            .children(self.coverage_gutter(state, lines, letters.clone()))
            .child(selection_layer::layer(
                state,
                letters.clone(),
                style,
                &self.echoes,
                selection_layer::Marked {
                    hovered: self.hovers.marked(state),
                    names: self.linked_names(state).to_vec(),
                    acted: self.action_marks(state, cx),
                    found: None,
                    follows: false,
                },
            ))
            .children(note_lines)
            .children(self.result_marks(state, letters.clone()))
            .children(below)
            .children(edit_marks)
            .child(hover_card::listen(state, cx.weak_entity()))
            .children(has_controls.then(|| control_layer::under(state, letters.clone())))
            .child(pointer::before(&self.pointer, state, mouse))
            .child(
                div()
                    .relative()
                    .size_full()
                    .pt(px(space.top))
                    .child(folding::keep(state, self.fold_source(state, cx), cx))
                    .child(scrolling::prepare(
                        state,
                        space,
                        metrics.height,
                        width,
                        &self.motion,
                    ))
                    .child(editor)
                    .children(bar),
            )
            .child(pointer::after(&self.pointer, state, mouse, text))
            .child(self.motion.area(wheel))
            .child(match compared {
                Some(inline) if lines.numbers != LineNumbers::Off => {
                    quick_diff::numbers(state, inline, letters.clone()).into_any_element()
                }
                Some(_) => div().into_any_element(),
                None => lines::over(state, lines, letters.clone()).into_any_element(),
            })
            .children(above)
            .children(notes)
            .child(decorations::hints::clicks(target, cx.weak_entity()))
            .children(
                self.typing_target(state)
                    .map(|_| typing::layer(state, cx.weak_entity())),
            )
            .children(self.change_marks(state, cx))
            .children(review)
            .children(points)
            .children(fold_tips::layer(state, lines))
            .children(marks)
            .children(self.lightbulb_layer(state, cx))
            .children(self.choices_layer(state, cx))
            .children(self.comment_layer(state, cx))
            .children(self.test_peek_layer(state, cx))
            .children(self.inset_layer(state, cx))
            .children(self.peek_layer(state, cx))
            .children(self.swatch_layer(state, letters.clone(), cx))
            .children(self.point_layer(state, cx))
            .children(grey)
            .children(edit)
            .children(has_controls.then(|| control_layer::over(state, letters.clone())))
            .child(guide_layer::layer(
                state,
                letters.clone(),
                self.guides(path, language, local.map(|doc| doc.indent)),
                self.brackets.of(state.entity_id()).cloned(),
                self.selection_anchor(state),
            ))
            .children(cursor_layer::layer(
                state,
                cursor,
                &letters,
                &self.cursor_blink,
                &self.cursor_trips,
            ));
        let zooms = self.settings.at(path, "editor.mouseWheelZoom", language) == true;
        let content = content.children(zooms.then(|| {
            let owner = cx.weak_entity();
            typography::wheel_zoom(self.wheel_rest.clone(), move |steps, cx| {
                let _ = owner.update(cx, |app, cx| app.zoom_editors(steps, cx));
            })
        }));
        let sticky = self.sticky_layer(state, &letters, lines, cx);
        let hint = self.empty_hint_layer(state, &letters, px(metrics.height), cx);
        content.children(sticky).children(hint)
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
