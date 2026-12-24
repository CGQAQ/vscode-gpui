//! The search field above the files in Explorer and the Outline.
use super::*;
use crate::workbench::tree_find::{self, Place};

impl Workbench {
    pub(super) fn find_row(
        &self,
        place: Place,
        input: &Entity<InputState>,
        filter: bool,
        fuzzy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let button = |id: &'static str, glyph: &[u8], tip, on: bool, cx: &mut Context<Self>| {
            let button = tool_button((id, place as usize), tip, cx)
                .when(on, |s| s.toggled(cx))
                .child(icon(glyph, 16., colors.icon))
                .on_click(cx.listener(move |app, _, w, cx| app.find_in(place, id, w, cx)));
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
            .child(
                self.tool_row(format!("find-{}", place as usize), "Find", cx, |cx| {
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
                }),
            )
    }

    /// The field above the files, with a word about what it found.
    pub(super) fn file_find(&self, cx: &mut Context<Self>) -> Option<Div> {
        let find = &self.explorer.find;
        if !find.open {
            return None;
        }
        let note = match &find.found {
            _ if find.searching() => None,
            Some(found) if found.is_empty() => Some("No results found."),
            Some(found) if found.more => {
                Some("There are more matches. Type more letters to narrow them down.")
            }
            _ => None,
        };
        let (filter, fuzzy) = (self.filters_files(), self.files_fuzzy());
        let field = self.find_row(Place::Files, &find.input, filter, fuzzy, cx);
        Some(
            col()
                .flex_shrink_0()
                .child(field)
                .children(note.map(|note| {
                    div()
                        .px(px(10.))
                        .pb(px(3.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::palette(cx).dim))
                        .child(note)
                })),
        )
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

/// The text with the characters at these places set apart.
pub(super) fn marked(text: &str, hits: &[usize], color: u32) -> gpui::StyledText {
    let style = gpui::HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let runs: Vec<_> = text
        .char_indices()
        .enumerate()
        .filter(|(index, _)| hits.contains(index))
        .map(|(_, (at, c))| (at..at + c.len_utf8(), style))
        .collect();
    gpui::StyledText::new(SharedString::from(text.to_owned())).with_highlights(runs)
}
