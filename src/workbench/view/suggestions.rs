//! Completions remain part of the editor. A separate text input would swallow
//! characters, break IME composition, and send the wrong document to providers.
use super::*;
use gpui::{AnyElement, AvailableSpace, canvas, deferred, point, size};
use gpui_kit::base::POPUP_PRIORITY;

const HEIGHT: f32 = 23.;

// The protocol uses Code - OSS internal CompletionItemKind values.
fn symbol(kind: Option<u32>) -> char {
    match kind {
        Some(0..=2) => '\u{ea8c}',
        Some(3) => '\u{eb5f}',
        Some(4) => '\u{ea88}',
        Some(5 | 6) => '\u{eb5b}',
        Some(7) => '\u{eb61}',
        Some(8) => '\u{ea8b}',
        Some(9) => '\u{eb65}',
        Some(10) => '\u{ea86}',
        Some(13..=15) => '\u{ea95}',
        Some(16) => '\u{eb5e}',
        Some(17) => '\u{eb62}',
        Some(20) => '\u{eb60}',
        Some(28) => '\u{eb66}',
        _ => '\u{ea93}',
    }
}

impl Workbench {
    fn suggestion_menu(
        &self,
        menu: &completions::Menu,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, f32, f32) {
        let colors = theme::palette(cx);
        let session = menu.session;
        let rows = menu.items.len().min(10);
        let preferred_width = if menu.snippet_choice {
            let chars = menu
                .items
                .iter()
                .map(|item| item.label.chars().count())
                .max()
                .unwrap_or(0);
            (chars as f32 * 9. + 52.).clamp(170., 430.)
        } else {
            430.
        };
        let list = uniform_list(
            "suggestions",
            menu.items.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(menu) = this.completion.menu().filter(|m| m.session == session) else {
                    return vec![];
                };
                range
                    .map(|ix| {
                        let item = &menu.items[ix];
                        let active = ix == menu.selected;
                        let glyph = icons::codicon(symbol(item.kind));
                        row()
                            .id(ix)
                            .w_full()
                            .h(px(HEIGHT))
                            .px(px(6.))
                            .gap(px(6.))
                            .cursor_pointer()
                            .when(active, |s| {
                                s.bg(rgb(colors.active)).text_color(rgb(colors.active_text))
                            })
                            .when(!active, |s| s.hover(|s| s.bg(rgb(colors.hover))))
                            .when_some(glyph, |s, svg| {
                                s.child(icon(
                                    &svg,
                                    15.,
                                    if active {
                                        colors.active_text
                                    } else {
                                        colors.link
                                    },
                                ))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family("Menlo")
                                    .child(item.label.clone()),
                            )
                            .when_some(item.detail.as_ref(), |s, detail| {
                                s.child(
                                    div()
                                        .max_w(relative(0.6))
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(rgb(if active {
                                            colors.active_text
                                        } else {
                                            colors.dim
                                        }))
                                        .child(detail.clone()),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, w, cx| {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    this.choose_completion(
                                        session,
                                        ix,
                                        event.modifiers.shift,
                                        w,
                                        cx,
                                    );
                                }),
                            )
                    })
                    .collect()
            }),
        )
        .track_scroll(&menu.scroll)
        .size_full();
        let popup = col()
            .id("editor-suggestions")
            .occlude()
            .overflow_hidden()
            .border_1()
            .border_color(rgb(colors.input_border))
            .rounded(px(4.))
            .bg(rgb(colors.picker))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .shadow_lg()
            .child(list)
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if this.completion.menu().is_some_and(|m| m.session == session) {
                    this.cancel_completion(cx);
                }
            }));

        (popup, preferred_width, HEIGHT * rows as f32 + 2.)
    }

    pub(super) fn editor_overlays(
        &self,
        editor: Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let suggestions = self
            .completion
            .menu()
            .map(|menu| self.suggestion_menu(menu, cx));
        let hint = self
            .signatures
            .visible
            .as_ref()
            .map(|hint| self.parameter_hints(hint, cx));
        // Defer until after Editor prepaint so scrolling, wrapping and split
        // resizing use the same frame's geometry for paint and pointer events.
        deferred(
            canvas(
                move |_, window, cx| {
                    let state = editor.read(cx);
                    let geometry = state.prepaint_caret_geometry()?;
                    let area = geometry.input_bounds();
                    let caret = geometry.cursor_bounds();
                    let top = caret.top() + geometry.scroll_offset().y;
                    let bottom = top + geometry.line_height();
                    let below = area.bottom() - bottom - px(2.);
                    let above = top - area.top() - px(2.);
                    if !area.contains(&point(caret.left(), top + geometry.line_height() / 2.)) {
                        return None;
                    }
                    let mut layers = Vec::with_capacity(2);
                    let (mut upper, mut lower) = (top - px(2.), bottom + px(2.));
                    let place_x =
                        |width| (caret.left() - px(4.)).clamp(area.left(), area.right() - width);
                    if let Some((popup, preferred_width, preferred_height)) = suggestions {
                        let width = area.size.width.min(px(preferred_width));
                        let height = px(preferred_height).min(above.max(below));
                        if width > px(0.) && height >= px(HEIGHT) {
                            let y = if height <= below {
                                lower += height + px(4.);
                                bottom + px(2.)
                            } else {
                                upper -= height + px(4.);
                                top - height - px(2.)
                            };
                            let mut layer = popup.w(width).h(height).into_any_element();
                            layer.prepaint_as_root(
                                point(place_x(width), y),
                                size(width, height).map(AvailableSpace::Definite),
                                window,
                                cx,
                            );
                            layers.push(layer);
                        }
                    }
                    // Prefer the space above the caret for signature help. If
                    // necessary, stack below the list without covering a row.
                    if let Some(card) = hint {
                        let available = (upper - area.top()).max(area.bottom() - lower);
                        let width = area.size.width.min(px(465.));
                        if available >= px(34.) && width > px(0.) {
                            let mut layer = card
                                .w(width)
                                .max_h(available.min(px(215.)))
                                .into_any_element();
                            let measured = layer.layout_as_root(
                                size(AvailableSpace::Definite(width), AvailableSpace::MinContent),
                                window,
                                cx,
                            );
                            let y = if upper - area.top() >= measured.height {
                                upper - measured.height
                            } else {
                                lower
                            };
                            layer.prepaint_at(point(place_x(width), y), window, cx);
                            layers.push(layer);
                        }
                    }
                    Some(layers)
                },
                |_, layers: Option<Vec<AnyElement>>, window, cx| {
                    for mut layer in layers.into_iter().flatten() {
                        layer.paint(window, cx);
                    }
                },
            )
            .absolute(),
        )
        .with_priority(POPUP_PRIORITY)
    }
}
