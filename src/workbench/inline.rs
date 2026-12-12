//! Only the accepted suffix enters the buffer. GPUI owns ghost layout and
//! scrolling. The workbench owns the choice, caret checks and undo transaction.
use super::*;
use gpui::{App, EntityId, Keystroke, Modifiers};
use gpui_kit::component::input::{EditorMode, InputModeKind, RopeExt};
use host::{InlineAction, InlineCompletion};

#[derive(Default)]
pub(super) struct Inline {
    enabled: bool,
    sequence: u64,
    timer: Option<Task<()>>,
    current: Option<Request>,
}

struct Request {
    id: u64,
    path: PathBuf,
    version: u64,
    editor: Entity<EditorState>,
    offset: usize,
    index: usize,
    items: Vec<InlineCompletion>,
    automatic: bool,
    accepting: bool,
}

impl Request {
    fn matches(&self, doc: &Document, cx: &App) -> bool {
        self.editor == doc.editor
            && doc.version == self.version
            && doc.path.as_ref() == Some(&self.path)
            && doc.editor.read(cx).cursor() == self.offset
    }
    fn clear(&self, cx: &mut App) {
        self.editor.update(cx, EditorMode::clear_inline_completion);
    }
}

impl Inline {
    // Called by the provider with EditorState already borrowed.
    pub(super) fn preview(&self, editor: EntityId, offset: usize) -> Option<&str> {
        let r = self.current.as_ref()?;
        if r.accepting || r.editor.entity_id() != editor || r.offset != offset {
            return None;
        }
        Some(&r.items.get(r.index)?.text)
    }
}

impl Workbench {
    fn inline_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let doc = self.completion_editor(window, cx)?;
        let state = doc.editor.read(cx);
        if self.completion.menu().is_some()
            || doc.snippet.is_some()
            || !state.selected_range().is_empty()
        {
            return None;
        }
        // A native preview starts at the caret. Avoid hiding subsequent
        // characters or painting across another visual row.
        let text = state.text();
        let at = state.cursor();
        let line = text.offset_to_point(at).row;
        let tail = at - text.line_start_offset(line);
        if !text
            .slice_line(line)
            .slice(tail..)
            .chars()
            .all(char::is_whitespace)
            || state
                .display_map()
                .visible_wrap_row_count_for_buffer_line(line)
                > 1
        {
            return None;
        }
        Some(doc)
    }

    pub(super) fn cancel_inline(&mut self, rejected: bool, cx: &mut Context<Self>) {
        self.inline.timer = None;
        if let Some(r) = self.inline.current.take() {
            self.send(
                json!({"type":"dismissInlineCompletions","session":r.id,"rejected":rejected}),
            );
            r.clear(cx);
        }
    }

    pub(super) fn refresh_inline(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inline.enabled = enabled;
        if !enabled {
            self.cancel_inline(false, cx);
        } else if let Some(r) = self.inline.current.as_ref().filter(|r| !r.accepting) {
            // Settings and provider events also cancel queries still in flight.
            self.request_inline(r.automatic, window, cx);
        }
    }

    pub(super) fn schedule_inline(
        &mut self,
        end: usize,
        version: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.inline.enabled {
            return;
        }
        self.inline.timer = Some(cx.spawn_in(window, async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = owner.update_in(cx, |wb, window, cx| {
                if wb
                    .inline_editor(window, cx)
                    .is_some_and(|d| d.version == version && d.editor.read(cx).cursor() == end)
                {
                    wb.request_inline(true, window, cx);
                }
            });
        }));
    }

    fn request_inline(&mut self, automatic: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_inline(false, cx);
        if !automatic {
            self.cancel_completion(cx);
        }
        self.inline.sequence += 1;
        let id = self.inline.sequence;
        let Some(doc) = self.inline_editor(window, cx) else {
            return;
        };
        let Some(path) = doc.path.as_ref().filter(|_| self.host.is_some()) else {
            return;
        };
        let version = doc.version;
        let offset = doc.editor.read(cx).cursor();
        let position = doc.current_selection(cx).1;
        self.send(json!({"type":"inlineCompletions","session":id,"path":path,
            "version":version,"position":position,"automatic":automatic}));
        self.inline.current = Some(Request {
            id,
            path: path.clone(),
            version,
            offset,
            editor: doc.editor.clone(),
            items: vec![],
            index: 0,
            automatic,
            accepting: false,
        });
    }

    pub(super) fn inline_results(
        &mut self,
        session: u64,
        items: Vec<InlineCompletion>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self
            .inline
            .current
            .as_ref()
            .filter(|r| r.id == session && r.items.is_empty())
        else {
            return;
        };
        if items.is_empty()
            || !self
                .inline_editor(window, cx)
                .is_some_and(|d| r.matches(d, cx))
        {
            self.cancel_inline(false, cx);
            return;
        }
        self.inline.current.as_mut().unwrap().items = items;
        self.show_inline(window, cx);
    }

    fn show_inline(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.inline.current.as_ref() else {
            return;
        };
        // Ask GPUI's completion provider for the selected alternative again.
        // An empty typed span schedules layout without a buffer mutation.
        r.editor.update(cx, |s, cx| {
            EditorMode::on_text_typed(s, &(r.offset..r.offset), "", window, cx)
        });
        self.send(json!({"type":"shownInlineCompletion","session":r.id,"index":r.index}));
    }

    pub(super) fn inline_action(
        &mut self,
        action: InlineAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            InlineAction::Trigger => return self.request_inline(false, window, cx),
            InlineAction::Hide => return self.cancel_inline(true, cx),
            _ => {}
        }
        let Some(r) = self.inline.current.as_ref() else {
            return;
        };
        if r.accepting || r.items.is_empty() {
            return;
        }
        if !self
            .inline_editor(window, cx)
            .is_some_and(|d| r.matches(d, cx))
        {
            self.cancel_inline(false, cx);
            return;
        }
        let r = self.inline.current.as_mut().unwrap();
        if matches!(action, InlineAction::Commit) {
            if !EditorMode::has_inline_completion(r.editor.read(cx)) {
                return;
            }
            r.accepting = true;
            r.clear(cx);
            let event = json!({"type":"acceptInlineCompletion","session":r.id,"index":r.index});
            self.send(event);
        } else {
            let n = r.items.len();
            let delta = if matches!(action, InlineAction::ShowNext) {
                1
            } else {
                n - 1
            };
            r.index = (r.index + delta) % n;
            self.show_inline(window, cx);
        }
    }

    pub(super) fn inline_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.completion.menu().is_some() {
            return false;
        }
        let Some(r) = self.inline.current.as_ref() else {
            if key.key == "escape" && !key.modifiers.modified() {
                self.inline.timer = None;
            }
            return false;
        };
        let visible = EditorMode::has_inline_completion(r.editor.read(cx));
        if key.key == "escape" && !key.modifiers.modified() {
            self.cancel_inline(true, cx);
            return visible;
        }
        if !visible {
            return false;
        }
        let action = match key.key.as_str() {
            "tab" if !key.modifiers.modified() => InlineAction::Commit,
            "]" if key.modifiers == Modifiers::alt() => InlineAction::ShowNext,
            "[" if key.modifiers == Modifiers::alt() => InlineAction::ShowPrevious,
            _ => return false,
        };
        self.inline_action(action, window, cx);
        true
    }

    pub(super) fn apply_inline(
        &mut self,
        edit: host::CompletionEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(r) = self
            .inline
            .current
            .take_if(|r| r.id == edit.session && r.accepting)
        else {
            return false;
        };
        let Some(doc) = self.inline_editor(window, cx) else {
            return false;
        };
        if r.version != edit.version || r.path != edit.path || !r.matches(doc, cx) {
            return false;
        }
        let text = edit.text.replace("\r\n", "\n");
        let (before, after) = doc.text.split_at(r.offset);
        if text
            .strip_prefix(before)
            .and_then(|rest| rest.strip_suffix(after))
            != Some(&r.items[r.index].text)
        {
            return false;
        }
        self.insert_suggestion(text, Some(edit.position), edit.tabstops, window, cx)
    }
}
