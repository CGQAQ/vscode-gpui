//! Tab completion: Tab inserts the best suggestion without a list and goes
//! through the other ones after that, or expands a snippet by its name.
use super::{follow::Seen, *};

#[derive(Default)]
pub(super) struct Tab {
    /// What Tab does if nothing can be inserted, and where it was pressed.
    pub fallback: Option<(String, Seen)>,
    others: Option<Others>,
    /// The names of the snippets for a file and its language.
    prefixes: Option<(PathBuf, String, Vec<String>)>,
}

/// The suggestions that Tab can put in place of the accepted one.
struct Others {
    model: Model,
    index: usize,
    /// Where the last one left the cursor. Moving it ends this.
    seen: Seen,
    /// The next one is on its way.
    moving: bool,
}

/// The next suggestion that changes nothing else.
fn next(model: &Model, index: usize, back: bool) -> Option<usize> {
    let count = model.rows.len();
    let step = |ix: usize| {
        if back {
            (ix + count - 1) % count
        } else {
            (ix + 1) % count
        }
    };
    std::iter::successors(Some(step(index)), |ix| Some(step(*ix)))
        .take(count.saturating_sub(1))
        .find(|ix| model.row(*ix).is_some_and(|item| !item.data.edits))
}

impl Workbench {
    pub(super) fn tab_goes_on(&self, doc: &Document) -> bool {
        self.suggest_setting(doc, "editor.tabCompletion") == "on"
    }

    pub(super) fn keep_others(&mut self, others: Option<(Model, usize)>, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(super::super::Tab::text);
        let (Some((model, index)), Some(doc)) = (others, doc) else {
            return;
        };
        let seen = Seen::new(doc, cx);
        if next(&model, index, false).is_some() {
            self.completion.tab.others = Some(Others {
                model,
                index,
                seen,
                moving: false,
            });
        } else {
            self.drop_others();
        }
    }

    fn drop_others(&mut self) {
        self.completion.tab.others = None;
        let session = self.completion.next;
        self.send(json!({"type":"dismissCompletion","session":session}));
    }

    /// Everything that happens elsewhere ends going through the suggestions.
    pub(super) fn forget_others(&mut self, now: &Seen) {
        let gone = |others: &Others| !others.moving && others.seen != *now;
        if self.completion.tab.others.as_ref().is_some_and(gone) {
            self.drop_others();
        }
    }

    pub(super) fn has_others(&self) -> bool {
        self.completion.tab.others.is_some()
    }

    pub(super) fn insert_other(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(others) = &mut self.completion.tab.others else {
            return;
        };
        let Some(index) = next(&others.model, others.index, back).filter(|_| !others.moving) else {
            return;
        };
        others.moving = true;
        self.editor_command("undo", &Value::Null, true, window, cx);
        // The host has to know the old text again first.
        cx.defer_here(window, move |app, window, cx| {
            if let Some(others) = app.completion.tab.others.take() {
                app.insert_item(others.model, index, false, window, cx);
            }
        });
    }

    /// Asks for the best suggestion without showing a list.
    pub(super) fn insert_best(
        &mut self,
        fallback: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask = Ask {
            shy: true,
            ..Default::default()
        };
        self.ask_for_tab(ask, fallback, window, cx);
    }

    fn ask_for_tab(
        &mut self,
        ask: Ask,
        fallback: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ask(ask, window, cx) {
            let seen = self.completion.seen.clone();
            self.completion.tab.fallback = fallback.map(str::to_owned).zip(seen);
        } else if let Some(id) = fallback {
            self.run_fallback(id, window, cx);
        }
    }

    /// An answer for Tab came.
    pub(super) fn finish_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trigger) = self
            .completion
            .trigger
            .as_mut()
            .filter(|trigger| trigger.shy)
        else {
            return;
        };
        let choices = trigger.model.as_ref().map_or(0, |model| model.rows.len());
        if trigger.prefix && choices > 1 {
            // Several snippets have this name.
            trigger.shy = false;
            self.show_suggestions(false, false, window, cx);
            return;
        }
        let model = trigger.model.take();
        let fallback = self.completion.tab.fallback.take();
        let best = self.suggestion_editor(window, cx).and_then(|doc| {
            let model = model.filter(|model| !model.rows.is_empty())?;
            let ix = self.remembered_row(&model, doc, cx);
            self.makes_edit(model.row(ix)?, doc, cx)
                .then_some((model, ix))
        });
        if let Some((model, ix)) = best {
            self.insert_item(model, ix, false, window, cx);
            return;
        }
        self.cancel_completion(cx);
        if let Some((id, seen)) = fallback
            && self
                .suggestion_editor(window, cx)
                .is_some_and(|doc| Seen::new(doc, cx) == seen)
        {
            self.run_fallback(&id, window, cx);
        }
    }

    fn run_fallback(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if id == "tab" {
            self.editor_tab(window, cx);
        } else {
            self.invoke_binding(id, None, None, window, cx);
        }
    }

    /// Whether a suggestion would change the text at all.
    pub(super) fn makes_edit(&self, item: &Item, doc: &Document, cx: &App) -> bool {
        if item.data.snippet || item.data.edits {
            return true;
        }
        let place = self.typing_place(doc, cx);
        let from = place::byte(&place.leading, item.data.start);
        place.leading[from..] != *item.data.insert()
    }

    /// The names of the snippets that Tab can expand, once they are known.
    pub(in crate::workbench) fn snippet_prefixes(
        &mut self,
        path: PathBuf,
        language: String,
        prefixes: Vec<String>,
    ) {
        self.completion.tab.prefixes = Some((path, language, prefixes));
    }

    /// Asks for the names if Tab needs them in this file.
    pub(super) fn refresh_prefixes(&mut self) {
        let doc = self.tabs.get(self.active);
        let Some(doc) = doc.and_then(super::super::Tab::open_text) else {
            return;
        };
        let Some(path) = doc.key().map(Path::to_owned) else {
            return;
        };
        let known = self.completion.tab.prefixes.as_ref();
        if known.is_some_and(|(of, language, _)| *of == path && language == doc.language())
            || self.suggest_setting(doc, "editor.tabCompletion") != "onlySnippets"
        {
            return;
        }
        let language = doc.language().to_owned();
        self.send(json!({"type":"snippetPrefixes","path":path}));
        self.completion.tab.prefixes = Some((path, language, vec![]));
    }

    /// Whether the name of a snippet is in front of the cursor, or selected.
    pub(super) fn has_prefix(&self, doc: &Document, cx: &App) -> bool {
        if self.suggest_setting(doc, "editor.tabCompletion") != "onlySnippets" {
            return false;
        }
        let Some((path, language, prefixes)) = &self.completion.tab.prefixes else {
            return false;
        };
        if doc.key() != Some(path) || doc.language() != language {
            return false;
        }
        let selected = doc.editor.read(cx).selected_range();
        if !selected.is_empty() {
            let text = doc.text.get(selected);
            return text.is_some_and(|text| prefixes.iter().any(|prefix| prefix == text));
        }
        let leading = self.typing_place(doc, cx).leading;
        prefixes
            .iter()
            .any(|prefix| leading.ends_with(prefix.as_str()))
    }

    pub(super) fn expand_prefix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            shy: true,
            prefix: true,
            ..Default::default()
        };
        self.ask_for_tab(ask, Some("tab"), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_around_and_leaves_out_what_changes_other_places() {
        let item = |(ix, edits): (u64, bool)| host::Completion {
            id: ix,
            label: ix.to_string(),
            edits,
            ..Default::default()
        };
        let model = |edits: &[bool]| {
            let items = (0..).zip(edits.iter().copied()).map(item).collect();
            let mut model = Model::new(items, Default::default());
            model.filter("");
            model
        };
        let four = model(&[false, true, false, false]);
        assert_eq!(next(&four, 0, false), Some(2));
        assert_eq!(next(&four, 2, true), Some(0));
        assert_eq!(next(&four, 0, true), Some(3));
        assert_eq!(next(&model(&[false, true]), 0, false), None);
        assert_eq!(next(&model(&[false]), 0, false), None);
        assert_eq!(next(&model(&[true, false]), 0, false), Some(1));
    }
}
