//! Find in the README and the changelog on the page of an extension.
use super::*;
use crate::workbench::finder::matches::{Matcher, Options};
use crate::workbench::locale::Hint;
use gpui::{App, Focusable, OperatingSystem, rgba};
use gpui_kit::component::{
    input::{InputEvent, InputState},
    text::RangeHighlight,
};
use std::ops::Range;

pub(in crate::workbench) const SHOW: &str = "editor.action.extensioneditor.showfind";
pub(in crate::workbench) const NEXT: &str = "editor.action.extensioneditor.findNext";
pub(in crate::workbench) const PREVIOUS: &str = "editor.action.extensioneditor.findPrevious";
/// Only a key and a button. VS Code has no command for this either.
pub(in crate::workbench) const CLOSE: &str = "extensioneditor.hideFind";

/// More matches than anybody walks through.
const MOST: usize = 20_000;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, SHOW | NEXT | PREVIOUS | CLOSE)
}

/// Keys, and where they apply. The page is an editor, the widget is over it.
pub(crate) fn keys(os: OperatingSystem) -> [(&'static str, &'static str, &'static str); 4] {
    let show = match os {
        OperatingSystem::Mac => "cmd-f",
        _ => "ctrl-f",
    };
    [
        (SHOW, show, "ExtensionEditor"),
        (NEXT, "enter", "ExtensionFind > Input"),
        (PREVIOUS, "shift-enter", "ExtensionFind > Input"),
        (CLOSE, "escape", "ExtensionFind > Input"),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    /// The match at the current one or below it, for a text that changes.
    Stay,
    Next,
    Previous,
}

/// Which match comes, after the one that begins at `from`.
fn choose(found: &[Range<usize>], from: Option<usize>, go: Go) -> Option<usize> {
    let last = found.len().checked_sub(1)?;
    let Some(from) = from else {
        return Some(if go == Go::Previous { last } else { 0 });
    };
    let next = match go {
        Go::Stay => found.iter().position(|hit| hit.start >= from),
        Go::Next => found.iter().position(|hit| hit.start > from),
        Go::Previous => {
            return Some(
                found
                    .iter()
                    .rposition(|hit| hit.start < from)
                    .unwrap_or(last),
            );
        }
    };
    Some(next.unwrap_or(0))
}

fn search(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let everything = 0..text.len();
    Matcher::new(query, Options::default(), "")
        .map(|matcher| matcher.find(text, &[everything], MOST))
        .unwrap_or_default()
}

pub(in crate::workbench) struct Find {
    pub query: Entity<InputState>,
    /// The text stays while the widget is closed.
    pub visible: bool,
    /// Whether the buttons lead anywhere.
    pub found: bool,
    marked: bool,
    /// Where the current match begins.
    from: Option<usize>,
    _changes: gpui::Subscription,
}

impl Find {
    fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).hint("Find", window, cx));
        let _changes = cx.subscribe(&query, |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Tab::Extension(page)) = app.tabs.get_mut(app.active)
            {
                page.find_match(Go::Stay, cx);
                cx.notify();
            }
        });
        Self {
            query,
            visible: false,
            found: false,
            marked: false,
            from: None,
            _changes,
        }
    }

    /// Where the current match begins.
    #[cfg(feature = "smoke")]
    pub fn current(&self) -> Option<usize> {
        self.from.filter(|_| self.marked)
    }
}

impl ExtensionPage {
    pub(in crate::workbench) fn shown_find(&self) -> Option<&Find> {
        self.find.as_ref().filter(|find| find.visible)
    }

    /// The text on the page now, if it is one to search.
    fn body(&self) -> Option<&Entity<TextViewState>> {
        let PageState::Ready {
            readme, changelog, ..
        } = &self.state
        else {
            return None;
        };
        match (self.section, changelog) {
            (Section::Details, _) => readme.as_ref(),
            (Section::Changelog, Changelog::Ready { body, .. }) => Some(body),
            _ => None,
        }
    }

    fn find_match(&mut self, go: Go, cx: &mut App) {
        let Some(body) = self.body().cloned() else {
            return;
        };
        let Some(find) = &mut self.find else {
            return;
        };
        let query = find.query.read(cx).value();
        let text = body.read(cx).rendered_text();
        let found = search(text.as_str(), &query);
        // The first key after the widget opens goes on from the last match.
        let go = if find.marked { go } else { Go::Stay };
        let current = choose(&found, find.from, go);
        find.found = current.is_some();
        find.marked = find.found;
        find.from = current.map(|ix| found[ix].start).or(find.from);
        let other = theme::ink(
            cx,
            "editor.findMatchHighlightBackground",
            0xea5c_0055,
            0xea5c_0055,
        );
        let strong = theme::ink(cx, "editor.findMatchBackground", 0x9e6a_03ff, 0xa8ac_94ff);
        let marks = found.iter().enumerate().map(|(ix, hit)| {
            let color = if current == Some(ix) { strong } else { other };
            RangeHighlight::new(hit.clone(), rgba(color))
        });
        let marks: Vec<_> = marks.collect();
        body.update(cx, |body, cx| {
            // Both only fail for ranges of another text.
            let _ = body.set_range_highlights(marks, cx);
            if let Some(ix) = current {
                let _ = body.reveal_range(found[ix].clone(), cx);
            }
        });
    }

    /// Whether there was a widget to close.
    fn hide_find(&mut self, cx: &mut App) -> bool {
        if let Some(body) = self.body().cloned() {
            body.update(cx, |body, cx| body.clear_range_highlights(cx));
        }
        self.find.as_mut().is_some_and(|find| {
            find.marked = false;
            std::mem::take(&mut find.visible)
        })
    }

    /// Another text has a search of its own.
    pub(super) fn end_find(&mut self, cx: &mut App) -> bool {
        let was_open = self.hide_find(cx);
        self.find = None;
        was_open
    }
}

impl Workbench {
    pub(in crate::workbench) fn find_in_details(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Extension(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        match id {
            SHOW if page.body().is_some() => {
                let find = page.find.get_or_insert_with(|| Find::new(window, cx));
                find.visible = true;
                find.query.update(cx, |query, cx| {
                    query.focus(window, cx);
                    query.select_all(window, cx);
                });
            }
            NEXT | PREVIOUS => {
                let Some(find) = page.shown_find() else {
                    return;
                };
                // A click on a button takes the keyboard from the field.
                let field = find.query.focus_handle(cx);
                window.focus(&field, cx);
                page.find_match(if id == NEXT { Go::Next } else { Go::Previous }, cx);
            }
            CLOSE if page.hide_find(cx) => window.focus(&self.focus, cx),
            _ => return,
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_goes_around_from_the_current_match() {
        let found = search("One two\none TWO Öne ones", "one");
        assert_eq!(found, [0..3, 8..11, 21..24]);
        let choose = |from, go| choose(&found, from, go);
        for (from, stay, next, previous) in [
            (None, 0, 0, 2),
            (Some(0), 0, 1, 2),
            (Some(8), 1, 2, 0),
            (Some(9), 2, 2, 1),
            (Some(21), 2, 0, 1),
            (Some(22), 0, 0, 2),
        ] {
            assert_eq!(choose(from, Go::Stay), Some(stay), "{from:?}");
            assert_eq!(choose(from, Go::Next), Some(next), "{from:?}");
            assert_eq!(choose(from, Go::Previous), Some(previous), "{from:?}");
        }
        assert_eq!(super::choose(&[], Some(3), Go::Next), None);
        assert!(search("text", "").is_empty());
        assert_eq!(search("a.b axb a.b", "a.b"), [0..3, 8..11]);
        assert_eq!(search("STRASSE ÄÖ äö", "äö"), [8..12, 13..17]);
    }
}
