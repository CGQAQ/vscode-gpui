//! Cursors the text component cannot draw: blocks, underlines and wide bars.
//! Its own cursor is one pixel wide, so hide it and paint over the finished
//! line, with the character under a block in the opposite color.
use super::*;
use document::CursorStyle;
use gpui::{
    App, BorderStyle, Bounds, ContentMask, Hsla, Pixels, TextAlign, TextRun, canvas, fill, outline,
    point, rgba, size,
};
use gpui_kit::{
    base::input::{DiagnosticColors, InputEditorStyle},
    component::{
        ActiveTheme, IconName, Selectable, Sizable,
        button::{Button, ButtonRounded, ButtonVariants},
    },
};
use std::{cell::Cell, rc::Rc, time::Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Shape {
    pub style: CursorStyle,
    /// The width of a bar in pixels, or 0 for the usual one.
    pub width: f32,
}

impl Shape {
    /// Whether the text component's own cursor already looks like this.
    fn is_native(self) -> bool {
        match self.style {
            CursorStyle::LineThin => true,
            CursorStyle::Line => self.width <= 1.,
            _ => false,
        }
    }
}

/// The text component keeps its blinking to itself but redraws the editor
/// whenever it changes, so work out the same phase from the last activity.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Blink(Rc<Cell<Option<(Activity, Instant)>>>);

type Activity = (gpui::EntityId, usize, usize, usize);

const PAUSE: u128 = 300;
const INTERVAL: u128 = 500;
// Redraws come a little after the change they follow.
const EARLY: u128 = 100;

fn shown(elapsed: u128) -> bool {
    let elapsed = elapsed + EARLY;
    elapsed < PAUSE || (elapsed - PAUSE) / INTERVAL % 2 == 1
}

impl Blink {
    fn visible(&self, id: gpui::EntityId, editor: &EditorState) -> bool {
        let range = editor.selected_range();
        let activity = (id, range.start, range.end, editor.text().len());
        match self.0.get() {
            Some((last, since)) if last == activity => shown(since.elapsed().as_millis()),
            _ => {
                self.0.set(Some((activity, Instant::now())));
                true
            }
        }
    }
}

/// The character after a caret, or nothing at the end of a line.
fn grapheme(text: &gpui_kit::component::input::Rope, caret: usize) -> String {
    let near = text
        .slice(caret..text.len())
        .chars()
        .take(32)
        .take_while(|c| !matches!(c, '\n' | '\r'))
        .collect::<String>();
    near.graphemes(true).next().unwrap_or_default().to_owned()
}

fn opposite(color: u32) -> u32 {
    !color | 0xff
}

// The component assigns this style whenever it renders. There is no way to
// change one color, so repeat the rest of it.
fn without_caret(cx: &App) -> InputEditorStyle {
    let theme = cx.theme();
    let style = &theme.highlight_theme.style;
    InputEditorStyle {
        foreground: theme.foreground,
        muted_foreground: theme.muted_foreground,
        background: style.editor_background.unwrap_or(theme.background),
        border: theme.border,
        selection: theme.selection,
        // Fully transparent means unset.
        caret: Hsla {
            a: f32::MIN_POSITIVE,
            ..theme.caret
        },
        diagnostics: DiagnosticColors {
            error: style.status.error(cx),
            warning: style.status.warning(cx),
            info: style.status.info(cx),
            hint: style.status.hint(cx),
        },
        highlight_styles: theme.highlight_theme.clone(),
        editor_invisible: style.editor_invisible,
        editor_active_line: style.editor_active_line,
        editor_gutter_background: style.editor_gutter_background,
        fold_icon_renderer: Some(Rc::new(|row, folded| {
            Button::new(("fold-icon", row))
                .ghost()
                .icon(if folded {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .xsmall()
                .rounded(ButtonRounded::Small)
                .size(px(14.))
                .selected(folded)
                .into_any_element()
        })),
    }
}

/// Place this in front of the editor. It runs after the editor has rendered
/// and before it is painted.
pub(super) fn hide_native(
    state: &Entity<EditorState>,
    shape: Shape,
) -> Option<impl IntoElement + use<>> {
    if shape.is_native() {
        return None;
    }
    let state = state.clone();
    Some(
        canvas(
            move |_, _, cx| {
                let style = without_caret(cx);
                state.update(cx, |state, _| state.set_editor_style(style));
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_0(),
    )
}

pub(super) fn layer(
    state: &Entity<EditorState>,
    shape: Shape,
    font: f32,
    blink: &Blink,
) -> Option<impl IntoElement + use<>> {
    if shape.is_native() {
        return None;
    }
    let (state, blink) = (state.clone(), blink.clone());
    Some(
        canvas(
            |_, _, _| (),
            move |_, _, w, cx| {
                let editor = state.read(cx);
                // Desktop checks run behind the user's own windows.
                if !editor.focus_handle(cx).is_focused(w)
                    || !(w.is_window_active() || services::smoke_test())
                    || editor.is_composing()
                {
                    return;
                }
                let steady = cx.theme().cursor_blink.is_steady();
                if !blink.visible(state.entity_id(), editor) && !steady {
                    return;
                }
                let Some(layout) = guide_layer::Layout::new(editor, font, w, cx) else {
                    return;
                };
                let color = theme::ink(cx, "editorCursor.foreground", 0xaeafadff, 0x000000ff);
                let under = theme::ink(
                    cx,
                    "editorCursor.background",
                    opposite(color),
                    opposite(color),
                );
                let face = gpui::font(cx.theme().mono_font_family.clone());
                let mut cursors = Vec::new();
                for (range, reversed) in editor.selections() {
                    let caret = if reversed { range.start } else { range.end };
                    let text = grapheme(editor.text(), caret);
                    if let Some(bounds) = editor.range_to_bounds(&(caret..caret + text.len())) {
                        cursors.push((bounds, text));
                    }
                }
                w.with_content_mask(
                    Some(ContentMask {
                        bounds: layout.clip,
                    }),
                    |w| {
                        for (bounds, text) in cursors {
                            let shown = place(shape, bounds, &text, layout.cell, layout.height, w);
                            if shape.style == CursorStyle::BlockOutline {
                                w.paint_quad(outline(shown, rgba(color), BorderStyle::Solid));
                                continue;
                            }
                            w.paint_quad(fill(shown, rgba(color)));
                            let covers = shape.style == CursorStyle::Block
                                || shape.style == CursorStyle::Line && shown.size.width > px(2.);
                            if !covers || text.trim().is_empty() {
                                continue;
                            }
                            let run = TextRun {
                                len: text.len(),
                                font: face.clone(),
                                color: rgba(under).into(),
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line =
                                w.text_system()
                                    .shape_line(text.into(), px(font), &[run], None);
                            w.with_content_mask(Some(ContentMask { bounds: shown }), |w| {
                                let _ = line.paint(
                                    bounds.origin,
                                    layout.height,
                                    TextAlign::Left,
                                    None,
                                    w,
                                    cx,
                                );
                            });
                        }
                    },
                );
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}

fn place(
    shape: Shape,
    character: Bounds<Pixels>,
    text: &str,
    cell: Pixels,
    height: Pixels,
    w: &Window,
) -> Bounds<Pixels> {
    let origin = character.origin;
    let wide = character.size.width;
    // The end of a line and a tab are one cell wide, like a letter. A wrapped
    // character reports a box across two rows.
    let width = if text == "\t" || wide < px(1.) || character.size.height > height {
        cell
    } else {
        wide
    };
    match shape.style {
        CursorStyle::Line => {
            let width = px(shape.width).min(cell);
            let shift = if width >= px(2.) { px(1.) } else { px(0.) };
            Bounds::new(origin - point(shift, px(0.)), size(width, height))
        }
        CursorStyle::Underline | CursorStyle::UnderlineThin => {
            let thick = if shape.style == CursorStyle::Underline {
                px(2.)
            } else {
                px(1. / w.scale_factor()).max(px(1.))
            };
            Bounds::new(origin + point(px(0.), height - thick), size(width, thick))
        }
        _ => Bounds::new(origin, size(width, height)),
    }
}

impl Workbench {
    pub(super) fn cursor_shape(
        &self,
        path: Option<&Path>,
        language: &str,
        chosen: Option<CursorStyle>,
    ) -> Shape {
        let option = |key| CursorStyle::parse(self.settings.at(path, key, language));
        let style = if self.typing.overtype {
            option("editor.overtypeCursorStyle").unwrap_or(CursorStyle::Block)
        } else {
            chosen
                .or_else(|| option("editor.cursorStyle"))
                .unwrap_or_default()
        };
        Shape {
            style,
            width: self
                .settings
                .at(path, "editor.cursorWidth", language)
                .as_f64()
                .map_or(0., |width| width.clamp(0., 100.) as f32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blinking_follows_the_component_even_when_redraws_are_late() {
        // Its cursor hides after 300 ms and then changes every 500 ms.
        for (elapsed, visible) in [
            (0, true),
            (150, true),
            (300, false),
            (320, false),
            (800, true),
            (830, true),
            (1300, false),
            (1799, true),
        ] {
            assert_eq!(shown(elapsed), visible, "{elapsed}");
        }
    }

    #[test]
    fn a_block_covers_one_whole_character() {
        let text = gpui_kit::component::input::Rope::from("a👨‍👩‍👧b\r\n\tc");
        let family = "👨‍👩‍👧";
        assert_eq!(grapheme(&text, 0), "a");
        assert_eq!(grapheme(&text, 1), family);
        assert_eq!(grapheme(&text, 1 + family.len()), "b");
        assert_eq!(grapheme(&text, 2 + family.len()), "");
        assert_eq!(grapheme(&text, 4 + family.len()), "\t");
        assert_eq!(grapheme(&text, text.len()), "");
    }

    #[test]
    fn colors_under_a_block_are_opposite() {
        assert_eq!(opposite(0xaeafadff), 0x515052ff);
        assert_eq!(opposite(0x000000ff), 0xffffffff);
    }
}
