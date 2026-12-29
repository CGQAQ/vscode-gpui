//! Draws the visible hover over or under its line.
use super::*;
use file_icons::ProductIcons;
use gpui::{
    AnyElement, App, AvailableSpace, StyleRefinement, WeakEntity, canvas, deferred, point, rems,
    size,
};
use gpui_kit::{
    base::POPUP_PRIORITY,
    component::{
        input::RopeExt,
        scroll::ScrollableElement,
        text::{TextView, TextViewState, TextViewStyle},
    },
};
use host::{Hover, HoverText, Problem};
use hovers::{Card, Fixes, Says, art, rules};
use std::sync::Arc;

const ERROR: char = '\u{ea87}';
const WARNING: char = '\u{ea6c}';
const INFO: char = '\u{ea74}';
const MORE: char = '\u{ec7b}';
const LESS: char = '\u{ec7c}';

/// The colors of a hover, all of which a theme can choose.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Look {
    pub back: u32,
    pub border: u32,
    pub text: u32,
    status: u32,
    pub link: u32,
    pub code: u32,
}

impl Look {
    pub fn new(cx: &App) -> Self {
        let colors = theme::palette(cx);
        let named =
            |key: &str, back: u32, other: u32| theme::named_color(cx, key, back).unwrap_or(other);
        let back = named("editorHoverWidget.background", colors.picker, colors.picker);
        Self {
            back,
            border: named("editorHoverWidget.border", back, colors.input_border),
            text: named("editorHoverWidget.foreground", back, colors.text),
            status: named("editorHoverWidget.statusBarBackground", back, back),
            link: theme::named_color(cx, "editorHoverWidget.linkForeground", back)
                .unwrap_or_else(|| named("textLink.foreground", back, colors.link)),
            code: named("textCodeBlock.background", back, back),
        }
    }
}

fn style(font: f32) -> TextViewStyle {
    TextViewStyle::default()
        .paragraph_gap(rems(0.5))
        .heading_font_size(move |level, _| match level {
            1..=3 => px(font * 1.2),
            _ => px(font),
        })
        .code_block(
            StyleRefinement::default()
                .bg(gpui::transparent_black())
                .p_0()
                .border_0()
                .rounded_none()
                .text_size(px(font)),
        )
}

/// The icons of a text, in the color of the words around them.
pub(super) type Icons = BTreeMap<String, Arc<gpui::Image>>;

pub(super) fn icons_in(said: &HoverText, themed: &ProductIcons, look: Look, font: f32) -> Icons {
    let icons = art::icons(&said.value).filter_map(|icon| {
        let svg = themed.glyph(Some(icon.id), Some(icon.glyph))?;
        let color = if icon.in_link { look.link } else { look.text };
        Some((icon.address.to_owned(), art::inked(&svg, color, font)?))
    });
    icons.collect()
}

/// A text of an extension whose links, icons and pictures work.
pub(super) fn rich_text(
    state: &Entity<TextViewState>,
    said: &HoverText,
    icons: Icons,
    look: Look,
    font: f32,
    owner: WeakEntity<Workbench>,
) -> Div {
    let (commands, allowed) = (said.commands.clone(), said.commands.clone());
    let (base, start) = (said.base.clone(), said.base.clone());
    div().w_full().child(
        TextView::new(state)
            .style(style(font))
            .selectable(true)
            .inline_code_style(StyleRefinement::default().bg(rgb(look.code)))
            .text_color(rgb(look.text))
            .code_block_actions(|_, _, _| gpui::Empty)
            .image_source(move |url| match icons.get(url.as_ref()) {
                Some(icon) => icon.clone().into(),
                None => art::picture(&art::address(url, start.as_deref())),
            })
            .link(move |link, _| {
                let url = art::address(&link.url, base.as_deref());
                let works = rules::command(&url, &commands).is_some()
                    || rules::page(&url).is_some()
                    || document_links::local_target(&url).is_some();
                works.then(|| link.clone().url(url))
            })
            .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
            .on_link_click(move |url, _, w, cx| {
                let (url, allowed) = (url.to_string(), allowed.clone());
                let owner = owner.clone();
                w.defer(cx, move |w, cx| {
                    let _ = owner.update(cx, |app, cx| app.follow_hover(&url, &allowed, w, cx));
                });
            }),
    )
}

impl Workbench {
    fn hover_problem(
        &self,
        index: usize,
        problem: &Problem,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let (glyph, key, dark, light) = match problem.severity.as_str() {
            "error" => (ERROR, "problemsErrorIcon.foreground", 0xf14c4c, 0xe51400),
            "warn" => (
                WARNING,
                "problemsWarningIcon.foreground",
                0xcca700,
                0xbf8803,
            ),
            _ => (INFO, "problemsInfoIcon.foreground", 0x3794ff, 0x1a85ff),
        };
        let color = theme::tint(cx, key, dark, light);
        let source = problem.source.as_deref().filter(|text| !text.is_empty());
        let code = problem.code.as_ref().filter(|code| !code.value.is_empty());
        let page = code.and_then(|code| code.target.as_deref());
        let code = code.map(|code| code.value.as_str());
        let note = match (source, code) {
            (Some(source), Some(code)) => Some(format!("{source}({code})")),
            (Some(source), None) => Some(source.to_owned()),
            (None, Some(code)) => Some(format!("({code})")),
            (None, None) => None,
        };
        let note = note.map(|note| {
            let link = page.and_then(rules::page);
            div()
                .id(("hover-code", index))
                .pl(px(6.))
                .opacity(0.6)
                .when_some(link, |s, link| {
                    s.cursor_pointer()
                        .text_color(rgb(look.link))
                        .link(note.clone(), cx)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.open_page(&link, sites::From::Elsewhere, false, w, cx);
                        }))
                })
                .child(note)
        });
        let related = problem.related.iter().enumerate().map(|(place, related)| {
            let (line, character) = (related.line, related.character);
            let file = related.path.file_name().unwrap_or_default();
            let file = file.to_string_lossy();
            let name = format!("{file}({}, {}): ", line + 1, character + 1);
            let path = related.local.then(|| related.path.clone());
            row()
                .mt(px(8.))
                .flex_wrap()
                .child(
                    div()
                        .id(("hover-related", index * 1000 + place))
                        .text_color(rgb(look.link))
                        .when_some(path, |s, path| {
                            s.cursor_pointer()
                                .link(name.clone(), cx)
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    app.show_related(path.clone(), Pos { line, character }, w, cx);
                                }))
                        })
                        .child(name),
                )
                .child(related.message.clone())
        });
        let mut lines = problem.message.lines();
        let last = lines.next_back().unwrap_or_default().to_owned();
        row()
            .items_start()
            .px(px(8.))
            .py(px(4.))
            .gap(px(6.))
            .children(icons::codicon(glyph).map(|svg| {
                let height = self.hover_line();
                row()
                    .h(px(height))
                    .flex_shrink_0()
                    .child(icon(&svg, 16., color))
            }))
            .child(
                col()
                    .min_w_0()
                    .children(lines.map(|line| {
                        // An empty line still has its height.
                        div().child(if line.is_empty() { " " } else { line }.to_owned())
                    }))
                    .child(
                        row()
                            .flex_wrap()
                            .items_start()
                            .child(div().min_w_0().child(last))
                            .children(note),
                    )
                    .children(related),
            )
    }

    fn hover_line(&self) -> f32 {
        let editor = self.hovers.card.as_ref().map(|card| &card.editor);
        editor.map_or(18., |editor| self.hover_metrics(editor).height)
    }

    fn hover_metrics(&self, editor: &Entity<EditorState>) -> typography::Metrics {
        let shown = (self.tabs.iter()).position(|tab| tab.editor() == Some(editor));
        let doc = match shown {
            Some(ix) => self.text_of(ix),
            None => self.text_in(editor.entity_id()),
        };
        if let Some(text) = self.elsewhere(editor).filter(|_| doc.is_none()) {
            return self.metrics(text.path.as_deref(), text.language);
        }
        let language = doc.map_or("plaintext", Document::language);
        self.metrics(doc.and_then(|doc| doc.place()), language)
    }

    /// The actions below the problems.
    fn hover_status(
        &self,
        card: &Card,
        look: Look,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let problem = card.problem()?;
        let quiet = problem.severity == "hint";
        let action = |id: &'static str, title: String| {
            div()
                .id(id)
                .px(px(8.))
                .cursor_pointer()
                .text_color(rgb(look.link))
                .link(title.clone(), cx)
                .child(title)
        };
        let title = |title: &str, id, key| {
            let key = self.list_key(id, [key].into_iter(), w, cx);
            key.map_or(title.to_owned(), |key| format!("{title} ({key})"))
        };
        let view = (!quiet).then(|| {
            action("hover-view", say("View Problem").to_owned())
                .on_click(cx.listener(|app, _, w, cx| app.view_hovered(w, cx)))
                .into_any_element()
        });
        let note = |text: &'static str| Some(div().px(px(8.)).child(text).into_any_element());
        let fix = match card.fixes {
            _ if !self.hover_writable(&card.editor, cx) => None,
            Fixes::Asked => note(" "),
            Fixes::Slow => note(say("Checking for quick fixes...")),
            Fixes::None => note(say("No quick fixes available")),
            Fixes::Some => {
                let title = title("Quick Fix...", "codeAction", code_actions::FIX_KEY);
                let action = action("hover-fix", title)
                    .on_click(cx.listener(|app, _, w, cx| app.fix_hovered(w, cx)));
                Some(action.into_any_element())
            }
        };
        if view.is_none() && fix.is_none() {
            return None;
        }
        Some(
            row()
                .flex_shrink_0()
                .h(px(22.))
                .gap(px(8.))
                .border_t_1()
                .border_color(rgb(look.border))
                .bg(rgb(look.status))
                .text_size(px(12.))
                .line_height(px(22.))
                .children(view)
                .children(fix),
        )
    }

    /// `high` is the room for a list in it.
    fn hover_card(&self, high: f32, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.hovers.card.as_ref()?;
        let look = Look::new(cx);
        let metrics = self.hover_metrics(&card.editor);
        let focused = self.hovers.has_keyboard(w, cx);
        let border = match focused {
            true => theme::named_color(cx, "focusBorder", look.back).unwrap_or(look.border),
            false => look.border,
        };
        let letters = self.letters(None, "plaintext", cx);
        let mut status = self.hover_status(card, look, w, cx);
        let last = card
            .parts
            .iter()
            .rposition(|part| matches!(part.says, Says::Problem(_)));
        let mut rows: Vec<AnyElement> = vec![];
        for (index, part) in card.parts.iter().enumerate() {
            let line = |s: Div| {
                s.w_full()
                    .when(index > 0, |s| s.border_t_1().border_color(rgb(look.border)))
            };
            rows.push(match &part.says {
                Says::Problem(problem) => line(self.hover_problem(index, problem, look, cx))
                    .font(letters.font.clone())
                    .into_any_element(),
                Says::Color(picker) => {
                    line(self.color_picker(picker, None, look, cx)).into_any_element()
                }
                Says::Loading => {
                    line(div().px(px(8.)).py(px(4.)).child(say("Loading..."))).into_any_element()
                }
                Says::Texts {
                    hover:
                        Hover {
                            value: Some(item), ..
                        },
                    texts,
                } => {
                    let sizes = (metrics.font, high);
                    let value = self.hover_value(item, &texts[0], look, sizes, cx);
                    line(value).into_any_element()
                }
                Says::Texts { hover, texts } => {
                    let texts = texts.iter().map(|(state, said)| {
                        let icons = icons_in(said, &self.product_icons, look, metrics.font);
                        div().px(px(8.)).py(px(4.)).child(rich_text(
                            state,
                            said,
                            icons,
                            look,
                            metrics.font,
                            cx.weak_entity(),
                        ))
                    });
                    let texts = col().flex_1().min_w_0().children(texts.collect::<Vec<_>>());
                    let more = hover.key.filter(|_| hover.more || hover.less).map(|key| {
                        let button =
                            |glyph, title: &'static str, on: bool, more: bool| {
                                div()
                                    .id((title, index))
                                    .named(Role::Button, title)
                                    .size(px(16.))
                                    .when(!on, |s| s.opacity(0.4))
                                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                                    .tooltip_show_delay(tip_delay::delay())
                                    .children(
                                        icons::codicon(glyph).map(|svg| icon(&svg, 16., look.text)),
                                    )
                                    .when(on, |s| {
                                        s.cursor_pointer().on_click(cx.listener(
                                            move |app, _, _, _| app.adjust_hover(key, more),
                                        ))
                                    })
                            };
                        col()
                            .flex_shrink_0()
                            .px(px(4.))
                            .py(px(4.))
                            .gap(px(2.))
                            .border_r_1()
                            .border_color(rgb(look.border))
                            .child(button(MORE, "Increase Hover Verbosity", hover.more, true))
                            .child(button(LESS, "Decrease Hover Verbosity", hover.less, false))
                    });
                    line(row().items_stretch().children(more).child(texts)).into_any_element()
                }
            });
            if Some(index) == last {
                rows.extend(status.take().map(IntoElement::into_any_element));
            }
        }
        let element = col()
            .id("editor-hover")
            .named(Role::Group, "Hover")
            .relative()
            .size_full()
            .min_w(px(card.narrowest()))
            .occlude()
            .children(webview_cutout(cx))
            .track_focus(&self.hovers.focus)
            .overflow_hidden()
            .border_1()
            .border_color(rgb(border))
            .rounded(px(4.))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .text_size(px(metrics.font))
            .line_height(px(metrics.height))
            .raised(theme::palette(cx))
            .child(
                col()
                    .id(("editor-hover-body", card.editor.entity_id()))
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&card.scroll)
                    .children(rows),
            )
            .vertical_scrollbar(&card.scroll);
        Some(element.into_any_element())
    }

    /// The text of a hover in the window: the start of its line, of its anchor
    /// and of what it is about, and the edges of the editor.
    fn hover_place(&self, w: &Window, cx: &App) -> Option<(rules::Place, (f32, f32))> {
        let card = self.hovers.card.as_ref()?;
        let editor = card.editor.read(cx);
        let text = editor.text();
        let surface = self.surface_of(&card.editor);
        let (area, height) = match &surface {
            Some(surface) => (surface.area(), surface.line_height()),
            None => (editor.input_bounds(), editor.line_height()?),
        };
        let at = |offset: usize| match &surface {
            Some(surface) => surface.place(text, offset),
            None => Some(editor.range_to_bounds(&(offset..offset))?.origin),
        };
        let row = text.offset_to_point(card.anchor.start).row;
        let anchor = at(card.anchor.start)?;
        let middle = anchor.y + height / 2.;
        if middle < area.top() || middle > area.bottom() {
            return None;
        }
        // The start can be on another row of a wrapped line.
        let first = at(card.first(text.line_start_offset(row)))
            .filter(|first| first.y == anchor.y)
            .map_or(anchor.x, |first| first.x);
        let path = self.hover_options(&card.editor)?;
        let window = w.viewport_size();
        let font = self.hover_metrics(&card.editor).font;
        let place = rules::Place {
            window: (window.width.into(), window.height.into()),
            line: (anchor.y.into(), (anchor.y + height).into()),
            anchor: anchor.x.into(),
            first: first.into(),
            letter: font,
            above: path.above,
        };
        let space = (area.size.width.into(), area.size.height.into());
        Some((place, space))
    }

    /// The visible hover. It is placed after the editor, whose geometry it uses.
    pub(super) fn hover_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.hovers.card.as_ref()?;
        let owner = cx.entity();
        Some(
            deferred(
                canvas(
                    move |_, w, cx| {
                        let place = owner.read(cx).hover_place(w, cx);
                        let Some((place, space)) = place else {
                            let owner = owner.downgrade();
                            w.defer(cx, move |_, cx| {
                                let _ = owner.update(cx, |app, cx| app.hide_hover(cx));
                            });
                            return None;
                        };
                        let card = owner.read(cx).hovers.card.as_ref()?;
                        let (narrow, has_list) = (card.narrowest(), card.has_list());
                        let list = rules::list_height(space.1);
                        let mut card = owner.update(cx, |app, cx| app.hover_card(list, w, cx))?;
                        let (wide, mut high) = rules::largest(space, place.window);
                        if has_list {
                            high = debug::hover::highest(space.1);
                        }
                        let natural = card.layout_as_root(
                            size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                            w,
                            cx,
                        );
                        let width =
                            (f32::from(natural.width).ceil() + 1.).clamp(narrow.min(wide), wide);
                        let natural = card.layout_as_root(
                            size(
                                AvailableSpace::Definite(px(width)),
                                AvailableSpace::MaxContent,
                            ),
                            w,
                            cx,
                        );
                        let height = f32::from(natural.height).ceil().min(high);
                        let (frame, _) = place.of((width, height));
                        card.prepaint_as_root(
                            point(px(frame.x), px(frame.y)),
                            size(px(frame.w), px(frame.h)).map(AvailableSpace::Definite),
                            w,
                            cx,
                        );
                        let app = owner.read(cx);
                        app.hovers.card.as_ref()?.frame.set(Some(frame));
                        Some(card)
                    },
                    |_, card: Option<AnyElement>, w, cx| {
                        if let Some(mut card) = card {
                            card.paint(w, cx);
                        }
                    },
                )
                .absolute(),
            )
            .with_priority(POPUP_PRIORITY),
        )
    }
}

/// Follows the mouse for the hovers of an editor. Place this before the
/// editor, whose own listeners run first then.
pub(in crate::workbench) fn listen(
    editor: &Entity<EditorState>,
    owner: gpui::WeakEntity<Workbench>,
) -> impl IntoElement + use<> {
    let editor = editor.clone();
    canvas(
        |bounds, w, _| w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |_, hitbox, w, _| {
            w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                if !phase.bubble() {
                    return;
                }
                let over = hitbox.is_hovered(w);
                // The hover of the workbench shows the problems.
                if over && editor.read(cx).diagnostic_popover().is_some() {
                    editor.update(cx, |state, cx| state.clear_diagnostic_popover(cx));
                }
                let _ = owner.update(cx, |app, cx| app.hover_mouse(&editor, over, event, w, cx));
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_glyph() {
        for glyph in [ERROR, WARNING, INFO, MORE, LESS] {
            assert!(icons::codicon(glyph).is_some(), "{glyph:?}");
        }
    }
}
