//! Commands that bring back an earlier text of the field with the keyboard:
//! of a search, a filter or the debug console.
use super::*;
use finder::Finder;
use gpui::{App, Keystroke};
use page_keys::Entry;
use page_searches::Field as Kept;
use search::history::Field;

pub(super) const PREVIOUS: &str = "history.showPrevious";
pub(super) const NEXT: &str = "history.showNext";
const BACK: &str =
    "historyNavigationWidgetFocus && historyNavigationBackwardsEnabled && !suggestWidgetVisible";
const ON: &str =
    "historyNavigationWidgetFocus && historyNavigationForwardsEnabled && !suggestWidgetVisible";

pub(super) const KEYS: &[Entry] = &[
    Entry::new(PREVIOUS, "up", BACK),
    Entry::new(PREVIOUS, "alt-up", BACK),
    Entry::new(NEXT, "down", ON),
    Entry::new(NEXT, "alt-down", ON),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, PREVIOUS | NEXT)
}

enum Owner {
    Editor(Entity<Finder>, Field),
    Notebook(Field),
    Search,
    Console,
    Filter(Kept, Entity<InputState>),
}

/// The field with the keyboard.
struct Place {
    owner: Owner,
    text: SharedString,
    cursor: usize,
    is_composing: bool,
}

impl Place {
    fn new(owner: Owner, input: &Entity<InputState>, cx: &App) -> Self {
        let input = input.read(cx);
        Self {
            owner,
            text: input.value(),
            cursor: input.cursor(),
            is_composing: input.is_composing(),
        }
    }
}

/// Whether the cursor is in the first line, and whether it is in the last one.
fn ends(text: &str, cursor: usize) -> (bool, bool) {
    let cursor = cursor.min(text.len());
    let is_one = |part: Option<&str>| part.is_none_or(|part| !part.contains('\n'));
    (is_one(text.get(..cursor)), is_one(text.get(cursor..)))
}

impl Workbench {
    fn recalling(&self, w: &Window, cx: &App) -> Option<Place> {
        let has = |input: &Entity<InputState>| input.focus_handle(cx).is_focused(w);
        if let Some((finder, field)) = self.focused_finder(w, cx) {
            let input = finder.read(cx).field(field).read(cx);
            return Some(Place {
                text: input.value(),
                cursor: input.cursor(),
                is_composing: input.is_composing(),
                owner: Owner::Editor(finder, field),
            });
        }
        if let Some((field, input)) = self.book_field(w, cx) {
            return Some(Place::new(Owner::Notebook(field), &input, cx));
        }
        let search = &self.search;
        let fields = [
            &search.query,
            &search.replacement,
            &search.include,
            &search.exclude,
        ];
        if let Some(input) = fields.into_iter().find(|input| has(input)) {
            return Some(Place::new(Owner::Search, input, cx));
        }
        let input = &self.repl.input;
        if self.repl.enabled() && input.focus_handle(cx).is_focused(w) {
            let input = input.read(cx);
            return Some(Place {
                owner: Owner::Console,
                text: input.value(),
                cursor: input.cursor(),
                is_composing: input.is_composing(),
            });
        }
        let mut filters = vec![
            (Kept::Problems, &self.problem_view.query),
            (Kept::Output, &self.channels.query),
            (Kept::Comments, &self.comments.query),
            (Kept::Tests, &self.test_filter.query),
            (Kept::Console, &self.repl.filter_field),
        ];
        match self.tabs.get(self.active) {
            Some(Tab::Shortcuts(page)) => filters.push((Kept::Shortcuts, &page.query)),
            Some(Tab::Settings(page)) => filters.push((Kept::Settings, &page.filter)),
            _ => {}
        }
        let (field, input) = filters.into_iter().find(|(_, input)| has(input))?;
        Some(Place::new(Owner::Filter(field, input.clone()), input, cx))
    }

    pub(super) fn history_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let place = self.recalling(w, cx);
        let (first, last) =
            (place.as_ref()).map_or((true, true), |place| ends(&place.text, place.cursor));
        [
            ("historyNavigationWidgetFocus", place.is_some()),
            ("historyNavigationBackwardsEnabled", first),
            ("historyNavigationForwardsEnabled", last),
        ]
        .into_iter()
    }

    /// Show an earlier or a later text. Only a filter has something else for
    /// the key if there is none.
    fn recall_text(
        &mut self,
        owner: Owner,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match owner {
            Owner::Editor(finder, field) => {
                finder.update(cx, |finder, cx| finder.step_history(field, back, w, cx));
            }
            Owner::Notebook(field) => self.step_find_history(field, back, w, cx),
            Owner::Search => self.older_text(back, w, cx),
            Owner::Console => self.step_console(back, w, cx),
            Owner::Filter(Kept::Shortcuts, _) => self.past_search(back, w, cx),
            Owner::Filter(Kept::Settings, _) => self.past_setting(back, w, cx),
            Owner::Filter(field, input) => {
                if !self.page_history(field, &input, back, w, cx) {
                    return back;
                }
                input.update(cx, |_, cx| cx.emit(InputEvent::Change));
            }
        }
        cx.notify();
        true
    }

    pub(super) fn recall_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.recalling(w, cx).filter(|place| !place.is_composing) {
            self.recall_text(place.owner, id == PREVIOUS, w, cx);
        }
    }

    pub(super) fn recall_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(key.key.as_str(), "up" | "down") || w.has_pending_keystrokes() {
            return false;
        }
        let place = self.recalling(w, cx).filter(|place| !place.is_composing);
        let Some(place) = place else {
            return false;
        };
        match self.pressed_entry(KEYS, key, w, cx) {
            Some(id) => self.recall_text(place.owner, id == PREVIOUS, w, cx),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_and_the_last_line_reach_earlier_texts() {
        assert_eq!(ends("", 0), (true, true));
        assert_eq!(ends("one\ntwo", 1), (true, false));
        assert_eq!(ends("one\ntwo", 5), (false, true));
        assert_eq!(ends("one", 9), (true, true));
    }
}
