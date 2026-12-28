//! What typing, deleting and moving the cursor do to an open list, and when
//! a list opens without a command. The same rules as in Code - OSS.
use super::{
    quick::{Quick, QuickOptions},
    *,
};

/// What changed the text or the cursor. Later ones decide if one input had
/// several effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Cause {
    /// A key moved the cursor.
    Key,
    /// The mouse or a command did.
    Other,
    /// Pasting, undoing and everything else that changes text.
    Edit,
    /// The key that deletes to the left.
    Deleted,
    Typed,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seen {
    editor: EntityId,
    pub version: u64,
    /// The anchor and the cursor.
    pub selection: (Pos, Pos),
}

impl Seen {
    pub fn new(doc: &Document, cx: &App) -> Self {
        Self {
            editor: doc.editor.entity_id(),
            version: doc.version,
            selection: doc.current_selection(cx),
        }
    }

    fn same_text(&self, other: &Self) -> bool {
        self.editor == other.editor && self.version == other.version
    }

    /// Whether the text behind a selection was deleted together with it.
    fn covered(&self, caret: Pos) -> bool {
        let (a, b) = self.selection;
        a != b && a.min(b) <= caret && caret <= a.max(b)
    }
}

impl Workbench {
    pub(super) fn typing_place(&self, doc: &Document, cx: &App) -> Place {
        let Pos { line, character } = doc.current_selection(cx).1;
        let rope = doc.editor.read(cx).text();
        let text = rope.slice_line(line).to_string();
        let rules = self.language_rules.get(doc.language());
        Place::new(line, text.trim_end_matches(['\r', '\n']), character, &rules)
    }

    /// Several events can come from one input, such as a moved cursor and
    /// then the text that was typed. Look at the result once.
    pub(in crate::workbench) fn note_input(
        &mut self,
        cause: Cause,
        typed: Option<char>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = self.completion.cause.is_none();
        self.completion.cause = self.completion.cause.max(Some(cause));
        self.completion.typed = typed.or(self.completion.typed);
        if first {
            cx.defer_here(window, |app, window, cx| app.follow_input(window, cx));
        }
    }

    fn follow_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cause) = self.completion.cause.take() else {
            return;
        };
        let typed = self.completion.typed.take();
        let Some(doc) = self.suggestion_editor(window, cx) else {
            self.completion.seen = None;
            self.cancel_completion(cx);
            return;
        };
        if doc.editor.read(cx).is_composing() {
            // An unfinished character says nothing. Come back with the next
            // change, which is at the latest when it is finished.
            (self.completion.cause, self.completion.typed) = (None, typed);
            return;
        }
        let now = Seen::new(doc, cx);
        self.refresh_prefixes();
        self.forget_others(&now);
        let before = self.completion.seen.replace(now.clone());
        let edited = before.as_ref().is_none_or(|old| !old.same_text(&now));
        let moved = before
            .as_ref()
            .is_none_or(|old| old.selection != now.selection);
        if !edited && !moved && typed.is_none() {
            return;
        }
        let (anchor, caret) = now.selection;
        if anchor != caret || (moved && matches!(cause, Cause::Other | Cause::Edit)) {
            self.cancel_completion(cx);
            return;
        }
        if self.completion.trigger.is_some() {
            if edited || cause == Cause::Key {
                self.follow_suggestions(true, edited, window, cx);
            }
        } else {
            if self.completion.is_choice() {
                self.cancel_completion(cx);
            }
            match cause {
                Cause::Typed => self.quick_suggest(window, cx),
                Cause::Deleted if before.is_some_and(|old| old.covered(caret)) => {
                    self.quick_suggest(window, cx);
                }
                Cause::Deleted => self.reopen_after_delete(window, cx),
                Cause::Key => self.completion.closed = None,
                Cause::Other | Cause::Edit => {}
            }
        }
        if cause == Cause::Typed
            && let Some(ch) = typed
            && let Some(doc) = self.suggestion_editor(window, cx)
            && !self.typing_place(doc, cx).starts()
        {
            self.ask_for_character(ch, window, cx);
        }
    }

    /// Whether an extension already shows text at the cursor instead.
    fn inline_instead(&self, doc: &Document) -> bool {
        self.inline.shown()
            && self.suggest_flag(doc, "editor.inlineSuggest.suppressSuggestions", false)
    }

    fn ask_for_character(&mut self, ch: char, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let known = &self.completion.characters;
        let wanted = self.suggestion_editor(window, cx).is_some_and(|doc| {
            let asks = match doc.key() == Some(&known.0) {
                true => known.1.contains(ch),
                // The file is new here. The host knows what to do.
                false => !ch.is_alphanumeric(),
            };
            asks && self.suggest_flag(doc, "editor.suggestOnTriggerCharacters", true)
                && !self.inline_instead(doc)
        });
        let ready = |trigger: &Trigger| trigger.model.is_some();
        let again = self.completion.trigger.as_ref().is_some_and(ready);
        let ask = Ask {
            auto: true,
            character: Some(ch),
            again,
            ..Default::default()
        };
        wanted && self.ask(ask, window, cx)
    }

    fn quick_suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.suggestion_editor(window, cx) else {
            return;
        };
        let (path, language) = (doc.place(), doc.language());
        let wanted = (self.settings).whole(path, "editor.quickSuggestions", language);
        let options = QuickOptions::parse(&wanted);
        let prevented = "editor.suggest.snippetsPreventQuickSuggestions";
        if options.everywhere() == Some(Quick::Off)
            || (doc.snippet.is_some() && self.suggest_flag(doc, prevented, false))
        {
            return;
        }
        let delay = self
            .suggest_setting(doc, "editor.quickSuggestionsDelay")
            .as_u64()
            .unwrap_or(10)
            .min(60_000);
        self.end_session(false, cx);
        self.completion.delay = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let Ok(Some((seen, token))) =
                this.update_here(cx, |app, window, cx| app.quick_token(options, window, cx))
            else {
                return;
            };
            let quick = match token {
                Some(token) => options.at(token.await),
                None => options.everywhere().unwrap_or(Quick::On),
            };
            let _ = this.update_here(cx, |app, window, cx| {
                app.quick_ready(quick, seen, window, cx);
            });
        }));
    }

    /// Whether the cursor is somewhere to suggest something, and what kind of
    /// text is there if that matters.
    fn quick_token(
        &mut self,
        options: QuickOptions,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<(Seen, Option<Task<u64>>)> {
        if self.completion.trigger.is_some() {
            return None;
        }
        let doc = self.suggestion_editor(window, cx)?;
        let place = self.typing_place(doc, cx);
        if !place.starts() || doc.editor.read(cx).is_composing() {
            return None;
        }
        let (language, text) = (doc.language().to_owned(), doc.text.clone());
        let at = Pos {
            line: place.line,
            character: place.column.saturating_sub(1),
        };
        let token = options.everywhere().is_none().then(|| {
            cx.background_spawn(async move {
                let token = syntax_tokens::at_position(&language, &text, at);
                token.and_then(|token| token["type"].as_u64()).unwrap_or(0)
            })
        });
        Some((Seen::new(doc, cx), token))
    }

    fn quick_ready(
        &mut self,
        quick: Quick,
        seen: Seen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.completion.delay = None;
        let fits = self.suggestion_editor(window, cx).is_some_and(|doc| {
            Seen::new(doc, cx) == seen && doc.key().is_some() && !self.inline_instead(doc)
        });
        if !fits || self.completion.trigger.is_some() || quick == Quick::Off {
            return;
        }
        if quick == Quick::Unless && self.inline.shown() {
            return;
        }
        if quick == Quick::Unless && self.inline.loading() {
            let limit = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                let _ = this.update_here(cx, |app, window, cx| {
                    app.inline_settled(window, cx);
                    let doc = app.suggestion_editor(window, cx);
                    if !doc.is_some_and(|doc| app.stays_beside_list(doc, true)) {
                        app.cancel_inline(false, cx);
                    }
                });
            });
            self.completion.waiting = Some(Waiting {
                seen,
                _limit: limit,
            });
            return;
        }
        self.ask(
            Ask {
                auto: true,
                quiet: quick == Quick::Inline,
                ..Default::default()
            },
            window,
            cx,
        );
    }

    /// No extension has text for the cursor, so the list can come.
    pub(in crate::workbench) fn inline_settled(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(waiting) = self.completion.waiting.take() else {
            return;
        };
        let same = |doc: &Document| Seen::new(doc, cx) == waiting.seen;
        if self.completion.trigger.is_none()
            && !self.inline.shown()
            && self.suggestion_editor(window, cx).is_some_and(same)
        {
            self.ask(
                Ask {
                    auto: true,
                    ..Default::default()
                },
                window,
                cx,
            );
        }
    }

    /// A list that closed because nothing fitted comes back when that text is
    /// deleted again.
    fn reopen_after_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, before)) = self.completion.closed.take() else {
            return;
        };
        let Some(doc) = self
            .suggestion_editor(window, cx)
            .filter(|doc| self.suggest_flag(doc, "editor.suggest.reopenOnDelete", false))
        else {
            return;
        };
        let place = self.typing_place(doc, cx);
        let rest = place.leading.strip_prefix(&before);
        if place.line != line
            || rest.is_none_or(|rest| rest.is_empty() || rest.contains(char::is_whitespace))
        {
            return;
        }
        if place.typed().is_empty() {
            self.reopen_for_character(&place, window, cx);
        } else if !self.inline_instead(doc) {
            let ask = Ask {
                auto: true,
                again: true,
                requested: true,
                ..Default::default()
            };
            self.ask(ask, window, cx);
        }
    }

    fn reopen_for_character(
        &mut self,
        place: &Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let wanted = self
            .suggestion_editor(window, cx)
            .is_some_and(|doc| self.suggest_flag(doc, "editor.suggest.reopenOnDelete", false));
        wanted
            && place
                .leading
                .chars()
                .last()
                .is_some_and(|ch| self.ask_for_character(ch, window, cx))
    }

    /// Fits the open list to the text and cursor, or asks for another one.
    pub(super) fn follow_suggestions(
        &mut self,
        again: bool,
        edited: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.suggestion_editor(window, cx) else {
            self.cancel_completion(cx);
            return;
        };
        let now = self.typing_place(doc, cx);
        let reopens = self.suggest_flag(doc, "editor.suggest.reopenOnDelete", false);
        let Some(Trigger {
            place: then,
            auto,
            quiet,
            model,
            ..
        }) = &mut self.completion.trigger
        else {
            return;
        };
        let (auto, quiet) = (*auto, *quiet);
        if now.line != then.line || now.indent() != then.indent() {
            self.cancel_completion(cx);
            return;
        }
        let retry = Ask {
            auto,
            quiet,
            again: true,
            ..Default::default()
        };
        if now.column < then.column {
            if !now.typed().is_empty() {
                self.ask(retry, window, cx);
            } else if !edited || !self.reopen_for_character(&now, window, cx) {
                self.cancel_completion(cx);
            }
            return;
        }
        let Some(model) = model else {
            return;
        };
        if !now.typed().is_empty() && now.word.start > then.word.start {
            // A new word can start in the middle of the list's text.
            if now.starts() {
                self.ask(
                    Ask {
                        reuse: true,
                        ..retry
                    },
                    window,
                    cx,
                );
            }
            return;
        }
        if now.column > then.column && model.incomplete && !now.typed().is_empty() {
            self.ask(
                Ask {
                    incomplete: true,
                    ..retry
                },
                window,
                cx,
            );
            return;
        }
        let before = model.leading().to_owned();
        let had = !model.rows.is_empty();
        model.filter(&now.leading);
        let mut frozen = false;
        if model.rows.is_empty() {
            if now.starts() && then.word.end < now.word.start {
                self.ask(retry, window, cx);
                return;
            }
            if auto {
                let closed = (self.completion.showed && reopens)
                    .then(|| (now.line, now.before_text().to_owned()));
                self.cancel_completion(cx);
                self.completion.closed = closed;
                return;
            }
            if had {
                model.filter(&before);
                frozen = true;
                if now.typed().is_empty() {
                    self.cancel_completion(cx);
                    return;
                }
            }
        }
        self.show_suggestions(again, frozen, window, cx);
    }

    pub(super) fn show_suggestions(
        &mut self,
        again: bool,
        frozen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(trigger) = &self.completion.trigger else {
            return;
        };
        if trigger.shy {
            self.finish_tab(window, cx);
            return;
        }
        if trigger.quiet {
            self.show_quietly(window, cx);
            return;
        }
        let (auto, character) = (trigger.auto, trigger.character);
        let state = self.completion.menu.as_ref().map(|menu| menu.state);
        if frozen && matches!(state, Some(State::Open | State::Frozen)) {
            let menu = self.completion.menu.as_mut().unwrap();
            (menu.state, menu.model) = (State::Frozen, None);
            self.drop_longer();
            self.clear_ghost(cx);
            cx.notify();
            return;
        }
        let Some(doc) = self.suggestion_editor(window, cx) else {
            return;
        };
        if self
            .completion
            .trigger
            .as_ref()
            .unwrap()
            .model
            .as_ref()
            .is_some_and(|m| m.rows.is_empty())
        {
            // Only a command is owed an answer.
            self.completion.menu = (!auto).then(|| self.empty_menu(State::Empty));
            self.drop_longer();
            self.clear_ghost(cx);
            cx.notify();
            return;
        }
        let focus = !auto
            || match self
                .suggest_setting(doc, "editor.suggest.selectionMode")
                .as_str()
            {
                Some("never") => false,
                Some("whenTriggerCharacter") => character,
                Some("whenQuickSuggestion") => again || !character,
                _ => true,
            };
        let model = self
            .completion
            .trigger
            .as_ref()
            .and_then(|trigger| trigger.model.as_ref());
        let first = model.map_or(0, |model| {
            let grey = self.row_of_grey(model, doc, cx);
            grey.unwrap_or_else(|| self.remembered_row(model, doc, cx))
        });
        if !model.is_some_and(|model| self.stays_beside_list(doc, model.incomplete)) {
            let grey = self.grey_line(doc, cx);
            self.completion.covered = grey.or(self.completion.covered.take());
            self.cancel_inline(false, cx);
        }
        self.completion.showed = true;
        let number = self.completion.number();
        let menu = self.completion.menu.get_or_insert_with(|| Menu {
            number,
            state: State::Open,
            selected: None,
            scroll: Default::default(),
            choice: false,
            automatic: auto,
            model: None,
        });
        menu.model = None;
        menu.state = State::Open;
        menu.automatic = auto;
        menu.selected = focus.then_some(first);
        menu.scroll.scroll_to_item(first, ScrollStrategy::Top);
        self.selection_changed(window, cx);
    }

    pub(super) fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_details(window, cx);
        self.ask_longer(window, cx);
        self.refresh_ghost(window, cx);
        cx.notify();
    }

    /// Asks for everything about the selected suggestion.
    pub(super) fn ask_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.completion.is_choice() {
            return;
        }
        let Some(id) = self.completion.focused().map(|item| item.data.id) else {
            return;
        };
        self.completion.panel.scroll.set_offset(Default::default());
        if matches!(self.completion.details.get(&id), Some(Details::Known(_))) {
            self.completion.last_details = Some(id);
            return;
        }
        if self.completion.details.contains_key(&id) {
            return;
        }
        self.completion.details.insert(id, Details::Asked);
        let session = self.completion.next;
        self.send(json!({"type":"completionDetails","session":session,"id":id}));
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(state @ Details::Asked) = app.completion.details.get_mut(&id) {
                    *state = Details::Slow;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn completion_details(
        &mut self,
        details: host::CompletionDetails,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::text::TextViewState;
        let id = details.id;
        let Some(Details::Asked | Details::Slow) = self.completion.details.get(&id) else {
            return;
        };
        // Both can be selected and copied.
        let text = match (&details.markdown, &details.text) {
            (Some(text), _) => Some(text.clone()),
            (None, Some(text)) => Some(literal(text)),
            (None, None) => None,
        };
        let text = text.filter(|text| !text.trim().is_empty());
        let text = text.map(|text| cx.new(|cx| TextViewState::markdown(&text, cx)));
        let known = Details::Known(Box::new(Known { details, text }));
        self.completion.details.insert(id, known);
        if self
            .completion
            .focused()
            .is_some_and(|item| item.data.id == id)
        {
            self.completion.last_details = Some(id);
        }
        cx.notify();
    }

    /// A provider came or went, so an open list may lack something.
    pub(in crate::workbench) fn completions_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(trigger) = &self.completion.trigger {
            let (auto, quiet) = (trigger.auto, trigger.quiet);
            self.ask(
                Ask {
                    auto,
                    quiet,
                    again: true,
                    ..Default::default()
                },
                window,
                cx,
            );
        }
    }

    pub(in crate::workbench) fn completion_characters(
        &mut self,
        path: PathBuf,
        characters: String,
    ) {
        self.completion.characters = (path, characters);
    }

    pub(super) fn measure(
        &self,
        doc: &Document,
        caret: usize,
        typed: &str,
        model: &mut Model,
        rules: &auto_indent::Rules,
    ) {
        use line_commands::brackets;
        let language = doc.language();
        let Some(pairs) = (self.bracket_pairs.get(language).map(Vec::as_slice))
            .or_else(|| auto_indent::builtin_brackets(language))
        else {
            return;
        };
        let tree = brackets::parse(language, &doc.text);
        let around = distance::Around {
            text: &doc.text,
            caret,
            brackets: pairs,
            typed,
        };
        around.measure(&mut model.items, rules, |range| {
            tree.as_ref()
                .is_some_and(|tree| brackets::in_literal(tree, range, false))
        });
    }
}

/// Markdown that shows a text as it is, with its lines and indentation.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for (ix, line) in text.lines().enumerate() {
        if ix > 0 {
            out.push_str(if line.trim().is_empty() || out.ends_with('\n') {
                "\n"
            } else {
                "\\\n"
            });
        }
        let start = line.len() - line.trim_start().len();
        out.extend(line[..start].chars().map(|_| '\u{a0}'));
        for c in line[start..].trim_end().chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_has_no_markdown_in_it() {
        assert_eq!(literal("a *b*\n  - c"), "a \\*b\\*\\\n\u{a0}\u{a0}\\- c");
        let html = markdown::to_html(&literal("# <b>\n1. x_y_z\n\n[l](u)"));
        assert_eq!(html, "<p># &lt;b&gt;<br />\n1. x_y_z</p>\n<p>[l](u)</p>");
    }
}
