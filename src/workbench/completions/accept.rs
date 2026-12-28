//! Accepting a suggestion. The host decides what it inserts. Keys that are
//! typed before the answer wait for it, so that nothing gets out of order.
use super::{follow::Seen, *};
use gpui::Keystroke;

/// Longer than the host waits for an extension.
const PATIENCE: Duration = Duration::from_millis(1500);

pub(super) struct Accepting {
    session: u64,
    path: PathBuf,
    seen: Seen,
    held: Vec<Keystroke>,
    /// What Tab can try next instead of this.
    others: Option<(Model, usize)>,
    _limit: Task<()>,
}

impl Workbench {
    pub(in crate::workbench) fn accept_focused(
        &mut self,
        alternative: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.completion.menu.as_ref().and_then(|menu| menu.selected) else {
            return false;
        };
        self.accept_row(ix, alternative, window, cx);
        true
    }

    /// Accepts a suggestion that was clicked.
    pub(in crate::workbench) fn accept_suggestion(
        &mut self,
        id: u64,
        alternative: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = self.completion.model().and_then(|model| {
            (0..model.rows.len()).find(|ix| model.row(*ix).is_some_and(|item| item.data.id == id))
        });
        if let Some(ix) = row {
            self.accept_row(ix, alternative, window, cx);
        }
    }

    fn accept_row(
        &mut self,
        ix: usize,
        alternative: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.completion.is_choice() {
            return self.accept_choice(ix, window, cx);
        }
        let menu = self
            .completion
            .menu
            .as_mut()
            .and_then(|menu| menu.model.take());
        let trigger = || self.completion.trigger.as_mut()?.model.take();
        if let Some(model) = menu.or_else(trigger) {
            self.insert_item(model, ix, alternative, window, cx);
        }
    }

    pub(super) fn insert_item(
        &mut self,
        model: Model,
        ix: usize,
        alternative: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self
            .suggestion_editor(window, cx)
            .filter(|doc| !doc.editor.read(cx).is_composing());
        let (Some(doc), Some(item)) = (doc, model.row(ix)) else {
            self.cancel_completion(cx);
            return;
        };
        let Some(path) = doc.key().map(Path::to_owned) else {
            return;
        };
        let seen = Seen::new(doc, cx);
        let keep = self.tab_goes_on(doc);
        let clipboard = item
            .data
            .clipboard
            .then(|| self.clipboard_text(cx))
            .flatten();
        let id = item.data.id;
        self.accept_longer(&item.data);
        self.remember_row(&model, ix, cx);
        self.end_session(false, cx);
        let session = self.completion.number();
        let (anchor, position) = seen.selection;
        self.send(
            json!({"type":"acceptCompletion","session":session,"id":id,"version":seen.version,
            "position":position,"anchor":anchor,"alternative":alternative,"keep":keep,
            "clipboard":clipboard}),
        );
        let limit = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update_here(cx, |app, window, cx| {
                app.completion_dropped(session, window, cx);
            });
        });
        self.completion.accepting = Some(Accepting {
            session,
            path,
            seen,
            held: vec![],
            others: keep.then_some((model, ix)),
            _limit: limit,
        });
    }

    pub(in crate::workbench) fn apply_completion(
        &mut self,
        edit: host::CompletionEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(accepting) = self
            .completion
            .accepting
            .take_if(|accepting| accepting.session == edit.session)
        else {
            return false;
        };
        let fits = self.suggestion_editor(window, cx).is_some_and(|doc| {
            doc.key() == Some(&accepting.path)
                && accepting.path == edit.path
                && edit.version == accepting.seen.version
                && Seen::new(doc, cx) == accepting.seen
                && !doc.editor.read(cx).is_composing()
        });
        let carets = std::iter::once(edit.position).chain(edit.others).collect();
        let done = fits
            && self.insert_suggestion_at(edit.text, carets, edit.tabstops, &edit.spans, window, cx);
        if done {
            let is_last = accepting.others.is_none();
            self.keep_others(accepting.others, cx);
            // Extensions can go on after it.
            if is_last {
                self.follow_with_inline(window, cx);
            }
        }
        Self::replay(accepting.held, window, cx);
        done
    }

    /// Nothing comes of the accepted suggestion.
    pub(in crate::workbench) fn completion_dropped(
        &mut self,
        session: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = |accepting: &mut Accepting| accepting.session == session;
        if let Some(accepting) = self.completion.accepting.take_if(this) {
            Self::replay(accepting.held, window, cx);
        }
    }

    /// Types the keys that had to wait, as if they came now.
    fn replay(held: Vec<Keystroke>, window: &mut Window, cx: &mut App) {
        let mut held = held.into_iter();
        let Some(key) = held.next() else {
            return;
        };
        window.defer(cx, move |window, cx| {
            // One of them can accept a suggestion and hold the others again.
            window.dispatch_keystroke(key, cx);
            // Everything that a key changes is known two rounds later.
            window.defer(cx, move |window, cx| {
                Self::replay(held.collect(), window, cx)
            });
        });
    }

    /// Whether this key has to wait for a suggestion that is on its way.
    pub(in crate::workbench) fn hold_key(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &App,
    ) -> bool {
        if self.suggestion_editor(window, cx).is_none() {
            return false;
        }
        let Some(accepting) = &mut self.completion.accepting else {
            return false;
        };
        accepting.held.push(key.clone());
        true
    }

    /// Some characters accept the selected suggestion before they are typed.
    pub(in crate::workbench) fn commit_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = key.modifiers;
        // Both together are the key that types a third character.
        let shortcut = held.platform || held.function || held.control != held.alt;
        let last = key.key_char.as_ref().and_then(|text| text.chars().last());
        let Some(ch) = last.filter(|ch| !shortcut && !ch.is_control()) else {
            return false;
        };
        let open = self.completion.trigger.is_some()
            && self
                .completion
                .menu
                .as_ref()
                .is_some_and(|menu| menu.state == State::Open);
        let commits = open
            && self
                .completion
                .focused()
                .is_some_and(|item| item.data.commit.contains(ch))
            && self.suggestion_editor(window, cx).is_some_and(|doc| {
                self.suggest_flag(doc, "editor.acceptSuggestionOnCommitCharacter", true)
            });
        if commits
            && self.accept_focused(false, window, cx)
            && let Some(accepting) = &mut self.completion.accepting
        {
            accepting.held.push(key.clone());
            return true;
        }
        false
    }

    pub(in crate::workbench) fn insert_suggestion(
        &mut self,
        text: String,
        position: Option<Pos>,
        stops: Vec<Tabstop>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.insert_suggestion_eol(text, position, stops, &[], None, window, cx)
    }

    /// `spans` tell which parts of the text are new.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::workbench) fn insert_suggestion_eol(
        &mut self,
        text: String,
        position: Option<Pos>,
        stops: Vec<Tabstop>,
        spans: &[document::Span],
        crlf: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.len() > document::MOST || text.contains('\0') {
            return false;
        }
        let text = text.replace("\r\n", "\n");
        let snippet = Snippet::new(&text, stops);
        let carets = position.into_iter().collect();
        self.apply_snippet_text(text, carets, snippet, spans, crlf, window, cx)
    }

    /// The text gets a cursor at every one of these places.
    fn insert_suggestion_at(
        &mut self,
        text: String,
        carets: Vec<Pos>,
        stops: Vec<Tabstop>,
        spans: &[document::Span],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.len() > document::MOST || text.contains('\0') {
            return false;
        }
        let text = text.replace("\r\n", "\n");
        let snippet = Snippet::new(&text, stops);
        self.apply_snippet_text(text, carets, snippet, spans, None, window, cx)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_snippet_text(
        &mut self,
        text: String,
        carets: Vec<Pos>,
        snippet: Option<Snippet>,
        spans: &[document::Span],
        crlf: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.cancel_inline(false, cx);
        self.cancel_completion(cx);
        let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut) else {
            return false;
        };
        let changed = doc.text.as_ref() != text;
        let selections = if let Some(snippet) = &snippet {
            snippet.selections()
        } else if !carets.is_empty() {
            let at = |position| caret_offset(&text, position).map(|caret| (caret..caret, false));
            let Some(carets) = carets.into_iter().map(at).collect() else {
                return false;
            };
            carets
        } else {
            // Keep ordinary text insertion available for unsupported layouts.
            let (range, insert) = replacement(&doc.text, &text);
            let caret = if changed {
                range.start + insert.len()
            } else {
                doc.editor.read(cx).cursor()
            };
            vec![(caret..caret, false)]
        };
        // Inside of another snippet the fields become a part of that one.
        // Text without fields only makes the current field longer.
        let inside = doc.snippet.is_some();
        let snippet = snippet.filter(|snippet| match (snippet.goes_on(), inside) {
            (true, _) => !snippet.is_final(),
            (_, true) => !snippet.is_plain(),
            _ => (changed || !snippet.is_empty()) && !snippet.is_final(),
        });
        let snippet = snippet.map(|snippet| snippet.since(doc.text.clone()));
        let editor = doc.editor.clone();
        if changed {
            // Undoing the suggestion also undoes its additional edits. An
            // import that it adds does not move the text on the screen.
            let edits = document::Tracked::from_spans(&doc.text, &text, spans)
                .unwrap_or_else(|| document::Tracked::between(&doc.text, &text));
            let keep = tracked::Keep::Line;
            self.edit_text(&editor, &edits, &text, selections, keep, window, cx);
            editor.update(cx, scrolling::nearest);
        } else {
            editor.update(cx, |state, cx| state.set_selections(selections, cx));
        }
        // Track only subsequent edits, after GPUI has delivered the insertion.
        if let Some(snippet) = snippet {
            cx.defer_here(window, move |app, window, cx| {
                if let Some(ix) = app.text_editor_index(&editor)
                    && let Some(doc) = app.tabs[ix].text_mut()
                    && snippet.is_at(&editor.read(cx).selections())
                {
                    let finishes = snippet.finishes;
                    doc.snippet = snippet.within(doc.snippet.take());
                    if ix != app.active {
                        return;
                    }
                    if finishes {
                        app.advance_snippet(false, window, cx);
                    } else {
                        app.show_snippet_choices(window, cx);
                    }
                }
            });
        }
        // Publish both text and selection before acknowledging the edit.
        if changed {
            self.changed_with_eol(self.active, crlf, window, cx);
        } else if let Some(doc) = self.tabs[self.active].text_mut() {
            doc.capture_selections(cx);
            self.send_selection(self.active);
        }
        true
    }
}
