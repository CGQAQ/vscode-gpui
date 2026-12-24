//! The comparison of changed lines, drawn over rows that the editor leaves
//! empty below them.
use super::*;
use crate::workbench::quick_diff::{Heights, Inline, QuickDiff};
use fonts::Letters;
use gpui::{
    AnyElement, App, AvailableSpace, ContentMask, PathBuilder, Pixels, ShapedLine, TextAlign,
    TextStyle, canvas, point, rgba, size,
};
use gpui_kit::{
    base::input::EditorLineNumberRenderer,
    component::input::{EditorMode, GutterStyle, InputModeKind},
};
use std::{rc::Rc, sync::LazyLock};

/// Between the two columns of line numbers, in digits.
const BETWEEN: usize = 1;

/// The digits that both columns of numbers need.
pub(super) fn digits(inline: &Inline) -> usize {
    2 * inline.digits.max(2) + BETWEEN
}

/// The numbers of the lines in both versions.
pub(super) fn numbers(
    editor: &Entity<EditorState>,
    inline: Rc<Inline>,
    letters: Letters,
) -> impl IntoElement + use<> {
    let (state, editor) = (editor.clone(), editor.clone());
    canvas(
        move |_, w, cx| labels(state.read(cx), &inline, &letters, w, cx),
        move |_, labels, w, cx| {
            let state = editor.read(cx);
            let height = state.line_height().unwrap_or_default();
            let bounds = state.input_bounds();
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                for (text, origin) in labels {
                    let _ = text.paint(origin, height, TextAlign::Left, None, w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn labels(
    editor: &EditorState,
    inline: &Inline,
    letters: &Letters,
    w: &mut Window,
    cx: &App,
) -> Vec<(ShapedLine, gpui::Point<Pixels>)> {
    let (Some(rows), Some(offset)) = (editor.visible_row_range(), editor.text_origin_offset())
    else {
        return vec![];
    };
    let usual = theme::palette(cx).line_number << 8 | 0xff;
    let color = rgba(theme::ink(cx, "editorLineNumber.foreground", usual, usual));
    let gutter = GutterStyle::default().with_line_number_color(color.into());
    let style = TextStyle {
        font_family: letters.font.family.clone(),
        font_features: letters.font.features.clone(),
        font_fallbacks: letters.font.fallbacks.clone(),
        font_weight: letters.font.weight,
        font_size: letters.size.into(),
        ..Default::default()
    };
    let digits = digits(inline);
    let (width, _) = gutter.measure_line_numbers(digits, &style, w);
    let view = editor.input_bounds();
    let right = view.left() + offset - px(source_editor::GAP);
    let middle = right - width * ((digits + BETWEEN) as f32 / (2 * digits) as f32);
    let mut labels = vec![];
    for row in rows {
        let (Some(line), Some(bounds)) = (inline.rows.get(row), editor.row_bounds(row)) else {
            continue;
        };
        for (number, right) in [(line.old, middle), (line.new, right)] {
            if let Some(number) = number {
                let text = gutter.shape_line_number(number, false, &style, w, cx);
                let x = right - text.width;
                labels.push((text, point(x, bounds.top())));
            }
        }
    }
    labels
}

impl Workbench {
    /// An editor with the comparison between its lines. The keys of the
    /// comparison also work in the text around it.
    pub(super) fn with_quick_diff(
        &self,
        editor: &Entity<EditorState>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        match self.quick_diff_layer(editor, cx) {
            Some(layer) => div()
                .relative()
                .size_full()
                .key_context("QuickDiff")
                .child(content)
                .child(layer),
            None => content,
        }
    }

    fn quick_diff_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let quick = self.quick_diff.as_ref()?;
        let (line, rows) = self.quick_diff_rows(editor)?;
        let state = editor.read(cx);
        let mut above = self.rows_below(editor, line, cx);
        if EditorMode::has_inline_completion(state)
            && let Some(text) = self.inline.preview(editor.entity_id(), state.cursor())
            && Pos::at(state.text(), state.cursor()).line == line
        {
            above += text.matches('\n').count();
        }
        let height = f32::from(state.line_height()?);
        let width = f32::from(state.input_bounds().size.width);
        if width <= 0. {
            return None;
        }
        let heights = Heights::new(height);
        let widget = self.quick_diff_view(quick, &heights, cx);
        let color = quick.mark.kind.color(cx);
        let (reveal, area) = (quick.reveal.clone(), quick.area.clone());
        let arrow = heights.arrow;
        let editor = editor.clone();
        let layer = canvas(
            move |_, w, cx| {
                let state = editor.read(cx);
                let bounds = state.input_bounds();
                let h = state.line_height()?;
                // The line itself can have left the screen.
                let top = match state.row_bounds(line) {
                    Some(row) => row.bottom(),
                    None => {
                        let end = Pos {
                            line,
                            character: usize::MAX,
                        };
                        let row = scrolling::row(state, end.byte(state.text())) + 1;
                        bounds.top() + px(state.scroll_y_f64() as f32) + h * row as f32
                    }
                };
                let top = top + h * above as f32;
                let height = h * rows as f32;
                let text = state.text_origin_offset().unwrap_or_default();
                let tip = point(bounds.left() + text + px(arrow), top);
                if reveal.take() {
                    // The line above and one below stay visible too.
                    let hidden = top + height + h - bounds.bottom();
                    let room = top - h * (above + 1) as f32 - bounds.top();
                    let by = if room < px(0.) {
                        room
                    } else {
                        hidden.clamp(px(0.), room)
                    };
                    if by != px(0.) {
                        let (editor, to) = (editor.clone(), state.scroll_y_f64() - f64::from(by));
                        w.defer(cx, move |_, cx| {
                            editor.update(cx, |state, cx| state.set_scroll_y_f64(to, cx));
                        });
                    }
                }
                if top + height <= bounds.top() || top >= bounds.bottom() {
                    area.take();
                    return None;
                }
                let mut layer = div()
                    .w(px(width))
                    .h(height)
                    .child(widget)
                    .into_any_element();
                layer.prepaint_as_root(
                    point(bounds.left(), top),
                    size(px(width), height).map(AvailableSpace::Definite),
                    w,
                    cx,
                );
                Some((layer, tip, bounds))
            },
            move |_, shown, w, cx| {
                let Some((mut layer, tip, bounds)) = shown else {
                    return;
                };
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    layer.paint(w, cx);
                    let mut path = PathBuilder::fill();
                    path.move_to(tip);
                    path.line_to(tip + point(px(arrow), px(arrow)));
                    path.line_to(tip + point(px(-arrow), px(arrow)));
                    path.close();
                    if let Ok(path) = path.build() {
                        w.paint_path(path, rgba(color));
                    }
                });
            },
        );
        Some(
            layer
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
        )
    }

    fn quick_diff_view(&self, quick: &QuickDiff, heights: &Heights, cx: &mut Context<Self>) -> Div {
        let border = rgba(quick.mark.kind.color(cx));
        let measured = quick.area.clone();
        let path = Some(quick.file());
        let background = rgb(theme::palette(cx).editor);
        div()
            .relative()
            .size_full()
            .pt(px(heights.arrow))
            .text_size(px(13.))
            .child(
                col()
                    .id("quick-diff")
                    .named(
                        Role::Group,
                        roles::words([&*name(quick.file()), &quick.title()]),
                    )
                    .occlude()
                    .size_full()
                    .overflow_hidden()
                    .border_t_1()
                    .border_b_1()
                    .border_color(border)
                    .bg(background)
                    .child(
                        canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| ())
                            .absolute()
                            .size_full(),
                    )
                    .child(self.quick_diff_title(quick, heights.title, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .border_t_1()
                            .border_color(border)
                            // The menu of the text around it would act on that text.
                            .capture_any_mouse_down(|event, _, cx| {
                                if event.button == MouseButton::Right {
                                    cx.stop_propagation();
                                }
                            })
                            .child(self.source_editor_content(
                                &quick.body.editor,
                                path,
                                &quick.language,
                                None,
                                true,
                                cx,
                            )),
                    ),
            )
    }

    fn quick_diff_title(&self, quick: &QuickDiff, height: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let info = theme::ink(
            cx,
            "peekViewTitleDescription.foreground",
            0xccccccb3,
            0x616161ff,
        );
        let label = theme::tint(cx, "peekViewTitleLabel.foreground", 0xffffff, 0x000000);
        let background = theme::tint(cx, "peekViewTitle.background", 0x252526, 0xf3f3f3);
        let button = |id: &'static str, title: &'static str, glyph: Vec<u8>, cx: &App| {
            tool_button(id, title, cx)
                .size(px(height.min(22.)))
                .child(icon(&glyph, 16., colors.text))
        };
        static GLYPHS: LazyLock<[Vec<u8>; 3]> = LazyLock::new(|| {
            ['\u{eae2}', '\u{ea9a}', '\u{eaa1}'].map(|glyph| icons::codicon(glyph).unwrap())
        });
        let glyph = |name: &str, usual: &[u8]| self.product_icons.get(name, usual).to_owned();
        let (add, close) = (glyph("add", icons::ADD), glyph("close", icons::CLOSE));
        let discard = glyph("discard", &GLYPHS[0]);
        let (down, up) = (
            glyph("arrow-down", &GLYPHS[1]),
            glyph("arrow-up", &GLYPHS[2]),
        );
        let spot = (self.gutters.of(quick.file())).map(|session| session.spot(quick.index));
        let mut added = Vec::new();
        if let Some(spot) = &spot {
            let entries = self.spot_entries(spot).iter().enumerate().rev();
            let entries = entries.filter(|(_, item)| item.id.is_some() && item.visible & 1 != 0);
            added.extend(entries.map(|(index, item)| {
                let button = self.spot_button(("quick-diff-place", index), spot, item, cx);
                button.size(px(height.min(22.)))
            }));
        }
        let reverts = self.can_revert_change();
        let stages = reverts && self.can_stage_change();
        row()
            .flex_shrink_0()
            .h(px(height))
            .pl(px(20.))
            .pr(px(4.))
            .gap(px(2.))
            .bg(rgb(background))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(label))
                            .child(name(quick.file())),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgba(info))
                            .child(quick.title()),
                    ),
            )
            .when(stages, |s| {
                s.child(
                    button("quick-diff-stage", "Stage Change", add, cx)
                        .on_click(cx.listener(|app, _, w, cx| app.stage_shown_change(w, cx))),
                )
            })
            .when(reverts, |s| {
                s.child(
                    button("quick-diff-revert", "Revert Change", discard, cx)
                        .on_click(cx.listener(|app, _, w, cx| app.revert_change(w, cx))),
                )
            })
            .children(added)
            .child(
                button("quick-diff-next", "Show Next Change", down, cx)
                    .on_click(cx.listener(|app, _, w, cx| app.step_quick_diff(false, w, cx))),
            )
            .child(
                button("quick-diff-previous", "Show Previous Change", up, cx)
                    .on_click(cx.listener(|app, _, w, cx| app.step_quick_diff(true, w, cx))),
            )
            .child(
                button("quick-diff-close", "Close", close, cx)
                    .on_click(cx.listener(|app, _, w, cx| app.close_quick_diff(w, cx))),
            )
    }
}
