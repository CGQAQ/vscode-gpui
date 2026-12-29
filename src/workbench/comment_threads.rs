//! Workbench state for extension-owned review threads. The host retains
//! original comments, extension commands and argument processors.
mod commands;
pub(super) mod floating;
pub(super) mod list;
mod places;
mod ranges;
use super::*;
use crate::workbench::locale::Hint;
use gpui::{App, EntityId, Keystroke, ScrollHandle};
use gpui_kit::component::input::{RopeExt, TextareaState};
use host::review_comments::{Command, Controller, Key, Range, Snapshot, Thread};

pub(super) use commands::*;
pub(super) use list::{Memory, Pick, Row, file_name};
pub(super) use ranges::{NEXT_COMMENTED, NEXT_RANGE, PREVIOUS_COMMENTED, PREVIOUS_RANGE};

pub(super) type Form = (u64, u64, Option<u64>);
/// How high the comments of a thread get before they scroll.
const LIMIT: f32 = 260.;

pub(super) struct State {
    pub data: Snapshot,
    pub focused: Option<Key>,
    pub forms: BTreeMap<Form, Entity<TextareaState>>,
    pub scroll: BTreeMap<Key, ScrollHandle>,
    pub selected: Option<u64>,
    sequence: u64,
    submitted: BTreeMap<Form, (u64, SharedString)>,
    pub opened: bool,
    /// What the user chose for this window, and the setting at that time.
    shown: Option<(bool, bool)>,
    /// Zen Mode starts without comments.
    pub in_zen: bool,
    /// How high the comments of a thread are, as last drawn.
    heights: BTreeMap<Key, f32>,
    pub floating: floating::Store,
    /// Pictures of authors and reactions that were loaded.
    pub pictures: BTreeMap<u64, SharedString>,
    /// The comment that shows all reactions to choose from.
    pub picking: Option<(Key, u64)>,
    pub memory: Memory,
    pub list: list::List,
    pub query: Entity<InputState>,
    pub focus: FocusHandle,
    pub list_scroll: UniformListScrollHandle,
}

#[derive(Clone)]
pub(super) enum Action {
    Title(String),
    Submit(String),
    Reaction(usize),
    /// Show all reactions, or only those that somebody chose.
    Reactions,
    /// Collapse, but ask before text is lost.
    Hide,
    Collapse(bool),
    Discard,
    Move,
    Reveal,
    Active,
}

impl State {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).hint("Filter (e.g. text, author)", w, cx));
        cx.subscribe_here(&query, w, |app, field, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = field.read(cx).value().to_string();
                app.note_search(page_searches::Field::Comments, text.clone(), cx);
                app.comments.memory.filter = text;
                app.refresh_comment_list();
                cx.notify();
            }
        })
        .detach();
        Self {
            data: Default::default(),
            focused: None,
            forms: Default::default(),
            scroll: Default::default(),
            selected: None,
            sequence: 0,
            submitted: Default::default(),
            opened: false,
            shown: None,
            in_zen: false,
            heights: Default::default(),
            floating: Default::default(),
            pictures: Default::default(),
            picking: None,
            memory: Default::default(),
            list: Default::default(),
            query,
            focus: cx.focus_handle().tab_stop(true),
            list_scroll: Default::default(),
        }
    }

    pub fn thread(&self, key: Key) -> Option<&Thread> {
        self.data.threads.iter().find(|t| t.key() == key)
    }

    pub fn focused_input(&self, window: &Window, cx: &App) -> Option<Form> {
        self.forms
            .iter()
            .find_map(|(k, v)| v.focus_handle(cx).is_focused(window).then_some(*k))
    }
}

// Ranges may cover only part of a line. Keep a zero-width intersection
// (e.g. a provider advertising column 0) and never widen the allowed span.
fn intersection(a: Range, b: Range) -> Option<Range> {
    let (l, c) = (a[0], a[1]).max((b[0], b[1]));
    let (r, d) = (a[2], a[3]).min((b[2], b[3]));
    ((l, c) <= (r, d)).then_some([l, c, r, d])
}

fn allowed(ranges: &[Range], selection: Range, line: usize) -> Option<Range> {
    let mut candidates = ranges.iter().filter(|r| r[0] <= line && line <= r[2]);
    candidates
        .clone()
        .find_map(|r| intersection(*r, selection))
        .or_else(|| {
            // A caret on the right line outside the permitted columns.
            if selection[..2] != selection[2..] {
                return None;
            }
            let r = candidates.next()?;
            let pos = if selection[..2] < r[..2] {
                [r[0], r[1]]
            } else {
                [r[2], r[3]]
            };
            Some([pos[0], pos[1], pos[0], pos[1]])
        })
}

/// The part of a selection that a comment can be about. It can begin before
/// the lines that take comments.
fn within(ranges: &[Range], selection: Range) -> Option<Range> {
    allowed(ranges, selection, selection[0])
        .or_else(|| (ranges.iter()).find_map(|range| intersection(*range, selection)))
}

fn form_actions(thread: &Thread, comment: Option<u64>) -> &[Command] {
    match comment {
        Some(id) => thread
            .comments
            .iter()
            .find(|c| c.id == id && c.editing)
            .map_or(&[], |c| c.edit_actions.as_slice()),
        None if thread.can_reply => &thread.reply_actions,
        _ => &[],
    }
}

impl Workbench {
    pub(super) fn current_thread(&self, t: &Thread) -> bool {
        self.reviewed(self.active) == Some(t.text())
    }

    fn comment_resource(&self) -> Option<&str> {
        let place = self.comments.data.place(self.reviewed(self.active)?);
        place.map(|(uri, _)| uri)
    }

    /// The controllers with what they allow in the active editor.
    fn commenting_here(&self) -> &[Controller] {
        let text = self.reviewed(self.active);
        let place = text.and_then(|text| self.comments.data.place(text));
        place.map_or(&[], |(_, controllers)| controllers)
    }

    fn comment_selection(&self, cx: &App) -> Option<Range> {
        let editor = self.review_editor()?.read(cx);
        let (a, b) = document::selections(editor).0;
        let (a, b) = (a.min(b), a.max(b));
        Some([a.line, a.character, b.line, b.character])
    }

    pub(super) fn can_comment(&self, file: bool, cx: &App) -> bool {
        if !self.commenting() {
            return false;
        }
        let selection = self.comment_selection(cx);
        self.commenting_here().iter().any(|c| {
            if file {
                c.file_comments
            } else {
                selection.is_some_and(|s| within(&c.ranges, s).is_some())
            }
        })
    }

    pub(super) fn review_gutter_rows(
        &self,
        editor: &Entity<EditorState>,
        _: &App,
    ) -> Option<view::comment_gutter::GutterRows> {
        let text = self.text_with_reviews(editor)?;
        let data = &self.comments.data;
        let threads = data.threads.iter().filter(|t| t.text() == text);
        let rows: Vec<_> = threads.map(Thread::line).collect();
        let place = data.place(text);
        let controllers = place.map_or(&[][..], |(_, controllers)| controllers);
        let ranges = controllers.iter().flat_map(|p| p.ranges.iter());
        let ranges: Vec<_> = ranges.map(|r| r[0]..=r[2]).collect();
        (!rows.is_empty() || !ranges.is_empty()).then_some((ranges, rows))
    }

    /// The height of the comments is known once they were drawn.
    pub(super) fn measured_comments(&mut self, found: Vec<(Key, f32)>, cx: &mut Context<Self>) {
        for (key, height) in found {
            let known = self.comments.heights.insert(key, height);
            if known.is_none_or(|known| (known - height).abs() >= 1.) {
                cx.notify();
            }
        }
    }

    // Reserve the same number of rows for prepaint and the editor display
    // map.
    pub(super) fn review_rows(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Vec<(usize, usize, &Thread)> {
        if self.comments_float(editor, cx) {
            return vec![];
        }
        let state = editor.read(cx);
        let height = state.line_height().map_or(20., f32::from).max(1.);
        (self.open_reviews(editor, cx).into_iter())
            .map(|(line, px, thread)| (line, (px / height).ceil().max(3.) as usize, thread))
            .collect()
    }

    /// The open discussions of an editor, and how many pixels each takes.
    pub(super) fn open_reviews(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Vec<(usize, f32, &Thread)> {
        let Some(text) = self.text_with_reviews(editor) else {
            return vec![];
        };
        let threads = &self.comments.data.threads;
        let threads = threads.iter().filter(|t| t.expanded && t.text() == text);
        let threads: Vec<_> = threads.collect();
        if threads.is_empty() || !self.holds_reviews(editor, text) {
            return vec![];
        }
        let count = editor.read(cx).text().lines_len();
        let threads = threads.into_iter().filter(|t| t.line() < count);
        let rows = threads.map(|t| (t.line(), self.review_height(t), t));
        let mut rows: Vec<_> = rows.collect();
        rows.sort_by_key(|r| r.0);
        rows
    }

    /// How many pixels an open discussion takes.
    pub(super) fn review_height(&self, thread: &Thread) -> f32 {
        let reply = !thread.reply_actions.is_empty();
        let editing = thread.comments.iter().any(|c| c.editing);
        let guess = 74 * thread.comments.len() + 58 * usize::from(editing);
        let known = self.comments.heights.get(&thread.key());
        let mut notes = known.copied().unwrap_or(guess as f32);
        // Long discussions scroll inside their own widget.
        if self.settings.get("comments.maxHeight", "") != false {
            notes = notes.min(LIMIT);
        }
        (40 + 74 * usize::from(reply)) as f32 + notes
    }

    pub(super) fn comment_blocks(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Vec<(usize, usize)> {
        let mut blocks: Vec<(usize, usize)> = vec![];
        for (line, height, _) in self.review_rows(editor, cx) {
            if let Some((last, rows)) = blocks.last_mut()
                && *last == line
            {
                *rows += height;
            } else {
                blocks.push((line, height));
            }
        }
        // The peek of a test comes below the comments of its line.
        if let Some((line, rows)) = self.test_peek_rows(editor, cx) {
            match blocks.binary_search_by_key(&line, |block| block.0) {
                Ok(ix) => blocks[ix].1 += rows,
                Err(ix) => blocks.insert(ix, (line, rows)),
            }
        }
        blocks
    }

    pub(super) fn receive_comments(
        &mut self,
        mut data: Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reveal = data.reveal.take();
        let hide = data.hide.take();
        let old_input = self.comments.focused_input(window, cx);
        let first = self.comments.data.resource != data.resource;
        let previous = std::mem::replace(&mut self.comments.data, data);
        // A resolve transition collapses the discussion once. A later
        // explicit reveal must be able to reopen that resolved thread.
        if self.settings.get("comments.collapseOnResolve", "") != false {
            let unresolved: std::collections::BTreeSet<_> = previous
                .threads
                .iter()
                .filter(|t| t.expanded && !t.resolved)
                .map(Thread::key)
                .collect();
            for t in &self.comments.data.threads {
                if t.resolved
                    && t.expanded
                    && unresolved.contains(&t.key())
                    && reveal
                        .as_ref()
                        .is_none_or(|r| (r.controller, r.handle) != t.key())
                {
                    self.send(json!({"type":"reviewComment","op":"collapse","controller":t.controller,"handle":t.handle,"expanded":false}));
                    if self.comments.focused == Some(t.key()) {
                        self.send(json!({"type":"reviewComment","op":"active"}));
                    }
                }
            }
        }
        if let Some(reveal) = &reveal {
            self.set_commenting(true);
            if !reveal.preserve_focus {
                self.enter_reviewed_side((reveal.controller, reveal.handle), window, cx);
            }
        }
        let state = &mut self.comments;
        state
            .heights
            .retain(|key, _| state.data.threads.iter().any(|t| t.key() == *key));
        let threads = &state.data.threads;
        (state.floating).keep(|key| threads.iter().any(|t| t.key() == *key));
        let mut forms = BTreeMap::new();
        let mut scroll = BTreeMap::new();
        let mut focus = None;
        for thread in &state.data.threads {
            let (controller, handle) = thread.key();
            scroll.insert(
                thread.key(),
                state.scroll.remove(&thread.key()).unwrap_or_default(),
            );
            let ids = thread
                .comments
                .iter()
                .filter(|c| c.editing)
                .map(|c| Some(c.id))
                .chain(std::iter::once(None));
            for id in ids {
                let key = (controller, handle, id);
                if form_actions(thread, id).is_empty() {
                    continue;
                }
                if let Some(input) = state.forms.remove(&key) {
                    forms.insert(key, input);
                    continue;
                }
                if !thread.expanded {
                    continue;
                }
                let initial = thread
                    .comments
                    .iter()
                    .find(|c| Some(c.id) == id)
                    .map(|c| c.body.clone())
                    .unwrap_or_default();
                let placeholder = thread
                    .placeholder
                    .clone()
                    .unwrap_or_else(|| say("Reply...").into());
                let input = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, 4)
                        .placeholder(placeholder)
                        .default_value(initial)
                });
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                    .detach();
                cx.on_focus(&input.focus_handle(cx), window, move |app, w, cx| {
                    if let Some(t) = app.comments.thread((controller, handle)) {
                        app.review_action(t.key(), t.revision, id, Action::Active, w, cx);
                    }
                })
                .detach();
                if id.is_some() && state.focused == Some(thread.key()) {
                    focus = Some(key);
                }
                forms.insert(key, input);
            }
        }
        state.forms = forms;
        state
            .submitted
            .retain(|key, _| state.forms.contains_key(key));
        state.scroll = scroll;
        if let Some(key) = state.focused
            && (state.thread(key).is_none_or(|t| !t.expanded)
                || hide.is_some_and(|h| (h.controller, h.handle) == key))
        {
            state.focused = None;
            state.selected = None;
        }
        if let Some(r) = reveal {
            let key = (r.controller, r.handle);
            state.list.selected = Some(Pick::Thread(key));
            state.focused = Some(key);
            state.selected = r.comment;
            if r.focus_reply {
                if let Some(s) = state.scroll.get(&key) {
                    s.scroll_to_bottom();
                }
                if !r.preserve_focus {
                    focus = Some((key.0, key.1, None));
                }
            } else if let Some(s) = state.scroll.get(&key) {
                let ix = state
                    .thread(key)
                    .and_then(|t| t.comments.iter().position(|c| Some(c.id) == r.comment))
                    .unwrap_or(0);
                s.scroll_to_item(ix);
            }
        }
        let lost = old_input.is_some_and(|key| {
            !state.forms.contains_key(&key)
                || state.thread((key.0, key.1)).is_none_or(|t| !t.expanded)
        });
        if let Some(key) = focus
            && let Some(input) = state.forms.get(&key)
        {
            window.focus(&input.focus_handle(cx), cx);
        } else if lost {
            self.focus_editor(window, cx);
        }
        self.refresh_comment_list();
        self.auto_open_comments(first, &previous, cx);
        cx.notify();
    }

    fn auto_open_comments(&mut self, switched: bool, previous: &Snapshot, cx: &mut Context<Self>) {
        // The older setting counts until the newer one is set.
        let setting = (self.settings.get("comments.openView", "").as_str()).unwrap_or_else(|| {
            match self.settings.get("comments.openPanel", "").as_str() {
                Some("neverOpen") => "never",
                Some("openOnSessionStart") => "start",
                _ => "firstFile",
            }
        });
        let started = setting == "start"
            && !self.comments.opened
            && previous.controllers.is_empty()
            && !self.comments.data.controllers.is_empty();
        let open = match setting {
            "file" => {
                switched
                    || !previous
                        .threads
                        .iter()
                        .any(|t| self.has_in_front(t) && !t.draft)
            }
            "firstFile" | "firstFileUnresolved" => !self.comments.opened,
            _ => false,
        };
        if started
            || open
                && self.comments.data.threads.iter().any(|t| {
                    self.has_in_front(t)
                        && !t.comments.is_empty()
                        && (setting != "firstFileUnresolved" || !t.resolved)
                })
        {
            self.comments.opened = true;
            self.raise_tab(Bottom::Comments);
            cx.notify();
        }
    }

    pub(super) fn review_submitted(
        &mut self,
        token: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self
            .comments
            .submitted
            .iter()
            .find_map(|(&key, (id, _))| (*id == token).then_some(key))
        else {
            return;
        };
        let (_, value) = self.comments.submitted.remove(&key).unwrap();
        // Typing may have continued while the extension was submitting.
        if key.2.is_none()
            && let Some(input) = self.comments.forms.get(&key)
            && input.read(cx).value() == value
        {
            input.update(cx, |s, cx| s.set_value("", window, cx));
            if let Some(scroll) = self.comments.scroll.get(&(key.0, key.1)) {
                scroll.scroll_to_bottom();
            }
        }
    }
}

impl Workbench {
    /// A click beside the text of an editor. `opens` is whether the
    /// discussions of its text are in another editor.
    pub(super) fn open_gutter_review(
        &mut self,
        (editor, opens): (EntityId, bool),
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.enter_editor(editor, window, cx) {
            return;
        }
        if let Some(t) = self
            .comments
            .data
            .threads
            .iter()
            .filter(|t| self.current_thread(t) && t.line() == line)
            .min_by_key(|t| t.expanded)
        {
            self.review_action(
                t.key(),
                t.revision,
                None,
                if t.expanded && !opens {
                    Action::Hide
                } else {
                    Action::Collapse(true)
                },
                window,
                cx,
            );
            return;
        }
        let Some(editor) = self.review_editor() else {
            return;
        };
        let text = editor.read(cx).text();
        if line >= text.lines_len() {
            return;
        }
        let slice = text.slice_line(line);
        let selected = self
            .comment_selection(cx)
            .filter(|r| r[..2] != r[2..] && r[0] <= line && line <= r[2])
            .unwrap_or([line, 0, line, slice.byte_to_utf16_idx(slice.len())]);
        self.create_review(Some(selected), Some(line), window, cx);
    }

    fn create_review(
        &mut self,
        selection: Option<Range>,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(uri), Some(host)) = (self.comment_resource(), &self.host) else {
            return;
        };
        let mut choices:Vec<_>=self.commenting_here().iter().filter_map(|c|{
            let range=match selection {
                Some(s)=>Some(line.map_or_else(||within(&c.ranges,s),|line|allowed(&c.ranges,s,line))?),
                None if c.file_comments=>None,
                None=>return None,
            };
            Some((c.label.clone(),json!({"type":"reviewComment","op":"create","controller":c.handle,"uri":uri,"range":range})))
        }).collect();
        if choices.is_empty() {
            let text = match selection {
                Some(_) => "The cursor must be within a commenting range to add a comment.",
                None => "File comments are not allowed on this file.",
            };
            return self.message("error", text, cx);
        }
        if choices.len() == 1 {
            self.send(choices.pop().unwrap().1);
            return;
        }
        let labels: Vec<_> = choices
            .iter()
            .map(|(label, _)| label.as_str())
            .chain(["Cancel"])
            .collect();
        let prompt = window.ask(
            PromptLevel::Info,
            "Add Comment",
            Some("Choose a comment provider."),
            &labels,
            cx,
        );
        let sender = host.sender.clone();
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(index) = prompt.await
                && index < choices.len()
            {
                let (_, event) = choices.swap_remove(index);
                let _ = this.update_here(cx, |app, _, _| {
                    if app
                        .host
                        .as_ref()
                        .is_some_and(|h| h.sender.same_channel(&sender))
                        && app.comment_resource() == event["uri"].as_str()
                    {
                        app.send(event);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn review_action(
        &mut self,
        key: Key,
        revision: u64,
        comment: Option<u64>,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(t) = self.comments.thread(key).filter(|t| t.revision == revision) else {
            return;
        };
        let mut event = json!({"type":"reviewComment","controller":key.0,"handle":key.1,"revision":revision,"comment":comment});
        let op = match action {
            Action::Hide => return self.collapse_threads([key], window, cx),
            Action::Title(id) => {
                event["id"] = id.into();
                event["form"] = "title".into();
                self.comments.focused = Some(key);
                self.comments.selected = comment;
                "command"
            }
            Action::Submit(id) => {
                let form = (key.0, key.1, comment);
                let Some(input) = self.comments.forms.get(&form) else {
                    return;
                };
                let state = input.read(cx);
                let value = state.value();
                if state.is_composing()
                    || value.encode_utf16().count() > 65536
                    || !form_actions(t, comment)
                        .iter()
                        .any(|c| c.id == id && c.enabled(!value.is_empty()))
                {
                    return;
                }
                self.comments.sequence += 1;
                event["token"] = self.comments.sequence.into();
                event["text"] = json!(value.as_str());
                event["form"] = if comment.is_some() { "edit" } else { "reply" }.into();
                event["id"] = id.into();
                self.comments
                    .submitted
                    .insert(form, (self.comments.sequence, value));
                "command"
            }
            Action::Reaction(i) => {
                event["index"] = i.into();
                self.comments.picking = None;
                "reaction"
            }
            Action::Reactions => {
                let this = comment.map(|id| (key, id));
                let is_open = self.comments.picking == this;
                self.comments.picking = this.filter(|_| !is_open);
                return cx.notify();
            }
            Action::Move => {
                if !t.draft || self.comment_resource() != Some(&t.uri) {
                    return;
                }
                let Some(range) = self.comment_selection(cx) else {
                    return;
                };
                let Some(allowed) = self
                    .commenting_here()
                    .iter()
                    .find(|c| c.handle == key.0)
                    .and_then(|c| within(&c.ranges, range))
                else {
                    return;
                };
                event["uri"] = json!(t.uri);
                event["range"] = json!(allowed);
                "move"
            }
            Action::Discard if t.draft => "discard",
            Action::Discard => return,
            Action::Reveal => "reveal",
            Action::Active => {
                self.comments.focused = Some(key);
                self.comments.selected = comment;
                "active"
            }
            Action::Collapse(expanded) => {
                event["expanded"] = expanded.into();
                if expanded {
                    self.comments.focused = Some(key);
                    self.comments.selected = None;
                    self.send(json!({"type":"reviewComment","op":"active","controller":key.0,"handle":key.1}));
                } else if self.comments.focused == Some(key) {
                    self.comments.focused = None;
                    self.comments.selected = None;
                    self.send(json!({"type":"reviewComment","op":"active"}));
                    if self.comments.focused_input(window, cx).is_some() {
                        self.focus_editor(window, cx);
                    }
                }
                "collapse"
            }
        };
        event["op"] = op.into();
        self.send(event);
        cx.notify();
    }

    pub(super) fn comment_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let submit = if cfg!(target_os = "macos") {
            gpui::Modifiers::command()
        } else {
            gpui::Modifiers::control()
        };
        let id = match key.key.as_str() {
            "enter" if key.modifiers == submit => "editor.action.submitComment",
            "escape"
                if key.modifiers == gpui::Modifiers::default()
                    || key.modifiers == gpui::Modifiers::shift() =>
            {
                "workbench.action.hideComment"
            }
            _ => return false,
        };
        let Some(form) = self.comments.focused_input(window, cx) else {
            return false;
        };
        if self.comments.forms[&form].read(cx).is_composing() {
            return false;
        }
        self.comment_command(id, false, window, cx);
        true
    }

    pub(super) fn comment_command(
        &mut self,
        id: &str,
        file: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if handles(id) {
            return self.many_comments_command(id, window, cx);
        }
        if ranges::handles(id) {
            return self.go_to_comment_range(id, window, cx);
        }
        let form = self.comments.focused_input(window, cx);
        let focused = form.map(|(a, b, _)| (a, b)).or(self.comments.focused);
        if matches!(
            id,
            "editor.action.submitComment" | "workbench.action.hideComment"
        ) {
            let Some(t) = focused
                .and_then(|key| self.comments.thread(key))
                .filter(|t| t.expanded && self.has_in_front(t))
            else {
                return;
            };
            if id == "workbench.action.hideComment" {
                self.review_action(t.key(), t.revision, None, Action::Hide, window, cx);
            } else {
                let comment = form.and_then(|k| k.2);
                let Some(input) = self.comments.forms.get(&(t.controller, t.handle, comment))
                else {
                    return;
                };
                let filled = !input.read(cx).value().is_empty();
                if let Some(c) = form_actions(t, comment).iter().find(|c| c.enabled(filled)) {
                    self.review_action(
                        t.key(),
                        t.revision,
                        comment,
                        Action::Submit(c.id.clone()),
                        window,
                        cx,
                    );
                }
            }
            return;
        }
        let Some(range) = self.comment_selection(cx) else {
            return;
        };
        if id == "workbench.action.addComment" {
            self.create_review((!file).then_some(range), None, window, cx);
            return;
        }
        let mut threads: Vec<_> = self
            .comments
            .data
            .threads
            .iter()
            .filter(|t| self.current_thread(t))
            .collect();
        threads.sort_by_key(|t| (t.range, t.key()));
        if threads.is_empty() {
            return;
        }
        let current = threads
            .iter()
            .position(|t| Some(t.key()) == focused && (form.is_some() || t.line() == range[0]));
        let count = threads.len();
        let index = match id {
            "workbench.action.focusCommentOnCurrentLine" => {
                threads.iter().position(|t| t.line() == range[0])
            }
            "editor.action.nextCommentThreadAction" => Some(current.map_or_else(
                || {
                    threads
                        .iter()
                        .position(|t| t.line() > range[0])
                        .unwrap_or(0)
                },
                |i| (i + 1) % count,
            )),
            "editor.action.previousCommentThreadAction" => Some(current.map_or_else(
                || {
                    threads
                        .iter()
                        .rposition(|t| t.line() < range[0])
                        .unwrap_or(count - 1)
                },
                |i| (i + count - 1) % count,
            )),
            _ => None,
        };
        if let Some(i) = index {
            let t = threads[i];
            self.review_action(t.key(), t.revision, None, Action::Reveal, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_selection_to_provider_columns_and_gutter_row() {
        let ranges = [[1, 2, 2, 5], [3, 0, 3, 0]];
        assert_eq!(allowed(&ranges, [1, 0, 4, 1], 1), Some([1, 2, 2, 5]));
        assert_eq!(allowed(&ranges, [1, 0, 4, 1], 3), Some([3, 0, 3, 0]));
        assert_eq!(allowed(&ranges, [2, 1, 2, 3], 2), Some([2, 1, 2, 3]));
        assert_eq!(allowed(&ranges, [3, 4, 3, 4], 3), Some([3, 0, 3, 0]));
        assert_eq!(allowed(&ranges, [1, 0, 1, 1], 1), None);
        assert_eq!(allowed(&ranges, [4, 0, 4, 0], 4), None);
        assert_eq!(within(&ranges, [0, 0, 2, 3]), Some([1, 2, 2, 3]));
        assert_eq!(within(&ranges, [0, 0, 0, 3]), None);
    }
}
