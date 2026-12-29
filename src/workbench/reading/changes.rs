//! Texts that change while the keyboard stays where it is: how many matches a
//! search has, whether there are suggestions, and what goes into a call.
use super::*;
use crate::workbench::locale::say;
use crate::workbench::{
    completions::State as Suggestions, finder::matches, list_commands::List, view::hints,
};

/// What was said last.
#[derive(Default)]
pub(super) struct Told {
    /// The text of a search, and what it found.
    found: Option<(String, String)>,
    /// The list, and why it has no rows.
    suggestions: Option<(u64, &'static str)>,
    parameter: Option<String>,
    /// The editor with several cursors.
    cursors: Option<EntityId>,
}

/// "2 of 7 found for 'word'"
fn found(count: &str, term: &str) -> String {
    match term {
        "" => format!("{count} found"),
        _ => format!("{count} found for '{term}'"),
    }
}

/// The number of matches in a tree.
fn results(count: usize, more: bool) -> String {
    match (count, more) {
        (0, _) => say("No results").into(),
        (1, false) => "1 result".into(),
        (_, more) => format!("{count}{} results", if more { "+" } else { "" }),
    }
}

/// Says a text if it is another one than before. One that is gone can come
/// again.
fn news<T: PartialEq + Clone>(last: &mut Option<T>, now: Option<T>) -> Option<T> {
    if *last == now {
        return None;
    }
    last.clone_from(&now);
    now
}

impl Workbench {
    pub(super) fn say_changes(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.reader_optimized() {
            self.reading.told = Told::default();
            return;
        }
        let found = self.search_count(w, cx);
        let suggestions = self.completion.menu().and_then(|menu| match menu.state {
            Suggestions::Loading => Some((menu.number, say("Loading..."))),
            Suggestions::Empty => Some((menu.number, "No suggestions.")),
            _ => None,
        });
        let parameter = (self.signatures.visible.as_ref()).and_then(hints::spoken);
        let told = &mut self.reading.told;
        let texts = [
            news(&mut told.found, found).map(|(_, words)| words),
            news(&mut told.suggestions, suggestions).map(|(_, words)| words.to_owned()),
            news(&mut told.parameter, parameter),
        ];
        for text in texts.into_iter().flatten() {
            self.speak(&text, cx);
        }
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let many = editor.is_some_and(|editor| editor.read(cx).selections().len() > 1);
        let editor = editor.map(Entity::entity_id);
        let last = std::mem::replace(&mut self.reading.told.cursors, editor.filter(|_| many));
        if last.is_some() && last == editor && !many {
            self.speak("Removed secondary cursors", cx);
        }
    }

    /// What the search says that is on the screen and belongs to what has the
    /// keyboard.
    fn search_count(&self, w: &Window, cx: &App) -> Option<(String, String)> {
        if let Some(term) = self.focused_terminal(w, cx) {
            let (count, term) = term.read(cx).found(cx)?;
            let words = found(&count, &term);
            return Some((term, words));
        }
        if self.repl.is_finding && self.repl.find_field.focus_handle(cx).is_focused(w) {
            let term = self.repl.find_field.read(cx).value().to_string();
            let (at, count) = self.repl.found()?;
            let count = matches::label(at.map_or(0, |at| at + 1), count);
            let words = found(&count, &term);
            return Some((term, words));
        }
        if self.filters_problems(w, cx) {
            let term = self.problem_view.query.read(cx).value().trim().to_owned();
            let words = results(self.problem_view.count(), false);
            return (!term.is_empty()).then_some((term, words));
        }
        if let Some(found) = self.tree_count(w, cx) {
            return Some(found);
        }
        match self.tabs.get(self.active)? {
            Tab::Notebook(book) => {
                let (count, term) = book.count()?;
                Some((term.to_owned(), found(&count, term)))
            }
            Tab::Browser(page) => {
                let (count, term) = page.count(cx)?;
                let words = found(&count, &term);
                Some((term, words))
            }
            Tab::Extension(page) => {
                let find = page.shown_find()?;
                let term = find.query.read(cx).value().to_string();
                let is_missing = !find.found && !term.is_empty();
                is_missing.then(|| (term.clone(), found("No results", &term)))
            }
            _ => {
                let finder = self.active_finder(cx)?;
                Some((finder.shown_text()?.to_owned(), finder.spoken(cx)?))
            }
        }
    }

    /// The matches of the field above a tree, while someone types in it.
    fn tree_count(&self, w: &Window, cx: &App) -> Option<(String, String)> {
        let list = self.focused_tree_field(w, cx)?;
        let term = self.field_of(list)?.read(cx).value().trim().to_owned();
        if term.is_empty() {
            return None;
        }
        let words = match list {
            List::Files => {
                let find = &self.explorer.find;
                let found = find.found.as_ref().filter(|_| !find.searching())?;
                results(found.len(), found.more)
            }
            List::Outline => {
                let rows = self.outline.rows.iter();
                results(rows.filter(|row| !row.hits.is_empty()).count(), false)
            }
            list => results(self.stops(list).len(), false),
        };
        Some((term, words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_said_once_until_it_changes_or_goes() {
        let mut last = None;
        assert_eq!(news(&mut last, Some("1 of 2")), Some("1 of 2"));
        assert_eq!(news(&mut last, Some("1 of 2")), None);
        assert_eq!(news(&mut last, Some("2 of 2")), Some("2 of 2"));
        assert_eq!(news(&mut last, None), None);
        assert_eq!(news(&mut last, Some("2 of 2")), Some("2 of 2"));
    }

    #[test]
    fn a_search_says_how_many_matches_it_has() {
        assert_eq!(found("No results", "owl"), "No results found for 'owl'");
        assert_eq!(found("2 of 7", "owl"), "2 of 7 found for 'owl'");
        assert_eq!(found("No results", ""), "No results found");
        assert_eq!(results(0, false), "No results");
        assert_eq!(results(1, false), "1 result");
        assert_eq!(results(500, true), "500+ results");
    }
}
