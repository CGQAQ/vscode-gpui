//! The panel next to the list, with everything about the selected suggestion.
use super::*;
use crate::workbench::{browsers::web_link, completions::layout};
use completions::{Details, Known};
use gpui_kit::component::text::TextView;
use layout::{Panel, Placed};

/// What the panel says about one suggestion.
struct Content<'a> {
    detail: Option<String>,
    body: Option<AnyElement>,
    known: Option<&'a Known>,
}

/// Lines keep their form if one of them is indented.
fn wraps(detail: &str) -> bool {
    !detail
        .lines()
        .skip(1)
        .any(|line| line.starts_with([' ', '\t']))
}

impl Workbench {
    /// Why a suggestion is where it is in the list.
    fn explanation(item: &Item, row: &Row, typed: &str, known: Option<&Known>) -> String {
        let data = &item.data;
        let word = match &data.filter {
            Some(filter) => format!("{filter} (filterText)"),
            None => data.label.clone(),
        };
        let sort = match known.and_then(|known| known.details.sort.as_ref()) {
            Some(sort) => format!("sortText: \"{sort}\""),
            None => "label".to_owned(),
        };
        let typed = if typed.is_empty() {
            "(no prefix)"
        } else {
            typed
        };
        format!(
            "score: {}\nprefix: {typed}\nword: {word}\ndistance: {} (localityBonus-setting)\nindex: {}, based on {sort}\ncommit_chars: {}",
            row.score.value, item.distance, row.item, data.commit,
        )
    }

    fn details_content(&self, look: Look, cx: &mut Context<Self>) -> Option<Content<'_>> {
        const LONGEST: usize = 100_000;
        let menu = self.completion.menu()?;
        let usable = matches!(menu.state, State::Open | State::Frozen);
        if menu.choice || !usable || !self.completion.stored.details {
            return None;
        }
        let item = self.completion.focused()?;
        // Until the answer comes the last text stays, which flickers less.
        let known = match self.completion.details(item.data.id)? {
            Details::Known(known) => Some(&**known),
            Details::Asked => Some(self.completion.last_details()?),
            Details::Slow => None,
        };
        if self.completion.panel.explain {
            let model = self.completion.model()?;
            let row = model.rows.get(menu.selected?)?;
            let text = Self::explanation(item, row, model.word(item), known);
            let source = known.and_then(|known| known.details.source.clone());
            let source = source.unwrap_or_default();
            return Some(Content {
                detail: Some(format!("Provider: {source}")),
                body: Some(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .children(text.lines().map(|line| div().child(line.to_owned())))
                        .into_any_element(),
                ),
                known: None,
            });
        }
        let Some(known) = known else {
            return Some(Content {
                detail: Some(say("Loading...").to_owned()),
                body: None,
                known: None,
            });
        };
        let mut detail = known.details.detail.clone().filter(|text| !text.is_empty());
        if let Some(text) = &mut detail
            && let Some((at, _)) = text.char_indices().nth(LONGEST)
        {
            text.truncate(at);
            text.push('…');
        }
        if known.text.is_none() && !self.can_expand(item) {
            return None;
        }
        let link = theme::named_color(cx, "textLink.foreground", look.back);
        let link = link.unwrap_or(theme::palette(cx).link);
        let owner = cx.weak_entity();
        let body = known.text.as_ref().map(|text| {
            // The text comes from an extension. It cannot run commands or
            // load anything, and only a click opens a page in the browser.
            div()
                .w_full()
                .child(
                    TextView::new(text)
                        .selectable(true)
                        .text_color(rgb(look.text))
                        .image_source(|_| {
                            gpui::ImageSource::from(|_: &mut Window, _: &mut App| {
                                let text = "Images are not loaded here".into();
                                Some(Err(gpui::ImageCacheError::Asset(text)))
                            })
                        })
                        .link(move |link_, _| {
                            web_link(&link_.url).map(|url| link_.clone().url(url))
                        })
                        .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
                        .on_link_click(move |url, _, w, cx| {
                            if let Some(url) = web_link(url) {
                                let _ = owner.update(cx, |app, cx| {
                                    app.open_page(&url, sites::From::Elsewhere, false, w, cx)
                                });
                            }
                        }),
                )
                .text_color(rgb(link))
                .into_any_element()
        });
        Some(Content {
            detail,
            body,
            known: Some(known),
        })
    }

    pub(super) fn details_layer(
        &self,
        view: (f32, f32),
        list: Placed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Panel)> {
        let look = Look::new(cx);
        let Content {
            detail,
            body,
            known,
        } = self.details_content(look, cx)?;
        let metrics = self.suggestion_metrics();
        let state = &self.completion.panel;
        let border = match state.focused {
            true => theme::named_color(cx, "focusBorder", look.back).unwrap_or(look.border),
            false => look.border,
        };
        let both = detail.is_some() && body.is_some();
        let alone = detail.is_none();
        let id = known.map_or(0, |known| known.details.id as usize);
        let close = row()
            .id("suggestion-details-close")
            .named(Role::Button, "Close")
            .absolute()
            .top(px(6.))
            .right(px(2.))
            .size(px(metrics.height))
            .justify_center()
            .cursor_pointer()
            .tooltip(|w, cx| Tooltip::new("Close").build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(icon(icons::CLOSE, 14., look.text))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    this.toggle_details(cx);
                }),
            );
        let header = detail.map(|text| {
            let wraps = wraps(&text);
            div()
                .w_full()
                .pl(px(5.))
                .pt(px(4.))
                .pb(px(if both { 12. } else { 4. }))
                .pr(px(24.))
                .opacity(0.7)
                .font_family(cx.theme().mono_font_family.clone())
                .when(!wraps, |s| s.overflow_hidden().whitespace_nowrap())
                .children(text.lines().map(|line| {
                    // An empty line still has its height.
                    let line = if line.is_empty() { " " } else { line };
                    div().w_full().child(line.to_owned())
                }))
        });
        let mut element = col()
            .id("suggestion-details")
            .size_full()
            .relative()
            .occlude()
            .children(webview_cutout(cx))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(border))
            .rounded(px(4.))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .text_size(px(metrics.font))
            .line_height(px(metrics.height))
            .raised(theme::palette(cx))
            // The editor keeps the focus, so that typing goes on.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .child(
                div()
                    .id(("suggestion-details-body", id))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&state.scroll)
                    .children(header)
                    .children(body.map(|body| {
                        div()
                            .w_full()
                            .min_h(px(16. + 8.))
                            .px(px(5.))
                            .py(px(4.))
                            .when(alone, |s| s.pr(px(24.)))
                            .child(body)
                    })),
            )
            .child(close)
            .into_any_element();
        let dragged = self.completion.drag.filter(|drag| drag.panel);
        let size = dragged.map(|drag| drag.size).or(state.size);
        let size = size.unwrap_or_else(|| {
            let width = layout::PANEL_WIDTH;
            let space = gpui::size(
                AvailableSpace::Definite(px(width)),
                AvailableSpace::MaxContent,
            );
            let natural = element.layout_as_root(space, window, cx);
            (width, f32::from(natural.height).ceil())
        });
        let placed = layout::place_panel(view, list.frame, size, metrics.height, !list.above);
        Some((element, placed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_indented_signature_keeps_its_lines() {
        assert!(wraps("fn name(a: u8) -> u8"));
        assert!(wraps("one\ntwo"));
        assert!(!wraps("struct A {\n    b: u8,\n}"));
    }
}
