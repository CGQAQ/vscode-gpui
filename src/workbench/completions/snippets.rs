//! The fields of an inserted snippet, and the values that a field offers.
use super::*;

impl Workbench {
    // Choices belong to the current snippet, even when several cursors
    // are editing the same field. They need no extension provider request.
    pub(super) fn show_snippet_choices(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text) else {
            return false;
        };
        let Some(snippet) = &doc.snippet else {
            return false;
        };
        let (Some(choices), Some(_)) = (snippet.choices(), doc.key()) else {
            return false;
        };
        let state = doc.editor.read(cx);
        if self.picker.is_some()
            || !doc.editor.focus_handle(cx).is_focused(window)
            || !state.is_editable()
            || state.is_composing()
            || !snippet.contains(&state.selections())
        {
            return false;
        }
        let current = snippet.current_text(&doc.text);
        let selected = choices
            .iter()
            .position(|s| Some(s.as_str()) == current)
            .unwrap_or(0);
        let items = (0..)
            .zip(choices)
            .map(|(id, value)| host::Completion::choice(id, value));
        let mut model = Model::new(items.collect(), Default::default());
        model.filter("");
        let seen = follow::Seen::new(doc, cx);
        self.cancel_completion(cx);
        // Nothing happened since the values came, so they stay.
        self.completion.seen = Some(seen);
        let menu = Menu {
            selected: Some(selected),
            choice: true,
            model: Some(model),
            ..self.empty_menu(State::Open)
        };
        menu.scroll
            .scroll_to_item(selected, ScrollStrategy::Nearest);
        self.completion.menu = Some(menu);
        cx.notify();
        true
    }

    pub(super) fn accept_choice(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.suggestion_editor(window, cx).and_then(|doc| {
            let snippet = doc.snippet.as_ref()?;
            if !snippet.contains(&doc.editor.read(cx).selections()) {
                return None;
            }
            let value = snippet.choices()?.get(ix)?;
            let changed = snippet.needs_replacement(&doc.text, value);
            Some((
                doc.editor.clone(),
                snippet.selections(),
                value.clone(),
                changed,
            ))
        });
        self.cancel_completion(cx);
        let Some((editor, selections, value, changed)) = choice else {
            return;
        };
        if changed {
            editor.update(cx, |state, cx| {
                state.set_selections(selections, cx);
                state.replace(value, window, cx);
            });
        }
        // InputEditsEvent rebases the following tab stops before moving.
        cx.defer_here(window, move |app, window, cx| {
            if app.text_editor_index(&editor) == Some(app.active) {
                app.advance_snippet(false, window, cx);
            }
        });
    }

    pub(in crate::workbench) fn snippet_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = key.modifiers;
        if !matches!(key.key.as_str(), "tab" | "escape")
            || mods.control
            || mods.alt
            || mods.platform
            || mods.function
            || self.picker.is_some()
        {
            return false;
        }
        let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut) else {
            return false;
        };
        let Some(snippet) = &mut doc.snippet else {
            return false;
        };
        let state = doc.editor.read(cx);
        if !doc.editor.focus_handle(cx).is_focused(window) || state.is_composing() {
            return false;
        }
        if !snippet.contains(&state.selections()) {
            doc.snippet = None;
            return false;
        }
        if key.key == "escape" {
            let range = state.selected_range();
            doc.snippet = None;
            doc.editor
                .update(cx, |state, cx| state.set_selected_range(range, cx));
        } else {
            self.advance_snippet(mods.shift, window, cx);
        }
        true
    }

    pub(super) fn advance_snippet(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.completion.next + 1;
        if let Some(host) = &self.host
            && let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut)
            && let Some(snippet) = &mut doc.snippet
            && let Some(event) = snippet.transform_request(
                &doc.text,
                doc.version,
                doc.editor.read(cx).selections(),
                session,
                backwards,
            )
        {
            self.completion.next = session;
            host.send(event);
            self.completion.transform_timer = Some((
                session,
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = this.update_here(cx, |app, window, cx| {
                        app.finish_snippet_transform(
                            session,
                            None,
                            Some("Snippet transform timed out".into()),
                            window,
                            cx,
                        );
                    });
                }),
            ));
            return;
        }
        self.move_snippet(backwards, window, cx);
    }

    pub(in crate::workbench) fn finish_snippet_transform(
        &mut self,
        session: u64,
        values: Option<Vec<String>>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Consume the timer even when the user switched tabs. Its fallback
        // must not move the caret after that tab is later reactivated.
        if self
            .completion
            .transform_timer
            .take_if(|(id, _)| *id == session)
            .is_none()
        {
            return;
        }
        let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut) else {
            return;
        };
        let Some(snippet) = &mut doc.snippet else {
            return;
        };
        let state = doc.editor.read(cx);
        let Some(backwards) = snippet.take_transform(session, doc.version, &state.selections())
        else {
            return;
        };
        if !doc.editor.focus_handle(cx).is_focused(window)
            || state.is_composing()
            || !state.is_editable()
            || state.value() != doc.text
            || self.picker.is_some()
        {
            return;
        }
        if error.is_none()
            && let Some(values) = values
            && let Some(text) = snippet.transformed(&doc.text, &values)
        {
            snippet.advance(backwards);
            let snippet = doc.snippet.take();
            // One GPUI replacement and one undo step for all affected mirrors.
            self.apply_snippet_text(text, vec![], snippet, None, window, cx);
        } else {
            // Keep the user's original text and allow navigation out of a
            // field even when the extension's expression exceeded its limits.
            self.move_snippet(backwards, window, cx);
            self.message(
                "warn",
                error.unwrap_or_else(|| "Invalid snippet transform result".into()),
                cx,
            );
        }
    }

    fn move_snippet(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut) else {
            return;
        };
        let Some(snippet) = &mut doc.snippet else {
            return;
        };
        if !snippet.advance(backwards) {
            return;
        }
        let selections = snippet.selections();
        let show_choices = snippet.choices().is_some();
        if snippet.is_final() {
            doc.snippet = None;
        }
        let editor = doc.editor.clone();
        editor.update(cx, |state, cx| state.set_selections(selections, cx));
        self.cancel_completion(cx);
        if show_choices {
            // The selection observer dismisses the previous list.
            cx.defer_here(window, move |app, window, cx| {
                if app.text_editor_index(&editor) == Some(app.active) {
                    app.show_snippet_choices(window, cx);
                }
            });
        }
    }
}

pub(super) fn caret_offset(text: &str, position: Pos) -> Option<usize> {
    let mut lines = text.split('\n');
    let mut offset = 0;
    for _ in 0..position.line {
        offset += lines.next()?.len() + 1;
    }
    let mut units = position.character;
    for ch in lines.next()?.chars() {
        if units == 0 {
            break;
        }
        units = units.checked_sub(ch.len_utf16())?;
        offset += ch.len_utf8();
    }
    (units == 0).then_some(offset)
}

pub(super) fn replacement<'a>(before: &str, after: &'a str) -> (Range<usize>, &'a str) {
    let prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let start = before.floor_char_boundary(prefix);
    let suffix = before[start..]
        .bytes()
        .rev()
        .zip(after[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = before.ceil_char_boundary(before.len() - suffix);
    (
        start..end,
        &after[start..after.len() - (before.len() - end)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_respects_utf16_columns_and_trailing_newlines() {
        let offset = |line, character| caret_offset("a\n🐈b\n", Pos { line, character });
        assert_eq!(offset(1, 2), Some(6));
        assert_eq!(offset(1, 1), None);
        assert_eq!(offset(1, 4), None);
        assert_eq!(offset(2, 0), Some(8));
        assert_eq!(offset(3, 0), None);
    }

    #[test]
    fn replacement_preserves_unchanged_text_and_never_splits_unicode() {
        assert_eq!(replacement("foo()\n", "foos()\n"), (3..3, "s"));
        assert_eq!(replacement("a🐈b", "a🐉b"), (1..5, "🐉"));
        assert_eq!(replacement("aéz", "aĩz"), (1..3, "ĩ"));
        assert_eq!(replacement("xxx", "x"), (1..3, ""));
    }
}
