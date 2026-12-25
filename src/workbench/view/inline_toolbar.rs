//! A pointer can move between the preview and its controls without transferring
//! focus from the editor. Workbench keyboard commands own the actual edits.
use super::*;
use crate::workbench::menus::MenuSpot;
use gpui::{AnyElement, App, AvailableSpace, Bounds, Pixels, Point, canvas, deferred, point, size};
use gpui_kit::{
    base::POPUP_PRIORITY,
    component::input::{EditorMode, InputModeKind},
};
use host::InlineAction;

const HEIGHT: f32 = 30.;
const WIDTH: f32 = 173.;
const CYCLE_WIDTH: f32 = 95.;
const MORE_WIDTH: f32 = 26.;

/// What extensions add to its menu.
fn added() -> MenuSpot {
    MenuSpot::new("editor/inlineCompletions/actions", Some(0), json!({}))
}

// Use the same geometry for prepaint and mouse tracking. A multiline
// suggestion on the first row must leave its continuation lines uncovered.
fn bounds(editor: &EditorState, preferred: f32, preview: &str) -> Option<Bounds<Pixels>> {
    if !EditorMode::has_inline_completion(editor) {
        return None;
    }
    let geometry = editor.prepaint_caret_geometry()?;
    let area = geometry.input_bounds();
    let caret = geometry.cursor_bounds();
    let line = geometry.line_height();
    let top = caret.top() + geometry.scroll_offset().y;
    if !area.contains(&point(caret.left(), top + line / 2.)) {
        return None;
    }
    let width = area.size.width.min(px(preferred));
    let height = px(HEIGHT);
    let x = (caret.left() - px(4.))
        .min(area.right() - width)
        .max(area.left());
    let above = top - height - px(2.);
    let y = if above >= area.top() {
        above
    } else {
        let below = top + line * preview.split('\n').count() as f32 + px(2.);
        if below + height > area.bottom() {
            return None;
        }
        below
    };
    Some(Bounds::new(point(x, y), size(width, height)))
}

impl Workbench {
    fn inline_toolbar_width(&self, count: usize) -> f32 {
        let cycle = if count > 1 { CYCLE_WIDTH } else { 0. };
        let has_more = !self.spot_entries(&added()).is_empty();
        WIDTH + cycle + if has_more { MORE_WIDTH } else { 0. }
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn inline_toolbar_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let (editor, _, _, count, preview) = self.inline.toolbar()?;
        bounds(editor.read(cx), self.inline_toolbar_width(count), preview)
    }

    pub(super) fn inline_toolbar_hovered(&self, pointer: Point<Pixels>, cx: &App) -> bool {
        let Some((editor, _, _, count, preview)) = self.inline.toolbar() else {
            return false;
        };
        let state = editor.read(cx);
        let Some(panel) = bounds(state, self.inline_toolbar_width(count), preview) else {
            return false;
        };
        let visible = self.inline.toolbar_visible();
        if visible && panel.dilate(px(3.)).contains(&pointer) {
            return true;
        }
        let Some(geometry) = state.prepaint_caret_geometry() else {
            return false;
        };
        let area = geometry.input_bounds();
        if !area.contains(&pointer) {
            return false;
        }
        let caret = geometry.cursor_bounds();
        let dy = pointer.y - caret.top() - geometry.scroll_offset().y;
        if dy < px(0.) {
            return false;
        }
        let row = (f32::from(dy) / f32::from(geometry.line_height())) as usize;
        let Some(text) = preview.split('\n').nth(row) else {
            return false;
        };
        let x = if row == 0 {
            caret.right()
        } else {
            area.left() + state.line_number_width()
        };
        // Keep a path across short or empty continuation lines to a toolbar
        // placed below the preview. Only the text itself opens the toolbar.
        if visible
            && panel.top() > caret.top()
            && (panel.left()..=panel.right()).contains(&pointer.x)
        {
            return true;
        }
        let system = cx.text_system();
        let doc = self
            .text_editor_index(&editor)
            .and_then(|ix| self.tabs[ix].text());
        let letters = match doc {
            Some(doc) => self.letters(doc.path.as_deref(), doc.language(), cx),
            None => self.letters(None, "", cx),
        };
        let font = system.resolve_font(&letters.font);
        let cell = system.ch_advance(font, letters.size).unwrap_or(px(8.));
        !text.is_empty() && (x..=x + cell * text.chars().count() as f32).contains(&pointer.x)
    }

    fn inline_toolbar_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        const ALWAYS: &str = "editor.action.inlineSuggest.toggleAlwaysShowToolbar";
        let is_on = self
            .settings
            .get("editor.inlineSuggest.showToolbar", "onHover")
            == "always";
        let menu = NativeMenu::new();
        let menu = menu.menu_with_check("Always Show Toolbar", is_on, Box::new(Cmd(ALWAYS)));
        let menu = self.spot_menu(menu, &added());
        self.open_menu("inline-toolbar", menu, w, cx);
    }

    pub(super) fn inline_toolbar(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (editor, session, index, count, preview) = self.inline.toolbar()?;
        let preview = preview.to_owned();
        let width = self.inline_toolbar_width(count);
        let colors = theme::palette(cx);
        let control = |id: &'static str, title: &'static str, action: fn() -> InlineAction| {
            tool_button(id, title, cx).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if app.inline.toolbar_visible()
                        && app
                            .inline
                            .toolbar()
                            .is_some_and(|(_, s, i, _, _)| (s, i) == (session, index))
                    {
                        app.inline_action(action(), window, cx);
                        cx.notify();
                    }
                }),
            )
        };
        let mut panel = row()
            .id("inline-toolbar")
            .occlude()
            .overflow_hidden()
            .px(px(3.))
            .rounded(px(5.))
            .raised(colors)
            .border_1()
            .border_color(rgb(colors.input_border))
            .bg(rgb(colors.picker))
            .text_color(rgb(colors.text))
            .text_size(px(12.))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            });
        if count > 1 {
            panel = panel
                .child(
                    control(
                        "inline-previous",
                        with_keys("Previous Suggestion (⌥[)", "Previous Suggestion (Alt+[)"),
                        || InlineAction::ShowPrevious,
                    )
                    .child(icon(icons::ARROW_LEFT, 14., colors.text)),
                )
                .child(
                    row()
                        .w(px(42.))
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(format!("{} / {count}", index + 1)),
                )
                .child(
                    control(
                        "inline-next",
                        with_keys("Next Suggestion (⌥])", "Next Suggestion (Alt+])"),
                        || InlineAction::ShowNext,
                    )
                    .child(icon(icons::ARROW_RIGHT, 14., colors.text)),
                )
                .child(
                    div()
                        .w(px(1.))
                        .h(px(15.))
                        .mx(px(3.))
                        .bg(rgb(colors.input_border)),
                );
        }
        let panel = panel
            .child(
                control("inline-accept", "Accept Suggestion (Tab)", || {
                    InlineAction::Commit
                })
                .w(px(58.))
                .flex_shrink_1()
                .child("Accept"),
            )
            .child(
                control(
                    "inline-word",
                    with_keys("Accept Next Word (⌘→)", "Accept Next Word (Ctrl+→)"),
                    || InlineAction::AcceptNextWord,
                )
                .w(px(46.))
                .flex_shrink_1()
                .child("Word"),
            )
            .child(
                control("inline-line", "Accept Next Line", || {
                    InlineAction::AcceptNextLine
                })
                .w(px(38.))
                .flex_shrink_1()
                .child("Line"),
            )
            .child(
                control("inline-hide", "Hide Suggestion (Esc)", || {
                    InlineAction::Hide
                })
                .child(icon(icons::CLOSE, 14., colors.text)),
            )
            .when(!self.spot_entries(&added()).is_empty(), |panel| {
                let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
                let more = tool_button("inline-more", "More Actions...", cx)
                    .child(icon(glyph, 14., colors.text))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            app.inline_toolbar_menu(w, cx);
                        }),
                    );
                panel.child(more)
            });
        Some(
            deferred(
                canvas(
                    move |_, window, cx| {
                        let bounds = bounds(editor.read(cx), width, &preview)?;
                        let mut layer = panel
                            .w(bounds.size.width)
                            .h(bounds.size.height)
                            .into_any_element();
                        layer.prepaint_as_root(
                            bounds.origin,
                            bounds.size.map(AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        Some(layer)
                    },
                    |_, layer: Option<AnyElement>, window, cx| {
                        if let Some(mut layer) = layer {
                            layer.paint(window, cx);
                        }
                    },
                )
                .absolute(),
            )
            .with_priority(POPUP_PRIORITY),
        )
    }
}
