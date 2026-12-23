//! A suggestion belongs to one editor snapshot. Only an explicit choice can
//! authorize the host to replace text, even if two requests use the same caret.
use super::*;
use document::snippets::{Snippet, Tabstop};
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{CompletionProvider, Rope};
use lsp_types::{
    CompletionContext, CompletionResponse, InlineCompletionContext, InlineCompletionItem,
    InlineCompletionResponse,
};
use std::{cell::Cell, ops::Range, rc::Rc};

// This hook runs only on text input. Silent edits (paste, undo, host updates)
// bypass it. Keep the trigger until Change has published the new document.
pub(super) struct Typing {
    last: Cell<Option<(usize, char)>>,
    // The caret is reported before the text. This is where it came from.
    before: std::cell::RefCell<Option<document::Before>>,
    owner: WeakEntity<Workbench>,
    editor: EntityId,
}

impl CompletionProvider for Typing {
    fn is_completion_trigger(&self, start: usize, text: &str, _: &mut App) -> bool {
        self.last.set(
            text.chars()
                .next()
                .filter(|ch| ch.len_utf8() == text.len() && !ch.is_control())
                .map(|ch| (start + text.len(), ch)),
        );
        // Workbench owns the popup and resolves items through the host.
        false
    }

    // The workbench has already debounced the request and checked its
    // version. GPUI asks for the selected suffix again when we cycle items.
    fn inline_completion_debounce(&self) -> Duration {
        Duration::ZERO
    }

    fn inline_completion(
        &self,
        _: &Rope,
        offset: usize,
        _: InlineCompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<InlineCompletionResponse>> {
        let text = self
            .owner
            .read_with(cx, |wb, _| {
                wb.inline.preview(self.editor, offset).map(str::to_owned)
            })
            .ok()
            .flatten();
        let items = text
            .into_iter()
            .map(|insert_text| InlineCompletionItem {
                insert_text,
                filter_text: None,
                range: None,
                command: None,
                insert_text_format: None,
            })
            .collect();
        Task::ready(Ok(InlineCompletionResponse::Array(items)))
    }

    fn completions(
        &self,
        _: &Rope,
        _: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        Task::ready(Ok(CompletionResponse::Array(Vec::new())))
    }
}

impl Typing {
    pub(super) fn attach(editor: &Entity<EditorState>, cx: &mut Context<Workbench>) -> Rc<Self> {
        let typing = Rc::new(Self {
            last: Cell::new(None),
            before: Default::default(),
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
        });
        editor.update(cx, |state, _| {
            state.lsp_mut().completion_provider = Some(typing.clone())
        });
        typing
    }

    pub(super) fn take(&self) -> Option<(usize, char)> {
        self.last.take()
    }

    /// Whether a typed character has not reached the document yet.
    pub(super) fn pending(&self) -> bool {
        self.last.get().is_some()
    }

    /// Call this before the selections of a document change.
    pub(super) fn keep(&self, before: impl FnOnce() -> document::Before) {
        let mut kept = self.before.borrow_mut();
        if self.pending() && kept.is_none() {
            *kept = Some(before());
        }
    }

    /// The document as it was, if that is not its current state.
    pub(super) fn before(&self) -> Option<document::Before> {
        self.before.take()
    }
}

pub(super) struct Menu {
    pub session: u64,
    pub items: Vec<host::Completion>,
    pub selected: usize,
    pub scroll: UniformListScrollHandle,
    pub snippet_choice: bool,
}

#[derive(Default)]
pub(super) struct Completions {
    next: u64,
    current: Option<Request>,
    timer: Option<Task<()>>,
    transform_timer: Option<(u64, Task<()>)>,
}

enum Phase {
    Loading,
    Choosing(Menu),
    Resolving,
}

impl Completions {
    fn is_choice(&self) -> bool {
        self.menu().is_some_and(|menu| menu.snippet_choice)
    }

    pub(super) fn menu(&self) -> Option<&Menu> {
        match &self.current.as_ref()?.phase {
            Phase::Choosing(menu) => Some(menu),
            _ => None,
        }
    }
}

struct Request {
    session: u64,
    path: PathBuf,
    version: u64,
    selection: (Pos, Pos),
    automatic: bool,
    phase: Phase,
}

impl Request {
    fn matches(&self, doc: &Document, cx: &App) -> bool {
        doc.version == self.version
            && doc.path.as_ref() == Some(&self.path)
            && doc.current_selection(cx) == self.selection
    }
}

impl Workbench {
    pub(super) fn completion_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let Tab::Doc(doc) = self.tabs.get(self.active)? else {
            return None;
        };
        let state = doc.editor.read(cx);
        (self.picker.is_none()
            && doc.editor.focus_handle(cx).is_focused(window)
            && state.is_editable()
            && !state.is_composing()
            && (self.completion.is_choice() || state.selections().len() == 1))
            .then_some(doc)
    }

    pub(super) fn typed(
        &mut self,
        end: usize,
        ch: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.completion_editor(window, cx) else {
            return;
        };
        if self.host.is_none()
            || doc.snippet.is_some()
            || doc.path.is_none()
            || doc.editor.read(cx).selected_range() != (end..end)
        {
            return;
        }
        let version = doc.version;
        if matches!(ch, '>' | '/' | '=')
            && doc.language() == "html"
            && self.builtin_languages().html
        {
            self.send(
                json!({"type":"language","feature":"htmlAutoInsert","path":doc.path,
                "version":version,"position":doc.current_selection(cx).1,"character":ch}),
            );
        }
        if self
            .settings
            .at(doc.path.as_deref(), "editor.formatOnType", doc.language())
            == true
        {
            self.send(
                json!({"type":"language","feature":"formatOnType","path":doc.path,
                "version":version,"position":doc.current_selection(cx).1,"character":ch}),
            );
        }
        self.schedule_inline(end, version, window, cx);
        // A new line offers no suggestions until something is typed on it.
        if ch == '\n' {
            return;
        }
        self.completion.timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if let Some(doc) = app.completion_editor(window, cx)
                    && doc.version == version
                    && doc.editor.read(cx).selected_range() == (end..end)
                {
                    app.request_completion(Some(ch), window, cx);
                }
            });
        }));
    }

    pub(super) fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_inline(false, cx);
        if !self.show_snippet_choices(window, cx) {
            self.request_completion(None, window, cx);
        }
    }

    // Choices belong to the current snippet, even when several cursors
    // are editing the same field. They need no extension provider request.
    fn show_snippet_choices(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(Tab::Doc(doc)) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(snippet) = &doc.snippet else {
            return false;
        };
        let (Some(choices), Some(path)) = (snippet.choices(), doc.path.clone()) else {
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
        let items = choices
            .iter()
            .map(|value| host::Completion {
                label: value.clone(),
                kind: Some(13),
                detail: None,
            })
            .collect();
        let version = doc.version;
        let selection = doc.current_selection(cx);
        self.cancel_completion(cx);
        self.completion.next += 1;
        let session = self.completion.next;
        let scroll = UniformListScrollHandle::default();
        scroll.scroll_to_item(selected, ScrollStrategy::Nearest);
        self.completion.current = Some(Request {
            session,
            path,
            version,
            selection,
            automatic: false,
            phase: Phase::Choosing(Menu {
                session,
                items,
                selected,
                scroll,
                snippet_choice: true,
            }),
        });
        cx.notify();
        true
    }

    fn request_completion(
        &mut self,
        trigger: Option<char>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            return;
        }
        self.cancel_completion(cx);
        self.completion.next += 1;
        let session = self.completion.next;
        let Some(doc) = self.completion_editor(window, cx) else {
            return;
        };
        let Some(path) = doc.path.as_ref().filter(|_| self.host.is_some()) else {
            self.message(
                "info",
                "Open a saved document and load a completion provider first.",
                cx,
            );
            return;
        };
        let (anchor, position) = doc.current_selection(cx);
        let version = doc.version;
        self.send(json!({"type":"complete","session":session,"path":path,
            "version":version,"anchor":anchor,"position":position,
            "automatic":trigger.is_some(),"triggerCharacter":trigger}));
        self.completion.current = Some(Request {
            session,
            path: path.clone(),
            version,
            selection: (anchor, position),
            automatic: trigger.is_some(),
            phase: Phase::Loading,
        });
    }

    pub(super) fn cancel_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let timer = self.completion.timer.take().is_some();
        let Some(request) = self.completion.current.take() else {
            return timer;
        };
        if !matches!(&request.phase, Phase::Choosing(menu) if menu.snippet_choice) {
            self.send(json!({"type":"dismissCompletion", "session":request.session}));
        }
        if matches!(request.phase, Phase::Choosing(_)) {
            cx.notify();
        }
        true
    }

    pub(super) fn suggestions(
        &mut self,
        list: host::CompletionList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host::CompletionList {
            session,
            path,
            version,
            items,
            preferred,
        } = list;
        let Some(request) = &self.completion.current else {
            return;
        };
        if request.session != session || !matches!(request.phase, Phase::Loading) {
            return;
        }
        if request.path != path
            || request.version != version
            || !self
                .completion_editor(window, cx)
                .is_some_and(|doc| request.matches(doc, cx))
        {
            self.cancel_completion(cx);
        } else if items.is_empty() {
            let automatic = request.automatic;
            self.completion.current = None;
            if !automatic {
                self.message("info", "No suggestions.", cx);
            }
        } else {
            self.cancel_inline(false, cx);
            let selected = if preferred < items.len() {
                preferred
            } else {
                0
            };
            let scroll = UniformListScrollHandle::default();
            scroll.scroll_to_item(selected, ScrollStrategy::Nearest);
            self.completion.current.as_mut().unwrap().phase = Phase::Choosing(Menu {
                session,
                items,
                selected,
                scroll,
                snippet_choice: false,
            });
            cx.notify();
        }
    }

    pub(super) fn completion_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Shift+Tab still navigates backwards inside a snippet choice.
        let alternative = key.modifiers == gpui::Modifiers::shift()
            && matches!(key.key.as_str(), "enter" | "tab")
            && !self.completion.is_choice();
        if (key.modifiers.modified() && !alternative)
            || self.completion_editor(window, cx).is_none()
        {
            return false;
        }
        if key.key == "escape" {
            // A hidden completion debounce must not swallow Escape while
            // parameter hints are the only visible popup.
            let menu = self.completion.menu().is_some();
            return self.cancel_completion(cx) && (menu || self.signatures.visible.is_none());
        }
        let Some(Request {
            phase: Phase::Choosing(menu),
            ..
        }) = self.completion.current.as_mut()
        else {
            return false;
        };
        let count = menu.items.len();
        let ix = menu.selected;
        match key.key.as_str() {
            "up" => menu.selected = (ix + count - 1) % count,
            "down" => menu.selected = (ix + 1) % count,
            "pageup" => menu.selected = ix.saturating_sub(8),
            "pagedown" => menu.selected = (ix + 8).min(count - 1),
            "enter" | "tab" => {
                let session = menu.session;
                self.choose_completion(session, ix, alternative, window, cx);
                return true;
            }
            _ => return false,
        }
        menu.scroll
            .scroll_to_item(menu.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    pub(super) fn choose_completion(
        &mut self,
        session: u64,
        index: usize,
        alternative: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = &self.completion.current else {
            return;
        };
        if request.session != session
            || !matches!(&request.phase, Phase::Choosing(menu) if index < menu.items.len())
        {
            return;
        }
        let Some(doc) = self
            .completion_editor(window, cx)
            .filter(|doc| request.matches(doc, cx))
        else {
            self.cancel_completion(cx);
            return;
        };
        if self.completion.is_choice() {
            let editor = doc.editor.clone();
            let choice = doc.snippet.as_ref().and_then(|snippet| {
                if !snippet.contains(&editor.read(cx).selections()) {
                    return None;
                }
                let value = snippet.choices()?.get(index)?;
                let changed = snippet.needs_replacement(&doc.text, value);
                Some((snippet.selections(), value.clone(), changed))
            });
            self.cancel_completion(cx);
            let Some((selections, value, changed)) = choice else {
                return;
            };
            if changed {
                editor.update(cx, |state, cx| {
                    state.set_selections(selections, cx);
                    state.replace(value, window, cx);
                });
            }
            // InputEditsEvent rebases the following tab stops before moving.
            cx.defer_in(window, move |app, window, cx| {
                if app.editor_index(&editor) == Some(app.active) {
                    app.advance_snippet(false, window, cx);
                }
            });
            return;
        }
        self.completion.current.as_mut().unwrap().phase = Phase::Resolving;
        self.send(json!({"type":"acceptCompletion","session":session,"index":index,"alternative":alternative}));
        cx.notify();
    }

    pub(super) fn apply_completion(
        &mut self,
        edit: host::CompletionEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(request) = self
            .completion
            .current
            .take_if(|r| r.session == edit.session && matches!(r.phase, Phase::Resolving))
        else {
            return false;
        };
        let Some(doc) = self.completion_editor(window, cx) else {
            return false;
        };
        if request.path != edit.path || request.version != edit.version || !request.matches(doc, cx)
        {
            return false;
        }
        self.insert_suggestion(edit.text, Some(edit.position), edit.tabstops, window, cx)
    }

    pub(super) fn insert_suggestion(
        &mut self,
        text: String,
        position: Option<Pos>,
        stops: Vec<Tabstop>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.insert_suggestion_eol(text, position, stops, None, window, cx)
    }

    pub(super) fn insert_suggestion_eol(
        &mut self,
        text: String,
        position: Option<Pos>,
        stops: Vec<Tabstop>,
        crlf: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.len() > 16 * 1024 * 1024 || text.contains('\0') {
            return false;
        }
        let text = text.replace("\r\n", "\n");
        let snippet = Snippet::new(&text, stops);
        self.apply_snippet_text(text, position, snippet, crlf, window, cx)
    }

    fn apply_snippet_text(
        &mut self,
        text: String,
        position: Option<Pos>,
        snippet: Option<Snippet>,
        crlf: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.cancel_inline(false, cx);
        self.cancel_completion(cx);
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let changed = doc.text.as_ref() != text;
        let selections = if let Some(snippet) = &snippet {
            snippet.selections()
        } else if let Some(position) = position {
            let Some(caret) = caret_offset(&text, position) else {
                return false;
            };
            vec![(caret..caret, false)]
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
        doc.snippet = None;
        doc.editor.update(cx, |state, cx| {
            if changed {
                // One atomic replacement keeps additional edits and insertion
                // together in undo without resetting scroll to the top.
                let (range, insert) = replacement(&doc.text, &text);
                state.set_selected_range(range, cx);
                state.replace(insert.to_owned(), window, cx);
            }
            state.set_selections(selections, cx);
        });
        // Track only subsequent edits, after GPUI has delivered the insertion.
        if let Some(snippet) = snippet.filter(|s| !s.is_final()) {
            let editor = doc.editor.clone();
            cx.defer_in(window, move |app, window, cx| {
                if let Some(ix) = app.editor_index(&editor)
                    && let Some(doc) = app.tabs[ix].doc_mut()
                    && snippet.contains(&editor.read(cx).selections())
                {
                    doc.snippet = Some(snippet);
                    if ix == app.active {
                        app.show_snippet_choices(window, cx);
                    }
                }
            });
        }
        // Publish both text and selection before acknowledging the edit.
        if changed {
            self.changed_with_eol(self.active, crlf, window, cx);
        } else {
            doc.capture_selections(cx);
            let event = doc.selection_event("command");
            self.send(event);
        }
        true
    }

    pub(super) fn snippet_key(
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
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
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

    fn advance_snippet(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.completion.next + 1;
        if let Some(host) = &self.host
            && let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active)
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
                    let _ = this.update_in(cx, |app, window, cx| {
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

    pub(super) fn finish_snippet_transform(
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
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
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
            self.apply_snippet_text(text, None, snippet, None, window, cx);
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
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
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
            cx.defer_in(window, move |app, window, cx| {
                if app.editor_index(&editor) == Some(app.active) {
                    app.show_snippet_choices(window, cx);
                }
            });
        }
    }
}

fn caret_offset(text: &str, position: Pos) -> Option<usize> {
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

fn replacement<'a>(before: &str, after: &'a str) -> (Range<usize>, &'a str) {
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
