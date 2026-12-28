//! Only the accepted suffix enters the buffer. GPUI owns ghost layout and
//! scrolling. The workbench owns the choice, caret checks and undo transaction.
use super::*;
use gpui::{App, EntityId, Keystroke, Modifiers};
use gpui_kit::component::input::{EditorMode, InputModeKind, RopeExt};
use host::{InlineAction, InlineChange, InlineCompletion, InlineToolbar};
use lsp_types::InlayHint;
use std::{cell::RefCell, ops::Range, rc::Rc};

pub(super) mod commands;
pub(super) mod edits;
pub(super) mod snooze;
pub(super) mod tint;

pub(super) use commands::{COMMIT, HIDE, JUMP, NEXT, OTHER, PREVIOUS, WORD};
const BESIDE_LIST: &str = "editor.inlineSuggest.experimental.showOnSuggestConflict";

pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    [host::Preference {
        key: "editor.inlineSuggest.experimental.suppressInlineSuggestions".into(),
        title: "Editor · Inline Suggest: Suppress Inline Suggestions".into(),
        help: "Extensions that don't show grey text at the cursor. Write their ids with commas between them.".into(),
        default: json!(""),
        kind: "string".into(),
        scope: "language-overridable".into(),
        tags: vec!["experimental".into()],
        ..Default::default()
    }]
    .into_iter()
}

#[derive(Default)]
pub(super) struct Inline {
    enabled: bool,
    sequence: u64,
    timer: Option<Task<()>>,
    current: Option<Request>,
    change: Option<edits::Change>,
    /// The change that was there when the same question was asked again.
    again: Option<Rc<InlineChange>>,
    /// Whether one suggestion was accepted after the other.
    in_flow: bool,
    pub(super) tint: Rc<tint::Tint>,
    snooze: snooze::Snooze,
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
    accepting: Option<InlineAction>,
    toolbar: InlineToolbar,
    hovered: bool,
}

impl Request {
    fn matches(&self, doc: &Document, cx: &App) -> bool {
        self.editor == doc.editor
            && doc.version == self.version
            && doc.key() == Some(&self.path)
            && doc.editor.read(cx).cursor() == self.offset
    }
    fn clear(&self, cx: &mut App) {
        self.editor.update(cx, EditorMode::clear_inline_completion);
    }
}

impl Inline {
    /// Whether some extension can have a suggestion.
    pub(super) fn asks(&self) -> bool {
        self.enabled
    }

    /// A number for the next question.
    pub(super) fn number(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    /// The text changed in another way than by accepting suggestions.
    pub(super) fn end_flow(&mut self) {
        self.in_flow = false;
    }

    pub(super) fn toolbar(&self) -> Option<(Entity<EditorState>, u64, usize, usize, &str)> {
        let r = self.current.as_ref()?;
        if r.accepting.is_some() || r.toolbar == InlineToolbar::Never {
            return None;
        }
        let text = &r.items.get(r.index)?.text;
        Some((
            r.editor.clone(),
            r.id,
            r.index,
            r.items.len(),
            text.as_str(),
        ))
    }

    pub(super) fn toolbar_visible(&self) -> bool {
        self.current.as_ref().is_some_and(|r| {
            r.accepting.is_none()
                && !r.items.is_empty()
                && (r.toolbar == InlineToolbar::Always
                    || (r.toolbar == InlineToolbar::OnHover && r.hovered))
        })
    }

    pub(super) fn set_hovered(&mut self, hovered: bool, cx: &mut Context<Workbench>) {
        if let Some(r) = self.current.as_mut()
            && r.toolbar == InlineToolbar::OnHover
            && r.hovered != hovered
        {
            r.hovered = hovered;
            cx.notify();
        }
    }

    /// Whether there is text at the cursor.
    pub(super) fn shown(&self) -> bool {
        let shows = |r: &Request| r.accepting.is_none() && !r.items.is_empty();
        self.current.as_ref().is_some_and(shows)
    }

    /// How wide the space is that the suggestion starts with, if the cursor is
    /// in the space before a line.
    pub(super) fn indent(&self, size: usize, cx: &App) -> Option<usize> {
        let r = self.current.as_ref().filter(|_| self.shown())?;
        let state = r.editor.read(cx);
        let at = state.text().offset_to_point(r.offset);
        let line = state.text().slice_line(at.row).to_string();
        if !line.get(..at.column)?.trim_start().is_empty() {
            return None;
        }
        let first = r.items.get(r.index)?.text.lines().next()?;
        let space = first.chars().take_while(|c| c.is_whitespace());
        let width = space.fold(0, |width, c| match c {
            '\t' => (width / size + 1) * size,
            _ => width + 1,
        });
        (width > 0).then_some(width)
    }

    /// The lines that the suggestions would make, and which one is shown.
    pub(super) fn offers(&self, cx: &App) -> Option<(Vec<String>, usize)> {
        let current = self.current.as_ref();
        let r = current.filter(|r| r.accepting.is_none() && !r.items.is_empty())?;
        let text = r.editor.read(cx).text();
        let row = text.offset_to_point(r.offset).row;
        let before = text.slice(text.line_start_offset(row)..r.offset);
        let line = |item: &InlineCompletion| format!("{before}{}", item.text);
        Some((r.items.iter().map(line).collect(), r.index))
    }

    /// Whether the host is to write what is shown.
    fn is_accepting(&self) -> bool {
        self.change.as_ref().is_some_and(edits::Change::is_accepted)
            || self.current.as_ref().is_some_and(|r| r.accepting.is_some())
    }

    /// Whether text for the cursor can still come.
    pub(super) fn loading(&self) -> bool {
        self.timer.is_some() || self.current.as_ref().is_some_and(|r| r.items.is_empty())
    }

    // Called by the provider with EditorState already borrowed.
    pub(super) fn preview(&self, editor: EntityId, offset: usize) -> Option<&str> {
        let r = self.current.as_ref()?;
        if r.accepting.is_some() || r.editor.entity_id() != editor || r.offset != offset {
            return None;
        }
        Some(&r.items.get(r.index)?.text)
    }
}

impl Workbench {
    fn inline_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let doc = self.asking_editor(window, cx)?;
        Self::ends_line(doc, cx).then_some(doc)
    }

    /// Where a change elsewhere can come, also within a line.
    fn asking_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let doc = self.completion_editor(window, cx)?;
        let state = doc.editor.read(cx);
        (self.list_leaves_room(doc)
            && self.inline_in_snippet(doc)
            && state.selected_range().is_empty())
        .then_some(doc)
    }

    /// Whether a list and grey text can be there together. `incomplete` says
    /// that the list can have more.
    pub(super) fn stays_beside_list(&self, doc: &Document, incomplete: bool) -> bool {
        match self.suggest_setting(doc, BESIDE_LIST).as_str() {
            Some("always") => true,
            Some("whenSuggestListIsIncomplete") => incomplete,
            _ => false,
        }
    }

    fn list_leaves_room(&self, doc: &Document) -> bool {
        let list = &self.completion;
        let incomplete = list.model().is_some_and(|model| model.incomplete);
        list.menu()
            .is_none_or(|menu| !menu.choice && self.stays_beside_list(doc, incomplete))
    }

    /// Whether there is room for grey text behind the cursor.
    pub(super) fn ends_line(doc: &Document, cx: &App) -> bool {
        let state = doc.editor.read(cx);
        // A native preview starts at the caret. Avoid hiding subsequent
        // characters or painting across another visual row.
        let text = state.text();
        let at = state.cursor();
        let line = text.offset_to_point(at).row;
        let tail = at - text.line_start_offset(line);
        text.slice_line(line)
            .slice(tail..)
            .chars()
            .all(char::is_whitespace)
            && state
                .display_map()
                .visible_wrap_row_count_for_buffer_line(line)
                <= 1
    }

    pub(super) fn cancel_inline(&mut self, rejected: bool, cx: &mut Context<Self>) {
        // The Accessible View has the keyboard now and gives it back.
        if !rejected && self.accessible.reads_suggestion() {
            return;
        }
        self.inline.timer = None;
        self.drop_change(rejected, cx);
        if let Some(r) = self.inline.current.take() {
            self.send(
                json!({"type":"dismissInlineCompletions","session":r.id,"rejected":rejected}),
            );
            r.clear(cx);
        }
    }

    /// The host has nothing to accept any more.
    pub(super) fn dismiss_inline_preview(
        &mut self,
        session: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let change = self.inline.change.as_ref().map(|change| change.id);
        if change != Some(session) && self.inline.current.as_ref().map(|r| r.id) != Some(session) {
            return;
        }
        if self.inline.is_accepting() && self.inline.enabled && !self.snoozes_inline() {
            self.request_inline(true, w, cx);
        } else {
            self.cancel_inline(false, cx);
        }
    }

    pub(super) fn refresh_inline(
        &mut self,
        enabled: bool,
        only: Option<String>,
        (follows, moved): (bool, Option<u64>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inline.enabled = enabled;
        // What was just accepted comes first. The host asks for more after it.
        if !follows && self.inline.is_accepting() {
            return;
        }
        let change = self.inline.change.as_ref().map(|c| c.what.clone());
        let again = change.or_else(|| self.inline.again.take());
        if !enabled {
            self.cancel_inline(false, cx);
        } else if follows || only.is_some() {
            // An extension has something new, or there may be more to accept.
            self.inline.in_flow |= follows;
            if !self.snoozes_inline() {
                self.ask_inline(true, only, (follows, moved), window, cx);
            }
        } else if self.inline.change.is_some() {
            self.request_inline(true, window, cx);
        } else if let Some(r) = &self.inline.current {
            // Settings and provider events also cancel queries still in flight.
            self.request_inline(r.automatic, window, cx);
        }
        self.inline.again = again.filter(|_| self.inline.current.is_some());
        self.renew_longer(window, cx);
    }

    /// Asks extensions soon, as after typing.
    pub(super) fn follow_with_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::open_text);
        if let Some((at, version)) = doc.map(|doc| (doc.editor.read(cx).cursor(), doc.version)) {
            self.schedule_inline(at, version, window, cx);
        }
    }

    pub(super) fn schedule_inline(
        &mut self,
        end: usize,
        version: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.inline.enabled || self.snoozes_inline() {
            return;
        }
        self.inline.timer = Some(cx.spawn_in(window, async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let _ = owner.update_here(cx, |wb, window, cx| {
                wb.inline.timer = None;
                if wb
                    .asking_editor(window, cx)
                    .is_some_and(|d| d.version == version && d.editor.read(cx).cursor() == end)
                {
                    wb.request_inline(true, window, cx);
                } else {
                    wb.inline_settled(window, cx);
                }
            });
        }));
    }

    fn request_inline(&mut self, automatic: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_inline(automatic, None, (false, None), window, cx);
    }

    fn ask_inline(
        &mut self,
        automatic: bool,
        only: Option<String>,
        (follows, moved): (bool, Option<u64>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_inline(false, cx);
        if !automatic {
            // The list can stay if there is room for both.
            let listed = self.completion.menu().is_some();
            if !listed || self.asking_editor(window, cx).is_none() {
                self.cancel_completion(cx);
            }
            self.inline.in_flow = true;
        }
        let id = self.inline.number();
        let Some(doc) = self.asking_editor(window, cx) else {
            return;
        };
        let ghost = Self::ends_line(doc, cx);
        let Some(path) = doc.key().filter(|_| self.host.is_some()) else {
            return;
        };
        let version = doc.version;
        let offset = doc.editor.read(cx).cursor();
        let position = doc.current_selection(cx).1;
        self.send(json!({"type":"inlineCompletions","session":id,"path":path,
            "version":version,"position":position,"automatic":automatic,
            "ghost":ghost,"only":only,"follows":follows,"moved":moved}));
        self.inline.current = Some(Request {
            id,
            path: path.to_owned(),
            version,
            offset,
            editor: doc.editor.clone(),
            items: vec![],
            index: 0,
            automatic,
            accepting: None,
            toolbar: Default::default(),
            hovered: false,
        });
    }

    pub(super) fn inline_results(
        &mut self,
        session: u64,
        items: Vec<InlineCompletion>,
        change: Option<InlineChange>,
        toolbar: InlineToolbar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.longer_results(session, &items, window, cx) {
            return;
        }
        let Some(r) = self
            .inline
            .current
            .as_ref()
            .filter(|r| r.id == session && r.items.is_empty())
        else {
            return;
        };
        if let Some(change) = change.filter(|_| items.is_empty()) {
            let Some(request) = self.inline.current.take() else {
                return;
            };
            if self.completion.is_ghost() {
                self.cancel_completion(cx);
            }
            self.show_next_edit(request, change, window, cx);
            self.inline_settled(window, cx);
            return;
        }
        if items.is_empty()
            || !self
                .inline_editor(window, cx)
                .is_some_and(|d| r.matches(d, cx))
        {
            self.cancel_inline(false, cx);
            self.inline_settled(window, cx);
            return;
        }
        if self.completion.is_ghost() {
            self.cancel_completion(cx);
        }
        let r = self.inline.current.as_mut().unwrap();
        r.items = items;
        r.toolbar = toolbar;
        self.clear_ghost(cx);
        self.show_inline(window, cx);
        self.inline_settled(window, cx);
        self.signal_inline(cx);
    }

    /// Tell about a suggestion, unless typing goes on right away.
    fn signal_inline(&self, cx: &mut Context<Self>) {
        let Some(r) = self.inline.current.as_ref() else {
            return;
        };
        let session = r.id;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let _ = this.update(cx, |app, cx| {
                let current = app.inline.current.as_ref();
                let Some(r) = current.filter(|r| r.id == session) else {
                    return;
                };
                let Some(item) = r.items.get(r.index) else {
                    return;
                };
                let text = r.editor.read(cx).text();
                let row = text.offset_to_point(r.offset).row;
                let before = text.slice(text.line_start_offset(row)..r.offset);
                let line = format!("{before}{}", item.text);
                app.suggestion_shown(r.editor.entity_id(), row, line, cx);
            });
        })
        .detach();
    }

    fn show_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tint_current(cx);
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

    fn commit_inline(&mut self, action: InlineAction, cx: &mut Context<Self>) {
        let Some(r) = &mut self.inline.current else {
            return;
        };
        let partial = match action {
            InlineAction::AcceptNextWord => Some("word"),
            InlineAction::AcceptNextLine => Some("line"),
            _ => None,
        };
        r.accepting = Some(action);
        r.clear(cx);
        let event = json!({"type":"acceptInlineCompletion","session":r.id,"index":r.index,"partial":partial});
        self.send(event);
    }

    /// Show one of the suggestions again. An editor drops its grey text when
    /// it loses the keyboard.
    pub(super) fn choose_inline(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.inline.current
            && index < r.items.len()
        {
            r.index = index;
            self.show_inline(w, cx);
        }
    }

    /// Accept the chosen suggestion, although its grey text is still to come.
    pub(super) fn accept_chosen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let fits = self.inline.current.as_ref().is_some_and(|r| {
            let doc = self.inline_editor(w, cx);
            r.accepting.is_none() && doc.is_some_and(|doc| r.matches(doc, cx))
        });
        if fits {
            self.commit_inline(InlineAction::Commit, cx);
        }
    }

    /// Does what a command for the suggestion at the cursor asks for.
    pub(super) fn inline_action(
        &mut self,
        action: InlineAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ghost_action(&action, window, cx) || self.change_action(&action, window, cx) {
            return;
        }
        match action {
            InlineAction::Trigger => return self.request_inline(false, window, cx),
            InlineAction::Hide => return self.cancel_inline(true, cx),
            InlineAction::Jump | InlineAction::CommitAlternativeAction => return,
            _ => {}
        }
        let Some(r) = self.inline.current.as_ref() else {
            return;
        };
        if r.accepting.is_some() || r.items.is_empty() {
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
        if matches!(
            action,
            InlineAction::Commit | InlineAction::AcceptNextWord | InlineAction::AcceptNextLine
        ) {
            if EditorMode::has_inline_completion(r.editor.read(cx)) {
                self.commit_inline(action, cx);
            }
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
        let listed = self.completion.menu().is_some();
        if (listed && !self.inline.shown()) || self.accessible.reads_suggestion() {
            return false;
        }
        // The list has these keys first.
        if listed && matches!(key.key.as_str(), "escape" | "tab") {
            return false;
        }
        let ghost = self.completion.is_ghost();
        if !ghost && !listed && self.change_key(key, window, cx) {
            return true;
        }
        let current = self.inline.current.as_ref();
        if !ghost && current.is_none() {
            if key.key == "escape" && !key.modifiers.modified() {
                self.inline.timer = None;
            }
            return false;
        }
        let shows = |r: &Request| EditorMode::has_inline_completion(r.editor.read(cx));
        let visible = ghost || current.is_some_and(shows);
        if key.key == "escape" && !key.modifiers.modified() {
            if ghost {
                self.cancel_completion(cx);
            }
            self.cancel_inline(true, cx);
            return visible;
        }
        if !visible {
            return false;
        }
        let action = match key.key.as_str() {
            "tab" if !key.modifiers.modified() && !self.tab_focus.on => InlineAction::Commit,
            "right" if key.modifiers == Modifiers::secondary_key(cx) => {
                InlineAction::AcceptNextWord
            }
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
        remaining: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if (self.inline.change.as_ref()).is_some_and(|change| change.id == edit.session) {
            return self.take_next_edit(edit, window, cx);
        }
        let Some(mut r) = self
            .inline
            .current
            .take_if(|r| r.id == edit.session && r.accepting.is_some())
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
        let Some(inserted) = text
            .strip_prefix(before)
            .and_then(|s| s.strip_suffix(after))
        else {
            return false;
        };
        let preview = &r.items[r.index].text;
        if inserted.is_empty()
            || preview.strip_prefix(inserted) != Some(remaining.as_deref().unwrap_or_default())
        {
            return false;
        }
        if remaining.is_some()
            && (matches!(r.accepting, Some(InlineAction::Commit)) || !edit.tabstops.is_empty())
        {
            return false;
        }
        let is_done = self.insert_suggestion_eol(
            text,
            Some(edit.position),
            edit.tabstops,
            &edit.spans,
            None,
            window,
            cx,
        );
        if !is_done {
            return false;
        }
        // The document snapshot precedes the ACK. Keep the original session
        // and only the unaccepted tail, so the provider retains its command.
        if let Some(text) = remaining.filter(|s| !s.is_empty()) {
            if let Some(doc) = self.inline_editor(window, cx) {
                r.version = doc.version;
                r.offset = doc.editor.read(cx).cursor();
                r.items = vec![InlineCompletion { text }];
                r.index = 0;
                r.accepting = None;
                r.hovered = false;
                self.inline.current = Some(r);
                self.show_inline(window, cx);
            } else {
                self.send(
                    json!({"type":"dismissInlineCompletions","session":r.id,"rejected":false}),
                );
            }
        }
        true
    }
}
