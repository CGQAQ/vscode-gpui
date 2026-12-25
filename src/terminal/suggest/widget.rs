//! The list of suggestions and the panel with details. Both look like those of
//! an editor, with the text of the terminal.
use super::*;
use crate::{
    registry::details::https_link,
    theme::{self, Marks as _},
    workbench::{
        completions::layout::{self, Frame, List as Place, Panel, Placed},
        icons,
        locale::{Tooltip, translated},
        sites,
        suggestion_edges::{OUTER, cursor, strips},
    },
};
use gpui::{
    AnyElement, App, AvailableSpace, DispatchPhase, FontWeight, HighlightStyle, MouseUpEvent, Role,
    SharedString, StyledText, canvas, deferred, point, relative, size, uniform_list,
};
use gpui_kit::{
    base::POPUP_PRIORITY,
    component::{
        text::{TextView, TextViewState},
        tooltip,
    },
};

type Layer = (AnyElement, Frame);

/// The picture of a name, which can be one of a folder.
type Icon = Box<dyn Fn(&str, bool, &App) -> Option<AnyElement>>;

/// What the list borrows from the workbench.
pub struct Dress {
    /// The icon of a file or folder in the theme.
    pub icon: Icon,
    /// Keeps web pages from covering the list.
    pub cutout: Box<dyn Fn() -> Option<AnyElement>>,
}

/// The icon and the color of a kind.
fn symbol(kind: Option<u8>, text: u32) -> (char, &'static str, &'static str, u32, u32) {
    const PURPLE: (u32, u32) = (0xb180d7, 0x652d90);
    const ORANGE: (u32, u32) = (0xee9d28, 0xd67e00);
    const BLUE: (u32, u32) = (0x75beff, 0x007acc);
    let plain = (text, text);
    let (glyph, name, usual, (dark, light)) = match kind {
        Some(0) => ('\u{eb60}', "file", "file", plain),
        Some(1) => ('\u{ea83}', "folder", "folder", plain),
        Some(2) => ('\u{ea8c}', "method", "method", PURPLE),
        Some(3) => ('\u{ea8c}', "alias", "method", PURPLE),
        Some(4) => ('\u{ea88}', "argument", "variable", BLUE),
        Some(5) => ('\u{ea95}', "option", "enumerator", ORANGE),
        Some(6) => ('\u{eb5e}', "optionValue", "enumeratorMember", BLUE),
        Some(7) => ('\u{ec3f}', "flag", "enumerator", ORANGE),
        Some(8) => ('\u{eaee}', "symbolicLinkFile", "file", plain),
        Some(9) => ('\u{eaed}', "symbolicLinkFolder", "folder", plain),
        Some(10) => ('\u{eafc}', "commit", "file", plain),
        Some(11) => ('\u{ec6f}', "branch", "file", plain),
        Some(12) => ('\u{ea66}', "tag", "file", plain),
        Some(13) => ('\u{ec26}', "stash", "file", plain),
        Some(14) => ('\u{eb3a}', "remote", "file", plain),
        Some(15) => ('\u{ea64}', "pullRequest", "file", plain),
        Some(16) => ('\u{ec46}', "pullRequestDone", "file", plain),
        Some(INLINE | INLINE_TOP) => ('\u{ea6a}', "inlineSuggestion", "", plain),
        _ => ('\u{ea93}', "", "file", plain),
    };
    (glyph, name, usual, dark, light)
}

/// "git, method, The version control system"
fn spoken(data: &Completion) -> String {
    let mut kind = String::new();
    for ch in symbol(data.kind, 0).1.chars() {
        if ch.is_uppercase() {
            kind.push(' ');
        }
        kind.extend(ch.to_lowercase());
    }
    let suffix = data.suffix.as_deref().unwrap_or_default();
    let note = data.note.as_deref().unwrap_or_default();
    let label = format!("{}{suffix}", data.label);
    let parts = [&*label, note, &*kind, &*data.detail];
    let parts = parts.into_iter().filter(|part| !part.trim().is_empty());
    one_line(&parts.collect::<Vec<_>>().join(", "))
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

fn glyph(ch: char, size: f32, color: u32) -> Option<gpui::Svg> {
    let svg = icons::codicon(ch)?;
    let svg = gpui::svg().data(&svg).size(px(size)).flex_shrink_0();
    Some(svg.text_color(rgb(color)))
}

/// Whether the panel has more than the row.
pub(super) fn expands(data: &Completion) -> bool {
    !data.documentation.is_empty() || !data.detail.is_empty() && data.detail != data.label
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
    focus: u32,
    status: u32,
}

impl Look {
    fn new(cx: &App) -> Self {
        let colors = theme::palette(cx);
        let back = theme::named_color(cx, "editorSuggestWidget.background", colors.picker);
        let back = back.unwrap_or(colors.picker);
        let named = |key: &str, other: u32| {
            theme::named_color(cx, &format!("editorSuggestWidget.{key}"), back).unwrap_or(other)
        };
        let match_ = named("highlightForeground", colors.link);
        let status = theme::named_color(cx, "editorSuggestWidgetStatus.foreground", back);
        Self {
            back,
            border: named("border", colors.input_border),
            text: named("foreground", colors.text),
            match_,
            selected: named("selectedBackground", colors.active),
            selected_text: named("selectedForeground", colors.active_text),
            selected_match: named("focusHighlightForeground", match_),
            outline: theme::named_color(cx, "editorSuggestWidget.focusOutline", back),
            focus: theme::named_color(cx, "focusBorder", back).unwrap_or(colors.link),
            status: status.unwrap_or(colors.dim),
        }
    }
}

/// A command, its text or icon, and what it says about itself.
type Button = (&'static str, Result<&'static str, char>, &'static str);

/// The buttons below the list.
fn buttons(rules: &Rules) -> [Option<Button>; 4] {
    let mode = match rules.selection {
        Selection::Never => (
            "changeSelectionModeNever",
            Ok("Selection Mode: None"),
            "Do not select the top suggestion until down is pressed, at which point Tab or Enter will accept the suggestion. Activate to change.",
        ),
        Selection::Partial => (
            "changeSelectionModePartial",
            Ok("Selection Mode: Partial (Tab)"),
            "Partially select the top suggestion, Tab will accept a suggestion when visible. Activate to change.",
        ),
        Selection::Always => (
            "changeSelectionModeAlways",
            Ok("Selection Mode: Always (Tab or Enter)"),
            "Always select the top suggestion, Tab or Enter will accept a suggestion when visible. Activate to change.",
        ),
    };
    let typing = if (rules.commands || rules.arguments) && rules.on_triggers {
        (
            "doNotShowSuggestOnType",
            Err('\u{ea70}'),
            "Don't show IntelliSense unless triggered explicitly. This disables the quick suggestions and suggest on trigger characters settings.",
        )
    } else {
        (
            "showSuggestOnType",
            Err('\u{eae7}'),
            "Show IntelliSense while typing. This enables the quick suggestions for commands and arguments, and suggest on trigger characters settings.",
        )
    };
    [
        // The list of a key always has its first row selected.
        rules.opens().then_some(mode),
        Some(typing),
        Some(("suggestLearnMore", Err('\u{eb32}'), "Learn More")),
        Some(("configureSuggestSettings", Err('\u{eaf8}'), "Configure")),
    ]
}

impl Terminal {
    pub fn dress_suggestions(&mut self, dress: Dress) {
        self.suggest.dress = Some(dress);
    }

    /// The height of a row and the size of its text.
    fn suggestion_metrics(&self) -> (f32, f32) {
        let font = f32::from(self.look.size);
        let least = if cfg!(target_os = "macos") { 1.5 } else { 1.35 };
        let line = f32::from(self.look.cell.height).max(least * font);
        (line.round(), font)
    }

    fn suggestion_icon(&self, item: &Item, look: Look, active: bool, cx: &App) -> AnyElement {
        const SIZE: f32 = 16.;
        let kind = item.data.kind;
        if let Some(FILE | FOLDER) = kind
            && let Some(dress) = &self.suggest.dress
            && let Some(icon) = (dress.icon)(&item.data.label, kind == Some(FOLDER), cx)
        {
            return icon;
        }
        let (ch, name, usual, dark, light) = symbol(kind, look.text);
        let selected = theme::named_color(
            cx,
            "editorSuggestWidget.selectedIconForeground",
            look.selected,
        );
        let color = selected.filter(|_| active).unwrap_or_else(|| {
            let own = format!("terminalSymbolIcon.{name}Foreground");
            theme::named_color(cx, &own, look.back).unwrap_or_else(|| {
                theme::tint(cx, &format!("symbolIcon.{usual}Foreground"), dark, light)
            })
        });
        div()
            .size(px(SIZE))
            .flex_shrink_0()
            .children(glyph(ch, SIZE, color))
            .into_any_element()
    }

    /// The selected row, for a screen reader: its texts, its place and how many
    /// rows there are.
    pub fn spoken_suggestion(&self) -> Option<(String, usize, usize)> {
        let list = self.suggest.list.as_ref()?;
        let selected = list.selected?;
        let words = spoken(&list.items.get(list.rows.get(selected)?.item)?.data);
        Some((words, selected, list.rows.len()))
    }

    fn suggestion_row(
        &self,
        list: &List,
        ix: usize,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let row = list.rows.get(ix)?;
        let item = list.items.get(row.item)?;
        let data = &item.data;
        let (height, font) = self.suggestion_metrics();
        let selected = list.selected == Some(ix);
        let partial = self.suggest.partial();
        let active = selected && !partial;
        let text = if active {
            look.selected_text
        } else {
            look.text
        };
        let bold = HighlightStyle {
            color: Some(
                rgb(if active {
                    look.selected_match
                } else {
                    look.match_
                })
                .into(),
            ),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let label = one_line(&data.label);
        let places = &row.score.places;
        let runs = (label.char_indices().enumerate())
            .filter(|(index, _)| places.contains(index))
            .map(|(_, (at, ch))| (at..at + ch.len_utf8(), bold))
            .collect::<Vec<_>>();
        // A text next to the name is always there. Without one the selected
        // row shows its details, unless the panel does that.
        let right = if data.suffix.is_some() || data.note.is_some() {
            data.note.as_deref()
        } else {
            let shown = selected && !self.suggest.kept.details;
            shown.then_some(data.detail.as_str())
        };
        let right = right.filter(|text| !text.is_empty()).map(|text| {
            // The name keeps its place as long as it can.
            div()
                .flex_shrink(4.)
                .max_w(relative(0.7))
                .min_w_0()
                .ml(px(font * 1.1))
                .truncate()
                .opacity(0.7)
                .text_size(px(font * 0.85))
                .child(one_line(text))
        });
        let element =
            div()
                .id(("terminal-suggestion", ix))
                .role(Role::ListBoxOption)
                .aria_label(spoken(data))
                .aria_position_in_set(ix)
                .aria_selected(selected)
                .flex()
                .items_center()
                .w_full()
                .h(px(height))
                .pl(px(4.))
                .pr(px(10.))
                .cursor_pointer()
                .text_color(rgb(text))
                .map(|s| match (selected, partial) {
                    (true, true) => s.border_1().border_color(rgb(look.focus)),
                    (true, false) => s
                        .bg(rgb(look.selected))
                        .when_some(look.outline, |s, color| {
                            s.border_1().border_color(rgb(color))
                        }),
                    _ => s.hover(|s| s.hovered(theme::palette(cx))),
                })
                .child(
                    div()
                        .mr(px(4.))
                        .child(self.suggestion_icon(item, look, active, cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_auto()
                        .min_w_0()
                        .overflow_hidden()
                        .child(div().truncate().child(
                            StyledText::new(SharedString::from(label)).with_highlights(runs),
                        ))
                        .when_some(data.suffix.as_ref(), |s, suffix| {
                            s.child(div().opacity(0.6).truncate().child(one_line(suffix)))
                        }),
                )
                .children(right)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        if let Some(list) = &mut this.suggest.list {
                            list.selected = Some(ix);
                        }
                        this.accept_suggestion(false, cx);
                    }),
                );
        Some(element.into_any_element())
    }

    fn suggestion_status(&self, look: Look, cx: &mut Context<Self>) -> gpui::Div {
        let (height, font) = self.suggestion_metrics();
        let [mode, others @ ..] = buttons(&self.suggest.rules);
        let button =
            |(name, face, help): (&'static str, Result<&'static str, char>, &'static str),
             cx: &mut Context<Self>| {
                div()
                    .id(name)
                    .role(Role::Button)
                    .aria_label(translated(help))
                    .cursor_pointer()
                    .flex_shrink_0()
                    .hover(|s| s.underline())
                    .tooltip(move |w, cx| Tooltip::new(help).build(w, cx))
                    .map(|s| match face {
                        Ok(text) => s.child(translated(text)),
                        Err(ch) => s.children(glyph(ch, 16., look.status)),
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            cx.emit(Wish::Suggest(Ask::Command(name)));
                        }),
                    )
            };
        div()
            .flex()
            .items_center()
            .h(px(height))
            .flex_shrink_0()
            .px(px(4.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(look.border))
            .text_size(px(font * 0.8))
            .text_color(rgb(look.status))
            .overflow_hidden()
            .children(mode.map(|it| button(it, cx)))
            .child(div().flex_1())
            .children(others.into_iter().flatten().map(|it| button(it, cx)))
    }

    fn suggestion_list(&self, frame: Frame, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let (height, font) = self.suggestion_metrics();
        let popup = div()
            .flex()
            .flex_col()
            .id("terminal-suggestions")
            .role(Role::ListBox)
            .aria_label(translated("Suggest"))
            .occlude()
            .children(self.suggestion_cutout())
            .w(px(frame.w))
            .h(px(frame.h))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(look.border))
            .rounded(px(4.))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .font(self.look.font.clone())
            .text_size(px(font))
            .line_height(px(height))
            .whitespace_nowrap()
            .shadow_lg()
            // The terminal keeps the focus, so that typing goes on.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                let frames = this.suggest.view.frames.get().unwrap_or_default();
                let near =
                    |frame: Bounds<Pixels>| frame.dilate(px(OUTER)).contains(&event.position);
                if !frames.into_iter().flatten().any(near) {
                    this.dismiss_suggestions(cx);
                }
            }));
        let Some(list) = &self.suggest.list else {
            let text = translated(self.suggest.message.unwrap_or_default());
            return popup
                .child(div().pl(px(22.)).child(gpui::text!(text)))
                .into_any_element();
        };
        let rows = uniform_list(
            "terminal-suggestion-rows",
            list.rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(list) = &this.suggest.list else {
                    return vec![];
                };
                range
                    .filter_map(|ix| this.suggestion_row(list, ix, look, cx))
                    .collect()
            }),
        )
        .track_scroll(&list.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        popup
            .child(rows)
            .when(self.suggest.rules.status, |s| {
                s.child(self.suggestion_status(look, cx))
            })
            .into_any_element()
    }

    fn suggestion_cutout(&self) -> Option<AnyElement> {
        (self.suggest.dress.as_ref()?.cutout)()
    }

    fn details_layer(
        &self,
        view: (f32, f32),
        list: Placed,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Panel)> {
        const LONGEST: usize = 100_000;
        let item = self.suggest.row()?;
        let data = &item.data;
        let explained = self.suggest.explained().filter(|_| self.suggest.explain);
        if !self.suggest.kept.details || explained.is_none() && !expands(data) {
            return None;
        }
        let (height, font) = self.suggestion_metrics();
        let state = &self.suggest.view;
        let row = self.suggest.list.as_ref()?.selected.unwrap_or_default();
        let detail = Some(match &explained {
            Some((provider, _)) => provider.clone(),
            None => data.detail.chars().take(LONGEST).collect(),
        });
        let detail = detail.filter(|text| !text.trim().is_empty());
        let docs = explained
            .as_ref()
            .map_or(&data.documentation, |(_, about)| about);
        let docs = Some(docs.as_str()).filter(|text| !text.trim().is_empty());
        let both = detail.is_some() && docs.is_some();
        let alone = detail.is_none();
        let link = theme::named_color(cx, "textLink.foreground", look.back);
        let link = link.unwrap_or(theme::palette(cx).link);
        let header = detail.map(|text| {
            div()
                .w_full()
                .pl(px(5.))
                .pt(px(4.))
                .pb(px(if both { 12. } else { 4. }))
                .pr(px(24.))
                .opacity(0.7)
                .whitespace_normal()
                .children(text.lines().map(|line| {
                    // An empty line still has its height.
                    let line = if line.is_empty() { " " } else { line };
                    div().w_full().child(line.to_owned())
                }))
        });
        let body = docs.map(|text| {
            let body = div().w_full().px(px(5.)).py(px(4.)).whitespace_normal();
            let body = body.when(alone, |s| s.pr(px(24.)));
            let formatted = data.markdown && explained.is_none();
            let Some((_, text)) = state.docs.as_ref().filter(|_| formatted) else {
                let lines = text.lines().map(|line| {
                    let line = if line.is_empty() { " " } else { line };
                    div().w_full().child(line.to_owned())
                });
                return body.children(lines);
            };
            // The text comes from an extension. It cannot run commands or load
            // anything, and only a click opens a page in the browser.
            body.text_color(rgb(link)).child(
                TextView::new(text)
                    .selectable(true)
                    .text_color(rgb(look.text))
                    .image_source(|_| {
                        gpui::ImageSource::from(|_: &mut Window, _: &mut App| {
                            let text = "Images are not loaded here".into();
                            Some(Err(gpui::ImageCacheError::Asset(text)))
                        })
                    })
                    .link(move |link, _| https_link(&link.url).map(|url| link.clone().url(url)))
                    .link_tooltip(|url, w, cx| tooltip::Tooltip::new(url.clone()).build(w, cx))
                    .on_link_click(|url, _, w, cx| {
                        if let Some(url) = https_link(url) {
                            sites::follow(&url, sites::From::Elsewhere, w, cx);
                        }
                    }),
            )
        });
        let close = div()
            .id("terminal-suggestion-details-close")
            .role(Role::Button)
            .aria_label(translated("Close"))
            .absolute()
            .top(px(6.))
            .right(px(2.))
            .size(px(height))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip(|w, cx| Tooltip::new("Close").build(w, cx))
            .children(glyph('\u{ea76}', 14., look.text))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    this.toggle_details(cx);
                }),
            );
        let border = if state.focused {
            look.focus
        } else {
            look.border
        };
        let mut element = div()
            .id("terminal-suggestion-details")
            .role(Role::Group)
            .aria_label("Suggestion Details")
            .size_full()
            .relative()
            .occlude()
            .children(self.suggestion_cutout())
            .overflow_hidden()
            .border_1()
            .border_color(rgb(border))
            .rounded(px(4.))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .font(self.look.font.clone())
            .text_size(px(font))
            .line_height(px(height))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .child(
                div()
                    .id(("terminal-suggestion-details-body", row))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&state.scroll)
                    .children(header)
                    .children(body),
            )
            .child(close)
            .into_any_element();
        let dragged = state.drag.filter(|drag| drag.panel).map(|drag| drag.size);
        let size = dragged.or(state.size).unwrap_or_else(|| {
            let width = layout::PANEL_WIDTH;
            let space = AvailableSpace::Definite(px(width));
            let space = gpui::size(space, AvailableSpace::MaxContent);
            let natural = element.layout_as_root(space, window, cx);
            (width, f32::from(natural.height).ceil())
        });
        let placed = layout::place_panel(view, list.frame, size, height, !list.above);
        Some((element, placed))
    }

    /// Reads the formatted text of the selected suggestion, once.
    fn read_docs(&mut self, cx: &mut Context<Self>) {
        let data = self.suggest.row().map(|item| &item.data);
        let text = data
            .filter(|data| data.markdown)
            .map(|data| &data.documentation);
        if self.suggest.view.docs.as_ref().map(|(text, _)| text) == text {
            return;
        }
        let docs = text.map(|text| {
            let state = cx.new(|cx| TextViewState::markdown(text, cx));
            (text.clone(), state)
        });
        self.suggest.view.docs = docs;
    }

    /// Builds the list and the panel at the cursor.
    fn suggestion_layers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Layer> {
        self.suggest.view.frames.set(None);
        let rows = self.suggest.list.as_ref().map(|list| list.rows.len());
        if rows.is_none() && self.suggest.message.is_none() {
            return vec![];
        }
        let (row, col) = self.buffer().screen().cursor_position();
        let cell = self.look.cell;
        let left = f32::from(self.bounds.left() + cell.width * f32::from(col));
        let top = f32::from(self.bounds.top() + cell.height * f32::from(row));
        let view = window.viewport_size();
        let view = (f32::from(view.width), f32::from(view.height));
        let (height, _) = self.suggestion_metrics();
        let status = self.suggest.rules.status && rows.is_some();
        let dragged = self.suggest.view.drag.filter(|drag| !drag.panel);
        let placed = Place {
            window: view,
            caret: (left, top, top + f32::from(cell.height)),
            rows: rows.unwrap_or(1),
            row: height,
            status,
            message: rows.is_none(),
            size: dragged.map(|drag| drag.size).or(self.suggest.kept.size),
            side: dragged.map(|drag| drag.above),
            width: None,
        }
        .place();
        let frame = placed.frame;
        let shown = (frame.h - 2. - if status { height } else { 0. }) / height;
        self.suggest.view.page.set(shown.floor().max(1.) as usize);
        let look = Look::new(cx);
        self.read_docs(cx);
        let mut layers = vec![(self.suggestion_list(frame, look, cx), frame)];
        let panel = self.details_layer(view, placed, look, window, cx);
        let bounds = |frame: Frame| {
            let at = point(px(frame.x), px(frame.y));
            Bounds::new(at, size(px(frame.w), px(frame.h)))
        };
        let frames = [
            Some(bounds(frame)),
            panel.as_ref().map(|(_, panel)| bounds(panel.frame)),
        ];
        self.suggest.view.frames.set(Some(frames));
        if rows.is_some() {
            let size = (frame.w, frame.h);
            let start = Drag {
                panel: false,
                way: (1., if placed.above { -1. } else { 1. }),
                from: (0., 0.),
                start: size,
                least: placed.least,
                most: placed.most,
                size,
                above: placed.above,
            };
            layers.extend(self.suggestion_edges(frame, start, cx));
        }
        if let Some((element, panel)) = panel {
            let frame = panel.frame;
            let size = (frame.w, frame.h);
            let start = Drag {
                panel: true,
                way: (
                    if panel.east { 1. } else { -1. },
                    if panel.top { 1. } else { -1. },
                ),
                from: (0., 0.),
                start: size,
                least: panel.least,
                most: panel.most,
                size,
                above: !panel.top,
            };
            layers.push((element, frame));
            layers.extend(self.suggestion_edges(frame, start, cx));
        }
        if let Some(drag) = self.suggest.view.drag {
            let element = div()
                .id("terminal-suggestion-drag")
                .size_full()
                .occlude()
                .cursor(cursor(drag.way))
                .child(follow_pointer(cx));
            let (w, h) = view;
            layers.push((element.into_any_element(), Frame { x: 0., y: 0., w, h }));
        }
        layers
    }

    fn suggestion_edges(&self, frame: Frame, start: Drag, cx: &mut Context<Self>) -> Vec<Layer> {
        let edge = |(way, strip): ((f32, f32), Frame)| {
            let name = format!(
                "terminal-suggestion-edge-{}-{}-{}",
                start.panel, way.0, way.1
            );
            let element = div()
                .id(SharedString::from(name))
                .size_full()
                .occlude()
                .cursor(cursor(way))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        if event.click_count == 2 {
                            this.reset_edge(start.panel, way, cx);
                            return;
                        }
                        let from = (f32::from(event.position.x), f32::from(event.position.y));
                        this.suggest.view.drag = Some(Drag { way, from, ..start });
                        cx.notify();
                    }),
                );
            (element.into_any_element(), strip)
        };
        strips(frame, start.way).into_iter().map(edge).collect()
    }

    fn normal_suggestions(&self) -> (f32, f32) {
        Place::normal(self.suggestion_metrics().0, self.suggest.rules.status)
    }

    fn finish_edge(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.suggest.view.drag.take() else {
            return;
        };
        cx.notify();
        if drag.panel {
            self.suggest.view.size = Some(drag.size);
            return;
        }
        let kept = self.suggest.kept.size;
        let normal = self.normal_suggestions();
        let size = drag.end(kept, normal, self.suggestion_metrics().0);
        if size != kept.unwrap_or(normal) {
            self.suggest.kept.size = Some(size);
            cx.emit(Wish::Suggest(Ask::Size(Some(size))));
        }
    }

    /// A double click brings the normal size of a side back.
    fn reset_edge(&mut self, panel: bool, way: (f32, f32), cx: &mut Context<Self>) {
        self.suggest.view.drag = None;
        cx.notify();
        if panel {
            self.suggest.view.size = None;
        } else if let Some((mut width, mut height)) = self.suggest.kept.size {
            let normal = self.normal_suggestions();
            if way.0 != 0. {
                width = normal.0;
            }
            if way.1 != 0. {
                height = normal.1;
            }
            let size = Some((width, height)).filter(|size| *size != normal);
            self.suggest.kept.size = size;
            cx.emit(Wish::Suggest(Ask::Size(size)));
        }
    }

    /// Drawn last, because the list can reach over the edges of the terminal.
    pub(in crate::terminal) fn suggestion_widget(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.suggest.list.is_none() && self.suggest.message.is_none() {
            return None;
        }
        let owner = cx.entity();
        let popup = canvas(
            move |_, window, cx| {
                let layers = owner.update(cx, |this, cx| this.suggestion_layers(window, cx));
                let placed = layers.into_iter().map(|(mut layer, frame)| {
                    let space = size(px(frame.w), px(frame.h)).map(AvailableSpace::Definite);
                    layer.prepaint_as_root(point(px(frame.x), px(frame.y)), space, window, cx);
                    layer
                });
                placed.collect::<Vec<_>>()
            },
            |_, layers: Vec<AnyElement>, window, cx| {
                for mut layer in layers {
                    layer.paint(window, cx);
                }
            },
        );
        Some(deferred(popup.absolute()).with_priority(POPUP_PRIORITY))
    }
}

/// Hears the pointer everywhere, because it can leave the window.
fn follow_pointer(cx: &mut Context<Terminal>) -> impl IntoElement + use<> {
    let owner = cx.entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let term = owner.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                term.update(cx, |this, cx| {
                    if !event.dragging() {
                        this.finish_edge(cx);
                    } else if let Some(drag) = &mut this.suggest.view.drag {
                        drag.follow((f32::from(event.position.x), f32::from(event.position.y)));
                        cx.notify();
                    }
                });
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    owner.update(cx, |this, cx| this.finish_edge(cx));
                }
            });
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_kind_has_a_glyph() {
        for kind in (0..17).chain([INLINE, INLINE_TOP, 200]) {
            assert!(icons::codicon(symbol(Some(kind), 0).0).is_some(), "{kind}");
        }
        for ch in "\u{ea70}\u{eae7}\u{eb32}\u{eaf8}\u{ea76}".chars() {
            assert!(icons::codicon(ch).is_some());
        }
    }

    #[test]
    fn the_buttons_say_what_the_settings_are() {
        let names = |settings: serde_json::Value| {
            let rules = Rules::read(|key| settings[key].clone());
            buttons(&rules).map(|button| button.map(|button| button.0))
        };
        let usual = names(json!({}));
        assert_eq!(usual[..2], [None, Some("showSuggestOnType")]);
        let on = json!({ "quickSuggestions": { "commands": "on", "arguments": "off" },
            "suggestOnTriggerCharacters": true, "selectionMode": "always" });
        assert_eq!(
            names(on)[..2],
            [
                Some("changeSelectionModeAlways"),
                Some("doNotShowSuggestOnType")
            ]
        );
    }
}
