//! Completions remain part of the editor. A separate text input would swallow
//! characters, break IME composition, and send the wrong document to providers.
use super::*;
use crate::workbench::completions::layout::{Frame, List};
use completions::{Item, Menu, Row, State};
use gpui::{
    AnyElement, App, AvailableSpace, FontWeight, HighlightStyle, canvas, deferred, point, size,
};
use gpui_kit::{base::POPUP_PRIORITY, component::ActiveTheme};

mod details;
pub(crate) mod edges;

/// The icon and color of a kind, which Code - OSS numbers like this.
fn symbol(kind: Option<u32>, text: u32) -> (char, &'static str, u32, u32) {
    const PURPLE: (u32, u32) = (0xb180d7, 0x652d90);
    const ORANGE: (u32, u32) = (0xee9d28, 0xd67e00);
    const BLUE: (u32, u32) = (0x75beff, 0x007acc);
    let plain = (text, text);
    let (glyph, name, (dark, light)) = match kind {
        Some(0) => ('\u{ea8c}', "method", PURPLE),
        Some(1) => ('\u{ea8c}', "function", PURPLE),
        Some(2) => ('\u{ea8c}', "constructor", PURPLE),
        Some(3) => ('\u{eb5f}', "field", BLUE),
        Some(4) => ('\u{ea88}', "variable", BLUE),
        Some(5) => ('\u{eb5b}', "class", ORANGE),
        Some(6) => ('\u{ea91}', "struct", plain),
        Some(7) => ('\u{eb61}', "interface", BLUE),
        Some(8) => ('\u{ea8b}', "module", plain),
        Some(9) => ('\u{eb65}', "property", plain),
        Some(10) => ('\u{ea86}', "event", ORANGE),
        Some(11) => ('\u{eb64}', "operator", plain),
        Some(12) => ('\u{ea96}', "unit", plain),
        Some(13) => ('\u{ea95}', "value", plain),
        Some(14) => ('\u{eb5d}', "constant", plain),
        Some(15) => ('\u{ea95}', "enumerator", ORANGE),
        Some(16) => ('\u{eb5e}', "enumeratorMember", BLUE),
        Some(17) => ('\u{eb62}', "keyword", plain),
        Some(18) => ('\u{ea93}', "text", plain),
        Some(19) => ('\u{eb5c}', "color", plain),
        Some(20) => ('\u{eb60}', "file", plain),
        Some(21) => ('\u{ea94}', "reference", plain),
        Some(22) => ('\u{eb5c}', "customcolor", plain),
        Some(23) => ('\u{ea83}', "folder", plain),
        Some(24) => ('\u{ea92}', "typeParameter", plain),
        Some(25) => ('\u{eb99}', "user", plain),
        Some(26) => ('\u{eb0c}', "issue", plain),
        Some(27) => ('\u{eb6d}', "tool", plain),
        Some(28) => ('\u{eb66}', "snippet", plain),
        _ => ('\u{eb65}', "property", plain),
    };
    (glyph, name, dark, light)
}

/// The same for a screen reader.
pub(in crate::workbench) fn kind_words(kind: Option<u32>) -> &'static str {
    match kind {
        Some(16) => "enumerator member",
        Some(22) => "color",
        Some(24) => "type parameter",
        Some(_) => symbol(kind, 0).1,
        None => "",
    }
}

const COLOR: u32 = 19;
const FILE: u32 = 20;
const FOLDER: u32 = 23;

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// The colors of the list, all of which a theme can choose.
#[derive(Clone, Copy)]
struct Look {
    back: u32,
    border: u32,
    text: u32,
    match_: u32,
    selected: u32,
    selected_text: u32,
    selected_match: u32,
    outline: Option<u32>,
    status: u32,
}

impl Look {
    fn new(cx: &App) -> Self {
        let colors = theme::palette(cx);
        let back = theme::named_color(cx, "editorSuggestWidget.background", colors.picker)
            .unwrap_or(colors.picker);
        let named = |key: &str, other: u32| {
            theme::named_color(cx, &format!("editorSuggestWidget.{key}"), back).unwrap_or(other)
        };
        let text = named("foreground", colors.text);
        let match_ = named("highlightForeground", colors.link);
        let selected_text = named("selectedForeground", colors.active_text);
        Self {
            back,
            border: named("border", colors.input_border),
            text,
            match_,
            selected: named("selectedBackground", colors.active),
            selected_text,
            selected_match: named("focusHighlightForeground", match_),
            outline: theme::named_color(cx, "editorSuggestWidget.focusOutline", back),
            status: theme::named_color(cx, "editorSuggestWidgetStatus.foreground", back)
                .unwrap_or(colors.dim),
        }
    }
}

impl Workbench {
    /// The status bar that a setting adds below the list.
    fn suggestion_status(&self, menu: &Menu) -> bool {
        !menu.choice
            && !matches!(menu.state, State::Loading | State::Empty)
            && self.active_suggest_flag("editor.suggest.showStatusBar", false)
    }

    fn active_suggest_flag(&self, key: &str, default: bool) -> bool {
        (self.tabs.get(self.active).and_then(Tab::text))
            .map_or(default, |doc| self.suggest_flag(doc, key, default))
    }

    fn suggestion_icon(&self, item: &Item, text: u32, active: bool, cx: &App) -> AnyElement {
        const SIZE: f32 = 16.;
        let data = &item.data;
        let detail = data.detail.as_deref().unwrap_or_default();
        let named = |path: &str| PathBuf::from(path.trim_end_matches(['/', '\\']));
        match data.kind {
            Some(COLOR) => {
                if let Some(color) = data.color {
                    return div()
                        .size(px(SIZE))
                        .flex_shrink_0()
                        .p(px(3.))
                        .child(
                            div()
                                .size_full()
                                .border_1()
                                .border_color(rgb(0))
                                .bg(rgb(color)),
                        )
                        .into_any_element();
                }
            }
            Some(FILE) => {
                // One of them can be a sentence instead of a name.
                let path = named(&data.label);
                let path = match self.file_icons.has_file(&path) {
                    true => path,
                    false if !detail.is_empty() => named(detail),
                    false => path,
                };
                return self.file_icons.file(&path, document::language(&path), cx);
            }
            Some(FOLDER) => {
                if let Some(image) = self
                    .file_icons
                    .folder(&named(&data.label), false, false, cx)
                {
                    return image.into_any_element();
                }
            }
            _ => {}
        }
        let (glyph, name, dark, light) = symbol(data.kind, text);
        let color = match active {
            true => theme::named_color(cx, "editorSuggestWidget.selectedIconForeground", text),
            false => None,
        };
        let color = color.unwrap_or_else(|| {
            theme::tint(cx, &format!("symbolIcon.{name}Foreground"), dark, light)
        });
        let glyph = icons::codicon(glyph);
        div()
            .size(px(SIZE))
            .flex_shrink_0()
            .when_some(glyph, |s, svg| s.child(icon(&svg, SIZE, color)))
            .into_any_element()
    }

    fn suggestion_row(
        &self,
        menu: &Menu,
        row_: &Row,
        item: &Item,
        ix: usize,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let data = &item.data;
        let id = data.id;
        let active = menu.selected == Some(ix);
        let text = if active {
            look.selected_text
        } else {
            look.text
        };
        let metrics = self.suggestion_metrics();
        let panel = !menu.choice && self.completion.stored.details;
        let known = match self.completion.details(id) {
            Some(completions::Details::Known(known)) => known.details.detail.as_deref(),
            _ => None,
        };
        // A text next to the name is always there. Without one the selected
        // row shows its type, unless the panel does that.
        let plain = data.suffix.is_none() && data.note.is_none();
        let right = match plain {
            true if active && !panel => known.or(data.detail.as_deref()),
            true => None,
            false => data.note.as_deref(),
        };
        let right = right.filter(|text| {
            !text.is_empty() && self.active_suggest_flag("editor.suggest.showInlineDetails", true)
        });
        let style = HighlightStyle {
            color: Some(
                rgb(if active {
                    look.selected_match
                } else {
                    look.match_
                })
                .into(),
            ),
            font_weight: (menu.state != State::Frozen).then_some(FontWeight::BOLD),
            ..Default::default()
        };
        let label = one_line(&data.label);
        let places = if data.deprecated {
            &[][..]
        } else {
            &row_.score.places
        };
        let runs = label
            .char_indices()
            .enumerate()
            .filter(|(index, _)| places.contains(index))
            .map(|(_, (at, c))| (at..at + c.len_utf8(), style))
            .collect::<Vec<_>>();
        let fits = self.active_suggest_flag("editor.suggest.fitWidthToDetails", false);
        let chevron = active && !panel && !self.suggestion_status(menu) && self.can_expand(item);
        row()
            .id(("suggestion", id as usize))
            .group("suggestion")
            .relative()
            .w_full()
            .h(px(metrics.height))
            .pl(px(4.))
            .pr(px(10.))
            .cursor_pointer()
            .text_color(rgb(text))
            .when(active, |s| {
                s.bg(rgb(look.selected))
                    .when_some(look.outline, |s, color| {
                        s.border_1().border_color(rgb(color))
                    })
            })
            .when(!active, |s| s.hover(|s| s.hovered(theme::palette(cx))))
            .when(
                self.active_suggest_flag("editor.suggest.showIcons", true),
                |s| {
                    s.child(
                        div()
                            .mr(px(4.))
                            .child(self.suggestion_icon(item, text, active, cx)),
                    )
                },
            )
            .child(
                row()
                    .min_w_0()
                    .overflow_hidden()
                    .when(!fits, |s| s.flex_1())
                    .when(fits, |s| s.flex_shrink_0().flex_grow(1.))
                    .child(
                        div()
                            .truncate()
                            .when(data.deprecated, |s| s.line_through().opacity(0.66))
                            .child(
                                gpui::StyledText::new(SharedString::from(label))
                                    .with_highlights(runs),
                            ),
                    )
                    .when_some(data.suffix.as_ref(), |s, suffix| {
                        s.child(div().opacity(0.6).truncate().child(one_line(suffix)))
                    }),
            )
            .when_some(right, |s, right| {
                s.child(
                    div()
                        .when(!fits, |s| s.max_w(relative(0.7)))
                        .min_w_0()
                        .ml(px(metrics.font * 1.1))
                        .when(chevron, |s| s.group_hover("suggestion", |s| s.mr(px(20.))))
                        .truncate()
                        .text_size(px(metrics.font * 0.85))
                        .child(one_line(right)),
                )
            })
            .when(chevron, |s| {
                s.child(
                    div()
                        .id("suggestion-more")
                        .named(Role::Button, "Read More")
                        .absolute()
                        .right(px(10.))
                        .size(px(18.))
                        .invisible()
                        .group_hover("suggestion", |s| s.visible())
                        .tooltip(|w, cx| Tooltip::new("Read More").build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .when_some(icons::codicon('\u{eab6}'), |s, svg| {
                            s.child(icon(&svg, 16., text))
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, w, cx| {
                                w.prevent_default();
                                cx.stop_propagation();
                                this.toggle_details(cx);
                            }),
                        ),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    this.accept_suggestion(id, event.modifiers.shift, w, cx);
                }),
            )
    }

    fn suggestion_actions(
        &self,
        menu: &Menu,
        look: Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let context = self.suggest_context(cx);
        let os = cx.platform_info().os;
        let action = |id: &'static str, title: &'static str, cx: &mut Context<Self>| {
            let key = self.list_key(id, context.keys_of(id, os), window, cx);
            let key = key.map(|key| key.replace("Enter", "⏎").replace("Escape", "Esc"));
            let title = key.map_or(title.to_owned(), |key| format!("{title} ({key})"));
            div()
                .id(id)
                .named(Role::Button, title.clone())
                .cursor_pointer()
                .hover(|s| s.underline())
                .child(title)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        this.suggest_command(id, &Value::Null, w, cx);
                    }),
                )
        };
        let is = |key: &str| context.get(key) == Some("true");
        let replaces = context.get("suggestionInsertMode") == Some("replace");
        let mut left = vec![];
        if menu.selected.is_none() {
            left.push(action("focusSuggestion", say("Select"), cx));
        } else {
            let names = if replaces {
                [say("Replace"), say("Insert")]
            } else {
                [say("Insert"), say("Replace")]
            };
            left.push(action("acceptSelectedSuggestion", names[0], cx));
            if is("suggestionHasInsertAndReplaceRange") {
                left.push(action("acceptAlternativeSelectedSuggestion", names[1], cx));
            }
        }
        let more = if is("suggestWidgetDetailsVisible") {
            say("Show Less")
        } else {
            say("Show More")
        };
        let right = is("suggestionCanResolve").then(|| action("toggleSuggestionDetails", more, cx));
        let metrics = self.suggestion_metrics();
        row()
            .h(px(metrics.height))
            .flex_shrink_0()
            .px(px(4.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(look.border))
            .text_size(px(metrics.font * 0.8))
            .text_color(rgb(look.status))
            .overflow_hidden()
            .children(left)
            .child(div().flex_1())
            .children(right)
    }

    fn suggestion_list(
        &self,
        menu: &Menu,
        frame: Frame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = Look::new(cx);
        let metrics = self.suggestion_metrics();
        let number = menu.number;
        let popup = col()
            .id("editor-suggestions")
            .occlude()
            .children(webview_cutout(cx))
            .w(px(frame.w))
            .h(px(frame.h))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(look.border))
            .rounded(px(4.))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .text_size(px(metrics.font))
            .line_height(px(metrics.height))
            .font(self.suggestion_font(cx))
            .raised(theme::palette(cx))
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_mouse_down_out(
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let inside = this.completion.frames.get().is_some_and(|(list, panel)| {
                        let near = |frame: gpui::Bounds<gpui::Pixels>| {
                            frame.dilate(px(edges::OUTER)).contains(&event.position)
                        };
                        near(list) || panel.is_some_and(near)
                    });
                    if !inside && this.completion.menu().is_some_and(|m| m.number == number) {
                        this.cancel_completion(cx);
                    }
                }),
            );
        let message = match menu.state {
            State::Loading => Some(say("Loading...")),
            State::Empty => Some(say("No suggestions.")),
            _ => None,
        };
        if let Some(message) = message {
            return popup.child(div().pl(px(22.)).child(message));
        }
        let list = uniform_list(
            "suggestions",
            self.completion.rows(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(menu) = this.completion.menu().filter(|m| m.number == number) else {
                    return vec![];
                };
                let Some(model) = this.completion.model() else {
                    return vec![];
                };
                range
                    .filter_map(|ix| {
                        let (row, item) = (model.rows.get(ix)?, model.row(ix)?);
                        Some(this.suggestion_row(menu, row, item, ix, look, cx))
                    })
                    .collect()
            }),
        )
        .track_scroll(&menu.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        popup.child(list).when(self.suggestion_status(menu), |s| {
            s.child(self.suggestion_actions(menu, look, window, cx))
        })
    }

    /// The width that shows every name together with its type.
    fn fitting_width(&self, window: &Window, cx: &App) -> Option<f32> {
        let menu = self.completion.menu()?;
        let model = self.completion.model()?;
        let metrics = self.suggestion_metrics();
        let system = window.text_system();
        let face = system.resolve_font(&self.suggestion_font(cx));
        let letter = |size: f32| {
            system
                .ch_advance(face, px(size))
                .map_or(size * 0.6, f32::from)
        };
        let count = |text: &str| text.chars().count() as f32;
        if menu.choice {
            let widest = model.items.iter().map(|item| count(&item.data.label));
            let widest = widest.fold(0., f32::max);
            return Some((widest * letter(metrics.font) + 46.).clamp(170., 430.));
        }
        if !self.active_suggest_flag("editor.suggest.fitWidthToDetails", false) {
            return None;
        }
        let (name, type_) = (letter(metrics.font), letter(metrics.font * 0.85));
        let width = |item: &Item| {
            let data = &item.data;
            let of = |text: &Option<String>| text.as_deref().map_or(0., count);
            let plain = data.suffix.is_none() && data.note.is_none();
            let right = if plain {
                of(&data.detail)
            } else {
                of(&data.note)
            };
            (count(&data.label) + of(&data.suffix)) * name + right * type_
        };
        let widest = model.items.iter().map(width).fold(0., f32::max);
        Some((widest + 24. + 1.1 * metrics.font + 30.).max(430.))
    }

    /// Builds the list and the panel for this place in the window.
    fn suggestion_layers(
        &mut self,
        caret: (f32, f32, f32),
        editor_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Vec<(AnyElement, Frame)>, bool)> {
        let menu = self.completion.menu()?;
        let metrics = self.suggestion_metrics();
        let view = window.viewport_size();
        let view = (f32::from(view.width), f32::from(view.height));
        let status = self.suggestion_status(menu);
        let width = self.fitting_width(window, cx);
        let dragged = self.completion.drag.filter(|drag| !drag.panel);
        let placed = List {
            window: view,
            caret,
            rows: self.completion.rows(),
            row: metrics.height,
            status,
            message: matches!(menu.state, State::Loading | State::Empty),
            size: match menu.choice {
                true => None,
                false => dragged
                    .map(|drag| drag.size)
                    .or(self.completion.stored.size),
            },
            side: dragged.map(|drag| drag.above),
            width: match menu.choice {
                true => width,
                false => width.map(|width| width.min(editor_width.max(430.))),
            },
        }
        .place();
        let frame = placed.frame;
        let shown = (frame.h - 2. - if status { metrics.height } else { 0. }) / metrics.height;
        self.completion.page.set(shown.floor().max(1.) as usize);
        let menu = self.completion.menu()?;
        let mut layers = vec![(
            self.suggestion_list(menu, frame, window, cx)
                .into_any_element(),
            frame,
        )];
        let panel = self.details_layer(view, placed, window, cx);
        let bounds = |frame: Frame| {
            gpui::Bounds::new(
                point(px(frame.x), px(frame.y)),
                size(px(frame.w), px(frame.h)),
            )
        };
        self.completion.frames.set(Some((
            bounds(frame),
            panel.as_ref().map(|(_, panel)| bounds(panel.frame)),
        )));
        let message = matches!(self.completion.menu()?.state, State::Loading | State::Empty);
        if !message && !self.completion.menu()?.choice {
            layers.extend(self.list_edges(placed, cx));
        }
        if let Some((element, placed)) = panel {
            layers.push((element, placed.frame));
            layers.extend(self.panel_edges(placed, cx));
        }
        layers.extend(self.edge_drag(view, cx));
        Some((layers, placed.above))
    }

    pub(super) fn editor_overlays(
        &self,
        editor: Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let owner = cx.entity();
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
                    let line = geometry.line_height();
                    let top = caret.top() + geometry.scroll_offset().y;
                    let bottom = top + line;
                    if !area.contains(&point(caret.left(), top + line / 2.)) {
                        owner.read(cx).completion.frames.set(None);
                        return None;
                    }
                    let mut layers = Vec::with_capacity(4);
                    let (mut upper, mut lower) = (top - px(2.), bottom + px(2.));
                    let suggestions = owner.update(cx, |app, cx| {
                        let place = [caret.left(), top, bottom].map(f32::from);
                        let width = f32::from(area.size.width);
                        app.suggestion_layers(place.into(), width, window, cx)
                    });
                    if let Some((popups, above)) = suggestions {
                        let covered = popups[0].1;
                        if above {
                            upper = px(covered.y - 2.);
                        } else {
                            lower = px(covered.bottom() + 2.);
                        }
                        for (mut layer, frame) in popups {
                            layer.prepaint_as_root(
                                point(px(frame.x), px(frame.y)),
                                size(px(frame.w), px(frame.h)).map(AvailableSpace::Definite),
                                window,
                                cx,
                            );
                            layers.push(layer);
                        }
                    } else {
                        owner.read(cx).completion.frames.set(None);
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
                            let x =
                                (caret.left() - px(4.)).clamp(area.left(), area.right() - width);
                            layer.prepaint_at(point(x, y), window, cx);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_glyph() {
        for kind in 0..29 {
            let (glyph, ..) = symbol(Some(kind), 0);
            assert!(icons::codicon(glyph).is_some(), "{kind}");
        }
    }
}
