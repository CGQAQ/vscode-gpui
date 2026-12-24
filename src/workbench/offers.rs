//! A list of texts below a field, while one of them is typed.
use super::*;
use completions::score::{Scorer, Word};
use gpui::{
    Anchor, App, Keystroke, MouseButton, Role, UniformListScrollHandle, anchored, deferred, div,
    prelude::*, px, rgb, uniform_list,
};
use std::ops::Range;
use theme::Marks as _;
use view::roles::Spoken;

const ROW: f32 = 22.;
/// How many rows are visible at once.
const ROWS: usize = 10;

pub(super) struct Offers {
    items: Vec<String>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// The bytes that a choice replaces.
    word: Range<usize>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Press {
    Moved,
    Take,
    Close,
}

impl Offers {
    /// The names that fit what is typed, the best one first. They keep their
    /// order until there is something to compare.
    pub fn new<'a>(
        names: impl Iterator<Item = &'a str>,
        typed: &str,
        word: Range<usize>,
    ) -> Option<Self> {
        let mut scorer = Scorer::new(false, true);
        let wanted = Word::new(typed);
        let mut found: Vec<_> = names
            .filter_map(|name| {
                if typed.is_empty() {
                    return Some((0, name));
                }
                let score = scorer.score(&wanted, 0, &Word::new(name))?;
                Some((score.value, name))
            })
            .collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let items: Vec<String> = found.into_iter().map(|(_, name)| name.into()).collect();
        (!items.is_empty()).then(|| Self {
            items,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            word,
        })
    }

    /// The text with a choice in it, and where the cursor goes.
    fn put(&self, row: Option<usize>, text: &str) -> Option<(String, usize)> {
        let item = self.items.get(row.unwrap_or(self.selected))?;
        let (start, end) = (text.get(..self.word.start)?, text.get(self.word.end..)?);
        Some((format!("{start}{item}{end}"), start.len() + item.len()))
    }

    /// Put a choice into its field.
    pub fn insert(
        &self,
        row: Option<usize>,
        field: &Entity<InputState>,
        w: &mut Window,
        cx: &mut App,
    ) {
        field.update(cx, |field, cx| {
            if let Some((text, cursor)) = self.put(row, &field.value()) {
                field.set_value(text, w, cx);
                field.set_selected_range(cursor..cursor, cx);
            }
        });
    }

    pub fn press(&mut self, key: &Keystroke) -> Option<Press> {
        if key.modifiers.modified() {
            return None;
        }
        let (at, last) = (self.selected, self.items.len() - 1);
        self.selected = match key.key.as_str() {
            "down" if at == last => 0,
            "down" => at + 1,
            "up" => at.checked_sub(1).unwrap_or(last),
            "pagedown" => (at + ROWS - 1).min(last),
            "pageup" => at.saturating_sub(ROWS - 1),
            "enter" | "tab" => return Some(Press::Take),
            "escape" => return Some(Press::Close),
            _ => return None,
        };
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        Some(Press::Moved)
    }

    #[cfg(feature = "smoke")]
    pub fn shown(&self) -> (&[String], usize) {
        (&self.items, self.selected)
    }

    /// `below` is the height of the field.
    pub fn view<F: Fn(usize, &mut Window, &mut App) + Clone + 'static>(
        &self,
        id: &'static str,
        below: f32,
        take: F,
        cx: &App,
    ) -> impl IntoElement + use<F> {
        let p = theme::palette(cx);
        let (items, selected) = (self.items.clone(), self.selected);
        let count = items.len();
        let list = uniform_list(id, count, move |range, _, _| {
            let rows = range.filter_map(|ix| {
                let (name, take) = (items.get(ix)?.clone(), take.clone());
                let row = div()
                    .id(ix)
                    .named(Role::ListBoxOption, name.clone())
                    .aria_selected(ix == selected)
                    .flex()
                    .items_center()
                    .h(px(ROW))
                    .px(px(8.))
                    .w_full()
                    .cursor_pointer()
                    .map(|s| match ix == selected {
                        true => s.chosen(p),
                        false => s.hover(|s| s.hovered(p)),
                    })
                    .child(div().truncate().child(name));
                Some(row.on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    // The field keeps the keyboard.
                    w.prevent_default();
                    cx.stop_propagation();
                    take(ix, w, cx);
                }))
            });
            rows.collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .size_full();
        let list = div()
            .w(px(300.))
            .h(px(count.min(ROWS) as f32 * ROW + 2.))
            .occlude()
            .bg(rgb(p.picker))
            .text_color(rgb(p.text))
            .text_size(px(13.))
            .border_1()
            .border_color(rgb(p.border))
            .raised(p)
            .child(list);
        let list = anchored()
            .anchor(Anchor::TopLeft)
            .snap_to_window_with_margin(px(4.))
            .child(list);
        div()
            .absolute()
            .top(px(below))
            .left_0()
            .child(deferred(list).with_priority(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 4] = ["editorFocus", "editorTextFocus", "inDebugMode", "isMac"];

    fn offers(typed: &str, word: Range<usize>) -> Option<Offers> {
        Offers::new(NAMES.into_iter(), typed, word)
    }

    #[test]
    fn a_choice_takes_the_place_of_the_word() {
        let offers = offers("etx", 1..4).unwrap();
        assert_eq!(offers.items, ["editorTextFocus"]);
        let (text, cursor) = offers.put(None, "!etx && b").unwrap();
        assert_eq!(text, "!editorTextFocus && b");
        assert_eq!(cursor, 16);
        assert_eq!(offers.put(Some(3), "!etx"), None);
        assert_eq!(offers.put(None, "!"), None);
        assert!(super::Offers::new(NAMES.into_iter(), "xyz", 0..3).is_none());
    }

    #[test]
    fn arrows_go_around_and_other_keys_belong_to_the_field() {
        let mut offers = offers("", 0..0).unwrap();
        let mut press = |key: &'static str| {
            let found = offers.press(&Keystroke::parse(key).unwrap());
            (found, offers.selected)
        };
        assert_eq!(press("up"), (Some(Press::Moved), 3));
        assert_eq!(press("down"), (Some(Press::Moved), 0));
        assert_eq!(press("pagedown"), (Some(Press::Moved), 3));
        assert_eq!(press("tab"), (Some(Press::Take), 3));
        assert_eq!(press("escape"), (Some(Press::Close), 3));
        assert_eq!(press("a").0, None);
        assert_eq!(press("shift-down").0, None);
    }
}
