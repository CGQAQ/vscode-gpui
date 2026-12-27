//! How a Search Editor starts: from settings, from the previous search and
//! from what a command names. Also where a click and a finished search go.
use super::{arguments::Arguments, *};
use serde::{Deserialize, Serialize};

const LINES: &str = "search.searchEditor.defaultNumberOfContextLines";
const REUSE: &str = "search.searchEditor.reusePriorSearchConfiguration";
const FOCUS_RESULTS: &str = "search.searchEditor.focusResultsOnSearch";
pub(super) const DOUBLE_CLICK: &str = "search.searchEditor.doubleClickBehaviour";
pub(super) const SINGLE_CLICK: &str = "search.searchEditor.singleClickBehaviour";

/// How the last search in a Search Editor was set up, without its text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Prior {
    include: String,
    exclude: String,
    case: bool,
    word: bool,
    regex: bool,
    ignore_excludes: bool,
    only_open: bool,
    details: bool,
    context: usize,
}

impl Prior {
    fn new(query: &Query, details: bool) -> Self {
        Self {
            include: query.include.clone(),
            exclude: query.exclude.clone(),
            case: query.case,
            word: query.word,
            regex: query.regex,
            ignore_excludes: query.ignore_excludes,
            only_open: query.only_open,
            details,
            context: query.editor.as_ref().map_or(0, |editor| editor.context),
        }
    }

    /// A saved window can hold anything. Keep what the fields can show.
    pub fn checked(self) -> Option<Self> {
        let fits = |text: &str| text.len() <= 4_096 && !text.contains(['\n', '\r', '\t']);
        (fits(&self.include) && fits(&self.exclude) && self.context <= 10_000).then_some(self)
    }

    /// The settings of a new search. A number of lines in the settings is
    /// stronger than the previous one, `null` is not.
    fn start(prior: Option<Self>, lines: Option<usize>) -> (Query, bool) {
        let prior = prior.unwrap_or_default();
        let query = Query {
            include: prior.include,
            exclude: prior.exclude,
            case: prior.case,
            word: prior.word,
            regex: prior.regex,
            ignore_excludes: prior.ignore_excludes,
            only_open: prior.only_open,
            editor: Some(EditorOptions {
                context: lines.unwrap_or(prior.context),
                path: None,
            }),
            ..Default::default()
        };
        (query, prior.details)
    }
}

impl Editor {
    pub fn focused(&self, w: &Window, cx: &gpui::App) -> bool {
        self.search.focused(w, cx) || self.doc.editor.focus_handle(cx).is_focused(w)
    }

    /// Fill in the fields with another search.
    pub(super) fn show(
        &mut self,
        query: Query,
        details: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let search = &mut self.search;
        search.escaped = query.term.contains(['\n', '\t']);
        search.filters |= query.include != *search.include.read(cx).value()
            || query.exclude != *search.exclude.read(cx).value();
        search.filters = details.unwrap_or(search.filters);
        let term = match search.escaped {
            true => search::display_query(&query.term),
            false => query.term,
        };
        for (field, text) in [
            (&search.query, term),
            (&search.include, query.include),
            (&search.exclude, query.exclude),
        ] {
            field.update(cx, |field, cx| field.set_value(text, w, cx));
        }
        (search.case, search.word, search.regex) = (query.case, query.word, query.regex);
        search.ignore_excludes = query.ignore_excludes;
        search.only_open = query.only_open;
        search.editor = query.editor;
    }
}

pub(in crate::workbench) fn opens(cmd: &str) -> bool {
    matches!(cmd, NEW | OPEN | SIDE)
}

impl Workbench {
    pub(in crate::workbench) fn context_lines(&self) -> Option<usize> {
        match self.settings.chosen(LINES) {
            Some(Value::Null) => None,
            Some(lines) => Some(lines.as_f64().map_or(1, |lines| lines.max(0.) as usize)),
            None => Some(1),
        }
    }

    /// What a new Search Editor shows before anything is typed, and whether
    /// its details are open.
    fn new_search(&self) -> (Query, bool) {
        let reuse = self.settings.get(REUSE, "") == true;
        let prior = self.found.prior.clone().filter(|_| reuse);
        Prior::start(prior, self.context_lines())
    }

    /// The results of the sidebar keep their lines as they are while they
    /// contain text that is not saved.
    pub(super) fn copied_lines(&self) -> usize {
        let unsaved = |hit: &Match| {
            let doc = self.index(&hit.path).and_then(|ix| self.tabs[ix].doc());
            doc.is_some_and(|doc| doc.dirty())
        };
        match self.search.matches.iter().any(unsaved) {
            true => 0,
            false => self.context_lines().unwrap_or(0),
        }
    }

    /// Open a Search Editor, or return to the last one, with what `arg` names.
    pub(in crate::workbench) fn open_search_with(
        &mut self,
        cmd: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let given = match Arguments::read(arg, &self.text_place(cx)) {
            Ok(given) => given,
            Err(why) => return self.message("error", why, cx),
        };
        let selected = self.selected_term(true, cx);
        let reuse = given.reuse.unwrap_or(cmd == OPEN);
        let open = self.recent_search_editor().filter(|_| reuse);
        let (id, term) = match open {
            Some(ix) => {
                self.activate(ix, w, cx);
                let Some(Tab::Search(page)) = self.tabs.get_mut(ix) else {
                    return;
                };
                let mut query = page.search.settings(cx);
                query.term = selected.clone().unwrap_or(query.term);
                given.change(&mut query);
                page.show(query, given.details, w, cx);
                page.focus_input(FOCUS, w, cx);
                let field = page.search.query.clone();
                field.update(cx, |field, cx| field.select_all(w, cx));
                let id = page.id();
                self.name_search_editor(id, w, cx);
                (id, given.query.clone().or(selected))
            }
            None => {
                let (mut query, details) = self.new_search();
                query.term = selected.unwrap_or_default();
                given.change(&mut query);
                let term = Some(query.term.clone());
                let details = given.details.unwrap_or(details);
                (
                    self.add_search_editor(query, details, cmd == SIDE, w, cx),
                    term,
                )
            }
        };
        let term = term.is_some_and(|term| !term.is_empty());
        if given.search.unwrap_or(term && self.search_on_type()) {
            self.search_again(id, false, given.focus_results, cx);
        }
        cx.notify();
    }

    /// Search because the user asked for it. The next search can start with
    /// the same settings.
    pub(in crate::workbench) fn search_again(
        &mut self,
        id: u64,
        typed: bool,
        focus: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let focus = focus.unwrap_or_else(|| self.settings.get(FOCUS_RESULTS, "") == true);
        let Some(page) = self.search_editor_mut(id) else {
            return;
        };
        page.to_results = focus;
        page.resets = true;
        let query = page.search.settings(cx);
        let prior = Prior::new(&query, page.search.filters);
        if !query.term.is_empty() {
            self.found.prior = Some(prior);
        }
        self.start_search(id, typed, cx);
    }

    /// Search with what the fields say, and go to the results.
    pub(in crate::workbench) fn search_and_go(
        &mut self,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.search_editor_mut(id) {
            let results = page.doc.editor.focus_handle(cx);
            w.focus(&results, cx);
            self.search_again(id, false, Some(true), cx);
        }
    }

    /// A search ended. Its results replace the text as soon as the window can
    /// take them.
    pub(in crate::workbench) fn search_editor_finished(
        &mut self,
        id: u64,
        found: Results,
        cx: &mut Context<Self>,
    ) {
        let project = self.workspace.project.clone();
        let Some(page) = self.search_editor_mut(id) else {
            return;
        };
        let state = &mut page.search;
        state.files = found.files;
        state.truncated = found.truncated;
        state.matches = found.hits;
        if state.error.is_some() {
            return;
        }
        let lines = found.lines.unwrap_or_default();
        let part = found.truncated.then_some(format::PART);
        let notes: Vec<_> = part.into_iter().chain(state.note.as_deref()).collect();
        let (text, marks) = format::results(&state.matches, &lines, &project, &notes);
        let app = cx.weak_entity();
        cx.defer(move |cx| {
            let ix = |app: &Self| {
                let mut tabs = app.tabs.iter();
                tabs.position(|tab| matches!(tab, Tab::Search(page) if page.id() == id))
            };
            let _ = Self::beside_tab(&app, cx, ix, |app, w, cx| {
                app.show_results(id, text, marks, w, cx)
            });
        });
    }

    /// Go to the results after a search that was asked to end there.
    pub(super) fn focus_found(&self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab::Search(page)) = self.tabs.get(self.active)
            && page.id() == id
            && page.focused(w, cx)
            && !page.search.query.read(cx).is_composing()
        {
            w.focus(&page.doc.editor.focus_handle(cx), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_search_starts_like_the_previous_one() {
        let query = Query {
            term: "secret".into(),
            include: "*.ts".into(),
            word: true,
            only_open: true,
            editor: Some(EditorOptions {
                context: 3,
                path: Some("old.code-search".into()),
            }),
            ..Default::default()
        };
        let prior = Prior::new(&query, true);
        let saved = serde_json::to_string(&prior).unwrap();
        assert!(!saved.contains("secret") && !saved.contains("old"));
        let prior: Prior = serde_json::from_str(&saved).unwrap();
        let prior = prior.checked();
        let (next, details) = Prior::start(prior.clone(), Some(1));
        assert!(next.term.is_empty() && details);
        assert!(next.word && next.only_open && !next.regex);
        assert_eq!(next.include, "*.ts");
        let editor = next.editor.unwrap();
        assert_eq!((editor.context, editor.path), (1, None));
        let (next, _) = Prior::start(prior, None);
        assert_eq!(next.editor.unwrap().context, 3);
        let (next, details) = Prior::start(None, None);
        assert_eq!((next.editor.unwrap().context, details), (0, false));
    }

    #[test]
    fn a_damaged_window_state_is_ignored() {
        for text in [r#"{"include":"a\nb"}"#, r#"{"context":99999999}"#] {
            let prior: Prior = serde_json::from_str(text).unwrap();
            assert_eq!(prior.checked(), None, "{text}");
        }
    }
}
