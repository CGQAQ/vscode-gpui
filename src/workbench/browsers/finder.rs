//! Find in a page. The widget is below the address bar.
use super::*;
use crate::webview::{Hits, Search};
use crate::workbench::locale::Hint;
use crate::workbench::locale::say;
use crate::workbench::{
    locale::Input,
    view::{icon, tool_button},
};
use gpui::{Div, div, px, rgb};

/// The widget of a page. It keeps its text while it is closed.
pub(super) struct Finder {
    pub query: Entity<InputState>,
    case: bool,
    visible: bool,
    hits: Hits,
    /// The search came from the widget, so it keeps the keyboard.
    holds: bool,
    _changes: gpui::Subscription,
}

fn count(hits: Hits) -> String {
    match hits {
        Hits { count: 0, .. } => say("No results").into(),
        // An old browser only goes from one match to the next.
        Hits { at: 0, .. } => String::new(),
        Hits { at, count } => format!("{at} of {count}"),
    }
}

impl Finder {
    fn new(id: String, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).hint("Find", w, cx));
        let _changes = cx.subscribe_here(&query, w, move |app, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                app.search_page(&id, Search::Text, w, cx);
            }
        });
        Self {
            query,
            case: false,
            visible: false,
            hits: Hits::default(),
            holds: false,
            _changes,
        }
    }
}

#[cfg(feature = "smoke")]
impl Finder {
    pub fn found(&self) -> (usize, usize) {
        (self.hits.at, self.hits.count)
    }
}

impl Page {
    /// The text field for the search, also while it is hidden.
    pub fn finder_field(&self) -> Option<&Entity<InputState>> {
        self.finder.as_ref().map(|finder| &finder.query)
    }

    /// The number of matches and the text, for a screen reader.
    pub(in crate::workbench) fn count(&self, cx: &App) -> Option<(String, String)> {
        let finder = self.shown_finder()?;
        let term = finder.query.read(cx).value().to_string();
        let count = count(finder.hits);
        (!term.is_empty() && !count.is_empty()).then_some((count, term))
    }

    pub(super) fn shown_finder(&self) -> Option<&Finder> {
        self.finder.as_ref().filter(|finder| finder.visible)
    }

    /// Another page has other matches.
    pub(super) fn end_find(&mut self, w: &mut Window, cx: &mut App) {
        let Some(finder) = self.finder.as_mut().filter(|finder| finder.visible) else {
            return;
        };
        finder.visible = false;
        finder.hits = Hits::default();
        let had_keyboard = finder.query.focus_handle(cx).is_focused(w);
        let _ = self.browser.end_search(true);
        self.browser.offer_find(false);
        if had_keyboard {
            let focus = self.browser.focus_handle(cx);
            w.focus(&focus, cx);
        }
    }

    pub(super) fn set_hits(&mut self, hits: Hits, w: &mut Window, cx: &mut App) -> bool {
        let Some(finder) = self.finder.as_mut().filter(|finder| finder.visible) else {
            return false;
        };
        // WebView2 takes the keyboard for each search.
        if std::mem::take(&mut finder.holds) && self.browser.focus_handle(cx).is_focused(w) {
            finder.query.update(cx, |query, cx| query.focus(w, cx));
        }
        std::mem::replace(&mut finder.hits, hits) != hits
    }
}

impl Workbench {
    /// Another document came.
    pub(super) fn search_loaded(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.browser_page(id) {
            let _ = page.browser.end_search(true);
        }
        self.search_page(id, Search::Text, w, cx);
    }

    fn search_page(&mut self, id: &str, how: Search, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let Some(finder) = page.finder.as_mut().filter(|finder| finder.visible) else {
            return;
        };
        let text = finder.query.read(cx).value();
        finder.holds = finder.query.focus_handle(cx).is_focused(w);
        let result = match text.is_empty() {
            true => {
                finder.hits = Hits::default();
                page.browser.end_search(false)
            }
            false => page.browser.search(&text, how, finder.case),
        };
        if let Err(error) = result {
            let text = format!("Could not search the page. {error}");
            self.message("error", text, cx);
        }
        cx.notify();
    }

    /// Show the widget, with the selected text of the page if it is one line.
    pub(super) fn show_page_finder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.shown_browser().map(|page| page.id.clone()) else {
            return;
        };
        let selected = self
            .shown_browser()
            .and_then(|page| page.browser.selected());
        cx.spawn_in(w, async move |this, cx| {
            let text = match selected {
                Some(selected) => selected.await.unwrap_or_default(),
                None => String::new(),
            };
            let _ = this.update_here(cx, |app, w, cx| {
                let text = text.trim();
                let text = (!text.is_empty() && !text.contains(['\r', '\n'])).then_some(text);
                app.open_page_finder(&id, text, w, cx);
            });
        })
        .detach();
    }

    fn open_page_finder(
        &mut self,
        id: &str,
        text: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = id.to_owned();
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        if page.failure.is_some() || page.is_new() {
            return;
        }
        let finder = (page.finder).get_or_insert_with(|| Finder::new(key, w, cx));
        let was_visible = std::mem::replace(&mut finder.visible, true);
        page.browser.offer_find(true);
        let query = finder.query.clone();
        let changes = text.is_some_and(|text| query.read(cx).value().as_str() != text);
        query.update(cx, |query, cx| {
            if let Some(text) = text.filter(|_| changes) {
                query.set_value(text.to_owned(), w, cx);
            }
            query.focus(w, cx);
            query.select_all(w, cx);
        });
        if changes || !was_visible {
            self.search_page(id, Search::Text, w, cx);
        }
        cx.notify();
    }

    pub(super) fn hide_page_finder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Browser(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        page.end_find(w, cx);
        let focus = page.browser.focus_handle(cx);
        w.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn step_page_finder(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let how = match back {
            true => Search::Previous,
            false => Search::Next,
        };
        if let Some(id) = self.shown_browser().map(|page| page.id.clone()) {
            self.search_page(&id, how, w, cx);
        }
    }

    /// Whether the widget is visible, and whether it has the keyboard.
    pub(in crate::workbench) fn page_finder_facts(
        &self,
        w: &Window,
        cx: &App,
    ) -> [(&'static str, bool); 2] {
        let finder = self.shown_browser().and_then(Page::shown_finder);
        let focused = finder.is_some_and(|finder| finder.query.focus_handle(cx).is_focused(w));
        [
            ("browserFindWidgetVisible", finder.is_some()),
            ("browserFindWidgetFocused", focused),
        ]
    }

    pub(super) fn finder_bar(&self, page: &Page, cx: &mut Context<Self>) -> Option<Div> {
        let finder = page.shown_finder()?;
        let colors = theme::palette(cx);
        let typed = !finder.query.read(cx).value().is_empty();
        let moves = finder.hits.count > 0;
        let buttons = [
            (
                FIND_PREVIOUS,
                "Previous Match",
                ("arrow-up", '\u{eaa1}'),
                moves,
            ),
            (FIND_NEXT, "Next Match", ("arrow-down", '\u{ea9a}'), moves),
            (FIND_CLOSE, "Close", ("close", '\u{ea76}'), true),
        ];
        let buttons = buttons.map(|(id, title, picture, enabled)| {
            self.bar_button(page, id, title, picture, enabled, cx)
        });
        let id = page.id.clone();
        let case = tool_button("browser-find-case", "Match Case", cx)
            .size(px(22.))
            .when(finder.case, |s| s.chosen(colors))
            .child(icon(
                self.product_icons
                    .get("case-sensitive", icons::drawn('\u{eab1}')),
                16.,
                colors.text,
            ))
            .on_click(cx.listener(move |app, _, w, cx| {
                if let Some(page) = app.browser_page_mut(&id)
                    && let Some(finder) = &mut page.finder
                {
                    finder.case = !finder.case;
                }
                app.search_page(&id, Search::Text, w, cx);
            }));
        let none = typed && finder.hits.count == 0;
        let tint = match none {
            true => theme::named_color(cx, "errorForeground", colors.panel).unwrap_or(colors.text),
            false => colors.dim,
        };
        Some(
            div()
                .flex()
                .items_center()
                .key_context("BrowserFind")
                .flex_shrink_0()
                .justify_end()
                .h(px(36.))
                .px(px(9.))
                .gap(px(4.))
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(
                    div().w(px(260.)).min_w_0().child(
                        Input::new(&finder.query)
                            .field(colors)
                            .h(px(26.))
                            .suffix(case),
                    ),
                )
                .child(
                    div()
                        .min_w(px(68.))
                        .text_size(px(12.))
                        .text_color(rgb(tint))
                        .child(match typed {
                            true => count(finder.hits),
                            false => String::new(),
                        }),
                )
                .children(buttons),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widget_counts_as_far_as_it_can() {
        for (at, all, text) in [(0, 0, "No results"), (2, 5, "2 of 5"), (0, 1, "")] {
            assert_eq!(count(Hits { at, count: all }), text);
        }
    }
}
