//! The filters that the search field offers after "@".
use super::query::{CATEGORIES, Sort};
use super::*;
use crate::{
    installed::features::TABLES,
    workbench::completions::score::{Scorer, Word},
};
use gpui::{ScrollStrategy, UniformListScrollHandle};
use std::ops::Range;

/// How many rows are visible at once.
pub(in crate::workbench) const ROWS: usize = 10;

const PLAIN: [&str; 13] = [
    "builtin",
    "deprecated",
    "disabled",
    "enabled",
    "installed",
    "outdated",
    "popular",
    "recentlyPublished",
    "recentlyUpdated",
    "recommended",
    "restartRequired",
    "updates",
    "workspaceUnsupported",
];

pub(in crate::workbench) struct Suggest {
    pub items: Vec<String>,
    pub selected: usize,
    pub scroll: UniformListScrollHandle,
    /// The bytes that a choice replaces.
    word: Range<usize>,
}

/// Every filter that still makes sense, in the order of an empty search.
fn all(text: &str) -> Vec<String> {
    let has = |part: &str| text.contains(part);
    let mut found = PLAIN
        .iter()
        .map(|name| format!("@{name} "))
        .filter(|name| !has(name.trim_end()))
        .collect::<Vec<_>>();
    found.extend(["@ext:", "@id:", "@tag:"].map(String::from));
    if !has("@sort:") {
        let mut orders = Sort::ALL.map(|(_, name)| format!("@sort:{name} "));
        orders.sort();
        found.extend(orders);
    }
    if !has("@category:") {
        let mut names = CATEGORIES.map(|name| format!("@category:\"{}\" ", name.to_lowercase()));
        names.sort();
        found.extend(names);
    }
    if !has("@contribute:") {
        let mut names = TABLES.map(|(id, _)| format!("@contribute:{id} "));
        names.sort_by_key(|name| name.to_lowercase());
        found.extend(names);
    }
    found
}

/// The word before the cursor and the filters that fit it. Without "@" there
/// are only suggestions when the user asked for them.
fn suggestions(text: &str, cursor: usize, asked: bool) -> Option<(Range<usize>, Vec<String>)> {
    let before = text.get(..cursor)?;
    let start = before.rfind(' ').map_or(0, |at| at + 1);
    let word = &before[start..];
    if !(word.starts_with('@') || word.is_empty() && asked) {
        return None;
    }
    let mut scorer = Scorer::new(false, true);
    let typed = Word::new(word);
    let mut found = all(text)
        .into_iter()
        .filter_map(|name| {
            if word.is_empty() {
                return Some((0, name));
            }
            let score = scorer.score(&typed, 0, &Word::new(name.trim_end()))?;
            Some((score.value, name))
        })
        .collect::<Vec<_>>();
    // Filters with the same score keep their order.
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let found = found.into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    (!found.is_empty()).then_some((start..cursor, found))
}

impl Workbench {
    pub(in crate::workbench) fn suggest_filters(&mut self, asked: bool, cx: &mut Context<Self>) {
        let input = self.gallery.query.read(cx);
        let found = suggestions(&input.value(), input.cursor(), asked);
        self.gallery.suggest = found.map(|(word, items)| Suggest {
            items,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            word,
        });
        cx.notify();
    }

    /// Take a row, or the selected one.
    pub(in crate::workbench) fn accept_filter(
        &mut self,
        row: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(suggest) = self.gallery.suggest.take() else {
            return;
        };
        let Some(item) = suggest.items.get(row.unwrap_or(suggest.selected)) else {
            return;
        };
        let text = self.gallery.query.read(cx).value();
        let Some(rest) = text.get(suggest.word.end..) else {
            return;
        };
        let start = &text[..suggest.word.start];
        let cursor = start.len() + item.len();
        let text = format!("{start}{item}{}", rest.trim_start_matches(' '));
        self.set_extension_query(text, window, cx);
        self.gallery
            .query
            .update(cx, |input, cx| input.set_selected_range(cursor..cursor, cx));
    }

    /// Tab would move the focus before the view sees the key.
    pub(in crate::workbench) fn filter_tab(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let taken = key.key == "tab"
            && !key.modifiers.modified()
            && self.gallery.suggest.is_some()
            && self.gallery.query.focus_handle(cx).is_focused(window);
        if taken {
            self.accept_filter(None, window, cx);
        }
        taken
    }

    /// Keys that move in the list while the search field has the focus.
    pub(in crate::workbench) fn filter_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.modifiers.modified()
            || !self.gallery.query.focus_handle(cx).is_focused(window)
        {
            return false;
        }
        let Some(suggest) = &mut self.gallery.suggest else {
            return false;
        };
        let last = suggest.items.len() - 1;
        let at = suggest.selected;
        suggest.selected = match event.keystroke.key.as_str() {
            "down" if at == last => 0,
            "down" => at + 1,
            "up" => at.checked_sub(1).unwrap_or(last),
            "pagedown" => (at + ROWS - 1).min(last),
            "pageup" => at.saturating_sub(ROWS - 1),
            "escape" => {
                self.gallery.suggest = None;
                cx.notify();
                return true;
            }
            _ => return false,
        };
        let row = suggest.selected;
        suggest.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, asked: bool) -> Vec<String> {
        suggestions(text, text.len(), asked).map_or(vec![], |(_, found)| found)
    }

    #[test]
    fn an_at_sign_offers_filters_then_values_orders_and_categories() {
        let found = names("@", false);
        assert_eq!(found[0], "@builtin ");
        assert_eq!(found[13..16], ["@ext:", "@id:", "@tag:"]);
        assert_eq!(found[16], "@sort:installs ");
        assert_eq!(found[21], "@category:\"ai\" ");
        assert_eq!(found[41], "@contribute:activationEvents ");
        assert_eq!(found.len(), 13 + 3 + 5 + 20 + TABLES.len());
        assert_eq!(names("", true), found);
        assert!(names("", false).is_empty() && names("rust", true).is_empty());
        assert!(names("a@b", false).is_empty());
    }

    #[test]
    fn letters_narrow_the_list_and_used_filters_disappear() {
        assert_eq!(names("@inst", false)[0], "@installed ");
        assert_eq!(names("clang @DIS", false)[0], "@disabled ");
        assert_eq!(names("@contcol", false)[0], "@contribute:colors ");
        let found = names("@contribute:colors @", false);
        assert!(!found.iter().any(|name| name.contains("contribute")));
        assert!(names("@zzz", false).is_empty());
        let found = names("@installed @sort:name @", false);
        assert!(
            !found
                .iter()
                .any(|n| n.contains("sort:") || n == "@installed ")
        );
        assert!(found.iter().any(|n| n == "@category:\"scm providers\" "));
        // The finished filter has nothing left to offer.
        assert!(!names("@installed", false).contains(&"@installed ".to_owned()));
    }

    #[test]
    fn only_the_word_at_the_cursor_is_replaced() {
        let (word, found) = suggestions("foo @en bar", 7, false).unwrap();
        assert_eq!((word, found[0].as_str()), (4..7, "@enabled "));
        assert!(suggestions("foo @en bar", 11, false).is_none());
    }
}
