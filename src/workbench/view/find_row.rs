//! The search field above a tree, and the marks in the texts of its rows.
use super::*;
use crate::workbench::{list_commands::List, tree_find};
use gpui::{HighlightStyle, StyledText};
use std::ops::Range;

/// The marked parts of a text, in bytes.
pub(super) type Runs = Vec<(Range<usize>, HighlightStyle)>;

impl Workbench {
    pub(super) fn find_row(
        &self,
        list: List,
        input: &Entity<InputState>,
        filter: bool,
        fuzzy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let button = |id: &'static str, glyph: &[u8], tip, on: bool, cx: &mut Context<Self>| {
            let name = SharedString::from(format!("{id} {list:?}"));
            let button = tool_button(name, tip, cx)
                .when(on, |s| s.toggled(cx))
                .child(icon(glyph, 16., colors.icon))
                .on_click(cx.listener(move |app, _, w, cx| app.find_in(list, id, w, cx)));
            self.in_header(button, cx)
        };
        let icons = &self.product_icons;
        row()
            .flex_shrink_0()
            .px(px(8.))
            .pb(px(3.))
            .gap(px(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(input).field(colors)),
            )
            .child(self.tool_row(format!("find-{list:?}"), "Find", cx, |cx| {
                row()
                    .gap(px(2.))
                    .child(button(
                        tree_find::MODE,
                        icons.get("list-filter", icons::list_filter()),
                        "Filter",
                        filter,
                        cx,
                    ))
                    .child(button(
                        tree_find::MATCH,
                        icons.get("search-fuzzy", icons::search_fuzzy()),
                        "Fuzzy Match",
                        fuzzy,
                        cx,
                    ))
                    .child(button(
                        tree_find::CLOSE,
                        icons.get("close", icons::CLOSE),
                        "Close",
                        false,
                        cx,
                    ))
            }))
    }

    /// The field above the files, with a word about what it found.
    pub(super) fn file_find(&self, cx: &mut Context<Self>) -> Option<Div> {
        let find = &self.explorer.find;
        if !find.open {
            return None;
        }
        let note = match &find.found {
            _ if find.searching() => None,
            Some(found) if found.more => {
                Some("There are more matches. Type more letters to narrow them down.")
            }
            Some(_) if find.note().is_some() => find.note(),
            Some(found) if found.is_empty() => Some(say("No results found.")),
            _ => None,
        };
        let (filter, fuzzy) = (self.filters_files(), self.files_fuzzy());
        let field = self.find_row(List::Files, &find.input, filter, fuzzy, cx);
        Some(with_note(field, note, cx))
    }

    /// The field above another tree while someone looks for something there.
    pub(in crate::workbench) fn search_field(
        &self,
        list: List,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let input = (self.field_of(list)).filter(|_| self.is_searching(list))?;
        let (filter, fuzzy) = self.search_modes(list);
        let note = self.finds_nothing(list).then_some(say("No results found."));
        let field = self.find_row(list, input, filter, fuzzy, cx).pt(px(3.));
        Some(with_note(field, note, cx))
    }

    /// The same above a list that is as high as its rows.
    pub(super) fn with_field(
        &self,
        list: List,
        rows: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = self.search_field(list, cx);
        col().w_full().flex_shrink_0().children(field).child(rows)
    }

    /// The marks in a text that stands in the name of a row after this many
    /// characters.
    pub(super) fn part_runs(
        &self,
        list: List,
        name: &str,
        start: usize,
        text: &str,
        cx: &gpui::App,
    ) -> Runs {
        let hits = self.query(list).and_then(|query| query.hits(name));
        let hits = hits.unwrap_or_default().into_iter();
        let hits: Vec<_> = hits.filter_map(|hit| hit.checked_sub(start)).collect();
        runs(text, &hits, mark_color(cx))
    }

    pub(super) fn found_runs(&self, list: List, name: &str, cx: &gpui::App) -> Runs {
        self.part_runs(list, name, 0, name, cx)
    }

    /// The name of a row with what the search found in it.
    pub(in crate::workbench) fn found_text(
        &self,
        list: List,
        name: &str,
        cx: &gpui::App,
    ) -> StyledText {
        let text = StyledText::new(SharedString::from(name.to_owned()));
        text.with_highlights(self.found_runs(list, name, cx))
    }

    /// The name of a file and its folder. A path is only looked at if the name
    /// does not match.
    pub(super) fn found_path(
        &self,
        list: List,
        name: &str,
        folder: &str,
        cx: &gpui::App,
    ) -> [StyledText; 2] {
        let runs = match self.query(list) {
            Some(query) if !folder.is_empty() && query.hits(name).is_none() => {
                let path = format!("{folder}/{name}");
                let start = folder.chars().count() + 1;
                [
                    self.part_runs(list, &path, start, name, cx),
                    self.part_runs(list, &path, 0, folder, cx),
                ]
            }
            _ => [self.found_runs(list, name, cx), vec![]],
        };
        let mut runs = runs.into_iter();
        [name, folder].map(|text| {
            let own = runs.next().unwrap_or_default();
            StyledText::new(SharedString::from(text.to_owned())).with_highlights(own)
        })
    }

    /// How many matches a folder holds.
    pub(super) fn found_badge(&self, folder: &Path, cx: &gpui::App) -> Option<Stateful<Div>> {
        let count = self.found_inside(folder);
        if count == 0 {
            return None;
        }
        let colors = theme::palette(cx);
        let tip = match count {
            1 => "Directory contains 1 match".to_owned(),
            count => format!("Directory contains {count} matches"),
        };
        Some(
            div()
                .id("found")
                .flex_shrink_0()
                .px(px(5.))
                .rounded_full()
                .counted(colors)
                .text_size(px(10.))
                .child(count.to_string())
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay()),
        )
    }
}

fn with_note(field: Div, note: Option<&str>, cx: &gpui::App) -> Div {
    col()
        .flex_shrink_0()
        .child(field)
        .children(note.map(|note| {
            div()
                .px(px(10.))
                .pb(px(3.))
                .text_size(px(12.))
                .text_color(rgb(theme::palette(cx).dim))
                .child(note.to_owned())
        }))
}

pub(super) fn mark_color(cx: &gpui::App) -> u32 {
    let colors = theme::palette(cx);
    theme::color(cx, "list.highlightForeground", colors.sidebar, colors.link)
}

fn runs(text: &str, hits: &[usize], color: u32) -> Runs {
    let style = HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    text.char_indices()
        .enumerate()
        .filter(|(index, _)| hits.contains(index))
        .map(|(_, (at, c))| (at..at + c.len_utf8(), style))
        .collect()
}

/// The text with the characters at these places set apart.
pub(super) fn marked(text: &str, hits: &[usize], color: u32) -> StyledText {
    StyledText::new(SharedString::from(text.to_owned())).with_highlights(runs(text, hits, color))
}
