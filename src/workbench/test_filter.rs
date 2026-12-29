//! The filter above the tests. The extension host has the tests and finds
//! those that match. What was written is kept with the window.
use super::*;
use crate::workbench::locale::Hint;
use gpui::App;

pub(super) const FOCUS: &str = "testing.explorer.filter";
/// Typing doesn't search with every letter.
const DELAY: Duration = Duration::from_millis(400);

/// Words with a meaning of their own, and what the menu calls them.
pub(super) const TERMS: [(&str, &str); 4] = [
    ("@failed", "Show Only Failed Tests"),
    ("@executed", "Show Only Executed Tests"),
    ("@doc", "Show in Active File Only"),
    ("@openedFiles", "Show in Opened Files Only"),
];
pub(super) const FUZZY: &str = "Fuzzy Match";
/// Show the tests too that somebody has hidden.
pub(super) const HIDDEN: &str = "@hidden";

/// Add or remove a term, or change how text is compared.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct Toggle(pub &'static str);

pub(super) struct Filter {
    pub query: Entity<InputState>,
    waiting: Option<gpui::Task<()>>,
    /// The last one that the extension host has got.
    sent: Option<Value>,
}

fn has(text: &str, term: &str) -> bool {
    text.split_whitespace().any(|word| word == term)
}

fn toggled(text: &str, term: &str) -> String {
    let rest = text.split_whitespace().filter(|word| *word != term);
    let words = rest.chain((!has(text, term)).then_some(term));
    words.collect::<Vec<_>>().join(" ")
}

impl Filter {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query =
            cx.new(|cx| InputState::new(w, cx).hint("Filter (e.g. text, !exclude, @tag)", w, cx));
        cx.subscribe_here(&query, w, |app, field, event: &InputEvent, _, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = field.read(cx).value().to_string();
            app.note_search(page_searches::Field::Tests, text.clone(), cx);
            app.results.memory.filter = text;
            app.test_filter.waiting = Some(cx.spawn(async move |app, cx| {
                cx.background_executor().timer(DELAY).await;
                let _ = app.update(cx, |app, cx| {
                    app.test_filter.waiting = None;
                    app.send_test_filter(cx);
                });
            }));
        })
        .detach();
        Self {
            query,
            waiting: None,
            sent: None,
        }
    }
}

impl Workbench {
    pub(super) fn filters_tests(&self) -> bool {
        !self.results.memory.filter.trim().is_empty()
    }

    /// Whether only the active file is of interest, and nothing else.
    pub(super) fn filters_active_file(&self) -> bool {
        has(&self.results.memory.filter, "@doc")
    }

    pub(super) fn has_filter_term(&self, term: &str) -> bool {
        if term == FUZZY {
            return self.results.memory.fuzzy;
        }
        has(&self.results.memory.filter, term)
    }

    fn wanted_filter(&self) -> Value {
        let text = &self.results.memory.filter;
        let uri = |tab: &Tab| {
            let path = tab.file()?;
            let there = crate::remote::uri(path);
            there.or_else(|| Some(url::Url::from_file_path(path).ok()?.to_string()))
        };
        // Files matter only to these, so that others don't change with them.
        let file = has(text, "@doc")
            .then(|| self.tabs.get(self.active).and_then(uri))
            .flatten();
        let tabs = self.tabs.iter().filter(|_| has(text, "@openedFiles"));
        let open: Vec<_> = tabs.filter_map(uri).collect();
        json!({"text": text, "fuzzy": self.results.memory.fuzzy, "file": file, "open": open})
    }

    fn send_test_filter(&mut self, cx: &mut Context<Self>) {
        if self.host.is_none() || !self.is_trusted() {
            return;
        }
        let wanted = self.wanted_filter();
        if self.test_filter.sent.is_none() && !self.filters_tests()
            || self.test_filter.sent.as_ref() == Some(&wanted)
        {
            return;
        }
        self.send(json!({"type": "testing", "op": "filter", "args": [wanted]}));
        self.test_filter.sent = Some(wanted);
        cx.notify();
    }

    /// Follow the active file, and tell a new extension host.
    pub(super) fn sync_test_filter(&mut self, cx: &mut Context<Self>) {
        if self.test_filter.waiting.is_none() && self.side_visible(Sidebar::Testing) {
            self.send_test_filter(cx);
        }
    }

    pub(super) fn forget_test_filter(&mut self) {
        self.test_filter.sent = None;
    }

    pub(super) fn set_test_filter(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.results.memory.filter = text.to_owned();
        let query = self.test_filter.query.clone();
        query.update(cx, |query, cx| query.set_value(text.to_owned(), w, cx));
        self.test_filter.waiting = None;
        self.send_test_filter(cx);
        cx.notify();
    }

    pub(super) fn toggle_test_filter(
        &mut self,
        term: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if term == FUZZY {
            self.results.memory.fuzzy ^= true;
            self.send_test_filter(cx);
            cx.notify();
            return;
        }
        let text = toggled(&self.results.memory.filter, term);
        self.set_test_filter(&text, w, cx);
    }

    pub(super) fn focus_test_filter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_side(Sidebar::Testing, w, cx);
        let query = self.test_filter.query.clone();
        w.focus(&query.focus_handle(cx), cx);
        query.update(cx, |query, cx| {
            query.set_selected_range(0..query.text().len(), cx)
        });
    }

    pub(super) fn filter_focused(&self, window: &Window, cx: &App) -> bool {
        (self.test_filter.query.focus_handle(cx)).is_focused(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_adds_and_removes_words() {
        assert_eq!(toggled("", "@failed"), "@failed");
        assert_eq!(toggled("math @failed", "@failed"), "math");
        assert_eq!(toggled("@doc  x", "@openedFiles"), "@doc x @openedFiles");
        assert_eq!(toggled("@failed", "@doc"), "@failed @doc");
        assert!(has("a @doc", "@doc") && !has("a@doc", "@doc") && !has("@docs", "@doc"));
    }
}
