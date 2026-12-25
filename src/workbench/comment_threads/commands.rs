//! Commands for many threads at once and for the Comments view, and the
//! question before text is lost.
use super::*;
use std::collections::VecDeque;

pub(in crate::workbench) const TOGGLE: &str = "workbench.action.toggleCommenting";
pub(in crate::workbench) const COLLAPSE_ALL: &str = "workbench.action.collapseAllComments";
pub(in crate::workbench) const COLLAPSE_VISIBLE: &str = "workbench.action.collapseVisibleComments";
pub(in crate::workbench) const EXPAND_ALL: &str = "workbench.action.expandAllComments";
pub(in crate::workbench) const EXPAND_UNRESOLVED: &str =
    "workbench.action.expandUnresolvedComments";
pub(in crate::workbench) const UNRESOLVED: &str =
    "workbench.actions.workbench.panel.comments.toggleUnResolvedComments";
pub(in crate::workbench) const RESOLVED: &str =
    "workbench.actions.workbench.panel.comments.toggleResolvedComments";
pub(in crate::workbench) const BY_PLACE: &str =
    "workbench.actions.workbench.panel.comments.toggleSortByResource";
pub(in crate::workbench) const BY_TIME: &str =
    "workbench.actions.workbench.panel.comments.toggleSortByUpdatedAt";
pub(in crate::workbench) const COLLAPSE: &str = "comments.collapse";
pub(in crate::workbench) const EXPAND: &str = "comments.expand";
pub(in crate::workbench) const FILTER: &str = "commentsFocusFilter";
pub(in crate::workbench) const REPLY: &str = "comments.reply";
const CLEAR: &str = "commentsClearFilterText";
const FOCUS: &str = "commentsFocusViewFromFilter";

const CONFIRM: &str = "comments.thread.confirmOnCollapse";
pub(in crate::workbench) const QUESTION: &str = "Collapsing this comment thread will discard unsubmitted comments. Are you sure you want to discard these comments?";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        TOGGLE
            | COLLAPSE_ALL
            | COLLAPSE_VISIBLE
            | EXPAND_ALL
            | EXPAND_UNRESOLVED
            | UNRESOLVED
            | RESOLVED
            | BY_PLACE
            | BY_TIME
            | COLLAPSE
            | EXPAND
            | FILTER
            | CLEAR
            | FOCUS
            | REPLY
    )
}

impl Workbench {
    /// Whether editors show comments and offer to add them.
    pub(in crate::workbench) fn commenting(&self) -> bool {
        if self.zen_active() {
            return self.comments.in_zen;
        }
        let wanted = self.settings.get("comments.visible", "") != false;
        match self.comments.shown {
            // The choice is for as long as the setting stays the same.
            Some((shown, setting)) if setting == wanted => shown,
            _ => wanted,
        }
    }

    pub(super) fn set_commenting(&mut self, on: bool) {
        if self.zen_active() {
            self.comments.in_zen = on;
        } else {
            let wanted = self.settings.get("comments.visible", "") != false;
            self.comments.shown = Some((on, wanted));
        }
    }

    /// The expanded threads about the lines that the editor shows.
    fn threads_in_view(&self, cx: &App) -> Vec<Key> {
        let editor = self.review_editor();
        let Some(editor) = editor.filter(|editor| self.text_with_reviews(editor).is_some()) else {
            return vec![];
        };
        let side = match &self.tabs[self.active] {
            Tab::Diff(diff, _) => diff.lines_in_sight(editor),
            _ => None,
        };
        let Some(lines) = side.or_else(|| editor.read(cx).visible_row_range()) else {
            return vec![];
        };
        (self.comments.data.threads.iter())
            .filter(|t| t.expanded && self.current_thread(t))
            .filter(|t| (t.range).is_some_and(|r| r[0] < lines.end && lines.start <= r[2]))
            .map(Thread::key)
            .collect()
    }

    pub(in crate::workbench) fn comment_in_view(&self, cx: &App) -> bool {
        !self.threads_in_view(cx).is_empty()
    }

    pub(in crate::workbench) fn comment_command_available(&self, id: &str, cx: &App) -> bool {
        match id {
            COLLAPSE_VISIBLE => self.comment_in_view(cx),
            // These are for keys and for a row.
            CLEAR | FOCUS | REPLY => false,
            _ if ranges::handles(id) => self.has_comment_ranges(),
            _ => !handles(id) || !self.comments.data.controllers.is_empty(),
        }
    }

    /// Whether comments can be added to the open file.
    fn has_comment_ranges(&self) -> bool {
        self.commenting()
            && (self.commenting_here().iter()).any(|c| c.file_comments || !c.ranges.is_empty())
    }

    pub(in crate::workbench) fn comment_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let comments = &self.comments;
        let controllers = &comments.data.controllers;
        let filtering = comments.query.focus_handle(cx).is_focused(w);
        [
            ("workspaceHasCommenting", !controllers.is_empty()),
            ("commentingEnabled", self.commenting()),
            ("commentWidgetVisible", self.comment_in_view(cx)),
            ("activeEditorHasCommentingRange", self.has_comment_ranges()),
            (
                "activeCursorHasCommentingRange",
                self.can_comment(false, cx),
            ),
            ("commentsFilterFocus", filtering),
            ("commentsView.hasComments", comments.list.total > 0),
            (
                "commentsView.someCommentsExpanded",
                comments.list.any_open(),
            ),
            (
                "commentsView.showResolvedFilter",
                !comments.memory.hide_resolved,
            ),
            (
                "commentsView.showUnResolvedFilter",
                !comments.memory.hide_unresolved,
            ),
        ]
        .into_iter()
    }

    /// A reply that was not sent, or a comment that is being changed.
    fn unsubmitted(&self, key: Key, cx: &App) -> bool {
        let comments = &self.comments;
        comments.forms.iter().any(|(form, input)| {
            let text = input.read(cx).value();
            let sent = comments.submitted.get(form);
            (form.0, form.1) == key
                && (form.2.is_some() || !text.is_empty())
                && sent.is_none_or(|(_, sent)| *sent != text)
        })
    }

    /// Collapse one after the other, and ask before text is lost. A thread
    /// stays open when the answer is no.
    pub(super) fn collapse_threads(
        &mut self,
        keys: impl IntoIterator<Item = Key>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut keys: VecDeque<Key> = keys.into_iter().collect();
        let asks = self.settings.get(CONFIRM, "") != "never";
        let (key, detail) = loop {
            let Some(key) = keys.pop_front() else {
                return;
            };
            // Those of a cell are always open, as in Code OSS.
            let thread = self.comments.thread(key);
            let Some(thread) = thread.filter(|t| t.expanded && !t.in_cell()) else {
                continue;
            };
            if asks && self.unsubmitted(key, cx) {
                let place = match thread.range {
                    Some(_) => format!("{}, line {}", file_name(thread), thread.line() + 1),
                    None => file_name(thread),
                };
                break (key, place);
            }
            self.collapse_thread(key, false, w, cx);
        };
        let prompt = w.ask(
            PromptLevel::Warning,
            QUESTION,
            Some(&detail),
            &["Discard", "Discard and Don’t Ask Again", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if answer == Ok(1)
                    && let Err(error) = app.write_preference(false, CONFIRM, json!("never"), cx)
                {
                    app.message("warn", format!("Could not save the choice. {error:#}"), cx);
                }
                if matches!(answer, Ok(0 | 1)) {
                    app.collapse_thread(key, true, w, cx);
                }
                app.collapse_threads(keys, w, cx);
            });
        })
        .detach();
    }

    fn collapse_thread(&mut self, key: Key, discard: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.comments.thread(key) else {
            return;
        };
        let revision = thread.revision;
        // Nothing would be left of a thread that was never sent.
        let action = if thread.draft && thread.comments.is_empty() {
            Action::Discard
        } else {
            Action::Collapse(false)
        };
        self.review_action(key, revision, None, action, w, cx);
        if discard {
            // The input fields are made again when the thread is expanded.
            let ours = |form: &Form| (form.0, form.1) == key;
            if self.comments.focused_input(w, cx).is_some_and(|f| ours(&f)) {
                self.focus_editor(w, cx);
            }
            self.comments.forms.retain(|form, _| !ours(form));
        }
    }

    fn expand_threads(&mut self, unresolved: bool, w: &mut Window, cx: &mut Context<Self>) {
        let threads = self.comments.data.threads.iter();
        let (open, close): (Vec<&Thread>, Vec<_>) =
            threads.partition(|t| !unresolved || t.unresolved);
        let close: Vec<Key> = close.into_iter().map(Thread::key).collect();
        for thread in open.into_iter().filter(|t| !t.expanded) {
            self.send(json!({
                "type": "reviewComment", "op": "collapse", "expanded": true,
                "controller": thread.controller, "handle": thread.handle,
            }));
        }
        self.collapse_threads(close, w, cx);
    }

    pub(super) fn many_comments_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all = |app: &Self| -> Vec<Key> {
            app.comments.data.threads.iter().map(Thread::key).collect()
        };
        match id {
            TOGGLE => {
                self.set_commenting(!self.commenting());
                if !self.commenting() && self.comments.focused_input(w, cx).is_some() {
                    self.focus_editor(w, cx);
                }
            }
            COLLAPSE_ALL => self.collapse_threads(all(self), w, cx),
            COLLAPSE_VISIBLE => self.collapse_threads(self.threads_in_view(cx), w, cx),
            EXPAND_ALL => self.expand_threads(false, w, cx),
            EXPAND_UNRESOLVED => self.expand_threads(true, w, cx),
            UNRESOLVED => self.comments.memory.hide_unresolved ^= true,
            RESOLVED => self.comments.memory.hide_resolved ^= true,
            BY_PLACE => self.comments.memory.newest = false,
            BY_TIME => self.comments.memory.newest = true,
            COLLAPSE => self.comments.list.open_all(false),
            EXPAND => self.comments.list.open_all(true),
            FILTER => {
                self.show_bottom(Bottom::Comments, w, cx);
                w.focus(&self.comments.query.focus_handle(cx), cx);
            }
            CLEAR => self.set_comment_filter("", w, cx),
            REPLY => {
                if let Some(Pick::Thread(key)) = self.comments.list.selected {
                    self.reply_to(key);
                }
            }
            _ => self.focus_comment_list(w, cx),
        }
        self.refresh_comment_list();
        cx.notify();
    }

    /// Go to a thread and write into it.
    pub(in crate::workbench) fn reply_to(&mut self, key: Key) {
        let Some(thread) = self.comments.thread(key).filter(|t| t.can_reply) else {
            return;
        };
        let last = thread.comments.last().map(|comment| comment.id);
        self.comments.list.selected = Some(Pick::Thread(key));
        self.send(json!({"type":"reviewComment","op":"reveal","reply":true,
            "controller":key.0,"handle":key.1,"comment":last}));
    }

    pub(in crate::workbench) fn refresh_comment_list(&mut self) {
        let comments = &mut self.comments;
        (comments.list).rebuild(&comments.data.threads, &comments.memory);
    }

    pub(in crate::workbench) fn recall_comments(
        &mut self,
        memory: Memory,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter = memory.filter.clone();
        self.comments.memory = memory;
        self.set_comment_filter(&filter, w, cx);
    }

    fn set_comment_filter(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.comments.memory.filter = text.to_owned();
        let query = self.comments.query.clone();
        query.update(cx, |field, cx| field.set_value(text.to_owned(), w, cx));
        self.refresh_comment_list();
    }

    pub(in crate::workbench) fn clear_comment_filters(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let newest = self.comments.memory.newest;
        self.comments.memory = Memory {
            newest,
            ..Default::default()
        };
        self.set_comment_filter("", w, cx);
        cx.notify();
    }

    pub(in crate::workbench) fn focus_comment_list(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.comments.list.position().is_none() {
            self.comments.list.selected = self.comments.list.rows.first().map(list::Row::pick);
        }
        w.focus(&self.comments.focus, cx);
    }

    /// Show the thread in its file, or open and close a file.
    pub(in crate::workbench) fn open_comment_row(
        &mut self,
        pick: list::Pick,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &pick {
            list::Pick::File(place) => {
                self.comments.list.toggle(place);
                self.refresh_comment_list();
                w.focus(&self.comments.focus, cx);
            }
            list::Pick::Thread(key) => {
                if let Some(revision) = self.comments.thread(*key).map(|t| t.revision) {
                    self.review_action(*key, revision, None, Action::Reveal, w, cx);
                }
            }
        }
        self.comments.list.selected = Some(pick);
        cx.notify();
    }

    pub(in crate::workbench) fn comment_list_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tab_open(Bottom::Comments) || self.picker.is_some() {
            return false;
        }
        let comments = &self.comments;
        let filter = comments.query.focus_handle(cx).is_focused(w);
        if !filter && !comments.focus.is_focused(w)
            || filter && comments.query.read(cx).is_composing()
        {
            return false;
        }
        let plain = key.modifiers == Default::default();
        let primary = key.modifiers == gpui::Modifiers::secondary_key(cx);
        match key.key.as_str() {
            "f" if primary => self.many_comments_command(FILTER, w, cx),
            "escape" if plain && filter && !comments.memory.filter.is_empty() => {
                self.many_comments_command(CLEAR, w, cx)
            }
            "escape" if plain && filter => self.focus_comment_list(w, cx),
            "escape" if plain => self.focus_editor(w, cx),
            "down" if filter && (plain || primary) => self.focus_comment_list(w, cx),
            _ if filter => return false,
            "enter" | "space" if plain => {
                if let Some(pick) = self.comments.list.selected.clone() {
                    self.open_comment_row(pick, w, cx);
                }
            }
            name @ ("up" | "down" | "pageup" | "pagedown" | "home" | "end" | "left" | "right")
                if plain =>
            {
                match self.comments.list.step(name) {
                    Some((pick, true)) => self.open_comment_row(pick, w, cx),
                    Some((pick, false)) => self.comments.list.selected = Some(pick),
                    None => {}
                }
                if let Some(row) = self.comments.list.position() {
                    let scroll = &self.comments.list_scroll;
                    scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
