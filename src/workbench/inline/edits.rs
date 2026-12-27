//! Changes that an extension suggests elsewhere than at the cursor. The host
//! says what they look like, and this what Tab and the cursor do with them.
use super::*;
use gpui::{Bounds, Pixels};
use gpui_kit::component::input::Rope;
use host::{InlineChange, InlineLook as Look};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(in crate::workbench) const TOGGLE: &str = "editor.action.inlineSuggest.toggleShowCollapsed";
pub(in crate::workbench) const COLLAPSED: &str = "editor.inlineSuggest.edits.showCollapsed";
pub(in crate::workbench) const SHIFTING: &str = "editor.inlineSuggest.edits.allowCodeShifting";
pub(in crate::workbench) const BESIDE: &str = "editor.inlineSuggest.edits.renderSideBySide";
/// Whether a box beside the cursor shows a change outside of the screen, and
/// with how many lines around it.
pub(in crate::workbench) const FAR: &str = "editor.inlineSuggest.edits.showLongDistanceHint";
pub(in crate::workbench) const AROUND: &str =
    "editor.inlineSuggest.edits.longDistanceHintContextLineCount";
/// A click this soon after the picture came was meant for something else.
const PATIENCE: Duration = Duration::from_millis(350);

/// What when-clauses can ask about a change.
pub(in crate::workbench) const FLAGS: [&str; 5] = [
    "inlineEditIsVisible",
    "tabShouldJumpToInlineEdit",
    "tabShouldAcceptInlineEdit",
    "cursorAtInlineEdit",
    "inlineSuggestionAlternativeActionVisible",
];

/// A change on the screen.
pub(in crate::workbench) struct Change {
    pub id: u64,
    pub editor: Entity<EditorState>,
    pub what: Rc<InlineChange>,
    /// The line of the cursor when it came.
    pub from: usize,
    /// The text of another file that it is for.
    there: Option<Rope>,
    path: Option<PathBuf>,
    language: String,
    jumped: bool,
    was_seen: bool,
    accepting: bool,
    since: Instant,
    /// Whether the new text is beside the old one, as far as this is known.
    pub beside: Rc<Cell<Option<bool>>>,
    /// Whether the line has room for new letters in it.
    pub has_room: Rc<Cell<bool>>,
    pub area: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the box for a change outside of the screen is.
    pub far: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Change {
    pub fn jumped(&self) -> bool {
        self.jumped
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The text that it changes.
    pub fn text<'a>(&'a self, cx: &'a App) -> &'a Rope {
        let here = || self.editor.read(cx).text();
        self.there.as_ref().unwrap_or_else(here)
    }

    pub fn is_accepted(&self) -> bool {
        self.accepting
    }
}

/// What Tab does with a change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Jump,
    Accept,
}

#[derive(Clone, Copy, Default)]
struct Facts {
    only_jumps: bool,
    collapses: bool,
    in_flow: bool,
    was_seen: bool,
    jumped: bool,
    same_line: bool,
    is_near: bool,
    indents: bool,
}

impl Facts {
    fn is_collapsed(self) -> bool {
        self.collapses && !self.jumped && !self.in_flow && !self.only_jumps
    }

    fn step(self) -> Option<Step> {
        if self.indents && !self.in_flow {
            return None;
        }
        if self.only_jumps || self.is_collapsed() {
            return Some(Step::Jump);
        }
        let is_here = self.is_near || self.same_line || self.jumped;
        Some(match is_here || self.in_flow && self.was_seen {
            true => Step::Accept,
            false => Step::Jump,
        })
    }
}

/// Whether Tab is for the indentation: in an empty line, and with all the text
/// of a line or several lines selected.
fn indents(state: &EditorState) -> bool {
    let text = state.text();
    state.selections().into_iter().any(|(range, _)| {
        let row = text.offset_to_point(range.start).row;
        let start = text.line_start_offset(row);
        let line = text.slice_line(row).to_string();
        let line = line.trim_end_matches(['\r', '\n']);
        if range.is_empty() {
            return line.is_empty();
        }
        let first = start + line.len() - line.trim_start().len();
        let last = start + line.trim_end().len();
        text.offset_to_point(range.end).row > row || range.start <= first && range.end >= last
    })
}

impl Workbench {
    fn change_facts(&self, change: &Change, cx: &App) -> Facts {
        let state = change.editor.read(cx);
        let line = state.cursor_position().line as usize;
        let [start, end] = [change.what.target[0].line, change.what.target[1].line];
        let is_here = change.there.is_none();
        Facts {
            only_jumps: change.what.look == Look::Jump,
            collapses: self.change_setting(change, COLLAPSED) == true,
            in_flow: self.inline.in_flow,
            was_seen: change.was_seen,
            jumped: change.jumped,
            same_line: is_here && line == start,
            is_near: is_here && (start.saturating_sub(1)..=end + 1).contains(&line),
            indents: indents(state),
        }
    }

    pub(in crate::workbench) fn change_setting(&self, change: &Change, key: &str) -> &Value {
        (self.settings).at(change.path.as_deref(), key, &change.language)
    }

    /// The change in an editor, what Tab does with it, and whether only its
    /// mark is there.
    pub(in crate::workbench) fn change_in(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<(&Change, Option<Step>, bool)> {
        let change = self.inline.change.as_ref();
        let change = change.filter(|change| change.editor == *editor && !change.accepting)?;
        let facts = self.change_facts(change, cx);
        Some((change, facts.step(), facts.is_collapsed()))
    }

    /// What the change of the active editor answers to when-clauses.
    pub(in crate::workbench) fn change_flag(&self, name: &str, cx: &App) -> bool {
        let change = self.inline.change.as_ref();
        let facts = change.map(|change| self.change_facts(change, cx));
        let step = facts.and_then(Facts::step);
        match name {
            "inlineEditIsVisible" => facts.is_some(),
            "tabShouldJumpToInlineEdit" => step == Some(Step::Jump),
            "tabShouldAcceptInlineEdit" => step == Some(Step::Accept),
            "cursorAtInlineEdit" => facts.is_some_and(|facts| facts.is_near),
            "inlineSuggestionAlternativeActionVisible" => {
                change.is_some_and(|change| change.what.other.is_some())
            }
            _ => false,
        }
    }

    /// The rows that the change needs below a line.
    pub(in crate::workbench) fn next_edit_rows(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<(usize, usize)> {
        let (change, _, is_collapsed) = self.change_in(editor, cx)?;
        let what = &change.what;
        let below = match what.look {
            Look::Below => what.lines.len().saturating_sub(1),
            Look::Lines | Look::Wide if change.beside.get() == Some(false) => what.lines.len(),
            _ => 0,
        };
        let shifts = self.change_setting(change, SHIFTING).as_str();
        let shifts = shifts.is_none_or(|when| when == "always");
        let is_shown = !is_collapsed && shifts && below > 0 && what.count > 0;
        is_shown.then(|| (what.start + what.count - 1, below))
    }

    /// Room for new letters inside a line.
    pub(in crate::workbench) fn change_room(
        &self,
        editor: EntityId,
        text: &Rope,
        cx: &App,
    ) -> Option<InlayHint> {
        let change = self.inline.change.as_ref();
        let change = change.filter(|change| change.editor.entity_id() == editor)?;
        let is_shown = change.what.look == Look::Inline
            && !change.accepting
            && !self.change_facts(change, cx).is_collapsed();
        change.has_room.set(is_shown);
        let at = change.what.target[0];
        if !is_shown || at.line >= text.lines_len() {
            return None;
        }
        let row = text.slice_line(at.line);
        let column = at.byte(text) - text.line_start_offset(at.line);
        Some(InlayHint {
            position: lsp_types::Position::new(at.line as u32, row.byte_to_char_idx(column) as u32),
            label: lsp_types::InlayHintLabel::String(" ".repeat(columns(&change.what.added))),
            // The cursor is in front of the new letters.
            kind: Some(lsp_types::InlayHintKind::TYPE),
            tooltip: None,
            padding_left: None,
            padding_right: None,
            text_edits: None,
            data: None,
        })
    }

    pub(super) fn show_next_edit(
        &mut self,
        request: Request,
        what: InlineChange,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.completion_editor(w, cx);
        let doc = doc.filter(|doc| doc.editor == request.editor && doc.version == request.version);
        let last = what.target[1].line.max(what.start + what.count.max(1) - 1);
        let place = doc.map(|doc| (doc.path.clone(), doc.language().to_owned()));
        let state = request.editor.read(cx);
        let there = what.file.as_ref();
        let there = there.map(|file| Rope::from(file.text.as_str()));
        let text = there.as_ref().unwrap_or(state.text());
        let Some((path, language)) = place.filter(|_| last < text.lines_len()) else {
            return self.send(json!({"type":"dismissInlineCompletions","session":request.id}));
        };
        let (id, editor, what) = (request.id, request.editor, Rc::new(what));
        let again = self.inline.again.take();
        let is_new = !again.is_some_and(|old| old.is_same(&what));
        let seen = |rows: Range<usize>| what.target[0].line < rows.end && rows.start <= last;
        let was_seen = there.is_none() && state.visible_row_range().is_some_and(seen);
        let was_seen = was_seen || what.arrives;
        let from = state.cursor_position().line as usize;
        let text = match what.only_removes() {
            true => text.clone(),
            false => with_lines(text, what.start, what.count, &what.lines),
        };
        let place = match &what.file {
            Some(file) => (Some(file.path.as_path()), file.language.as_str()),
            None => (path.as_deref(), language.as_str()),
        };
        self.tint_inline((id, 0), text, what.start, place, None, cx);
        if what.arrives {
            let [start, end] = what.target;
            Self::reveal_editor(&editor, start, end, 1, cx);
        }
        self.inline.change = Some(Change {
            id,
            editor: editor.clone(),
            what,
            from,
            there,
            path,
            language,
            jumped: false,
            was_seen,
            accepting: false,
            since: Instant::now(),
            beside: Default::default(),
            has_room: Default::default(),
            area: Default::default(),
            far: Default::default(),
        });
        editor.update(cx, |state, cx| state.refresh(cx));
        self.send(json!({"type":"shownInlineCompletion","session":id}));
        if is_new {
            self.signal(signals::Signal::NextEditSuggestion, cx);
        }
        self.announce_change(cx);
        cx.notify();
    }

    fn announce_change(&mut self, cx: &mut Context<Self>) {
        let Some(change) = &self.inline.change else {
            return;
        };
        let step = self.change_facts(change, cx).step();
        let line = change.what.target[0].line + 1;
        let (place, goes) = match &change.what.file {
            Some(file) => (format!("line {line} of {}", name(&file.path)), "open"),
            None => (format!("line {line}"), "jump"),
        };
        let place = format!("Next edit suggestion available on {place}");
        let key = "editor.screenReaderAnnounceInlineSuggestion";
        if self.change_setting(change, key) != false {
            let text = match step {
                Some(Step::Accept) => format!("{place}, press Tab to accept"),
                Some(Step::Jump) => format!("{place}, press Tab to {goes}"),
                None => place,
            };
            self.announce(text, cx);
        }
    }

    /// Takes the picture of a change away.
    pub(super) fn drop_change(&mut self, rejected: bool, cx: &mut Context<Self>) {
        if let Some(change) = self.inline.change.take() {
            self.send(
                json!({"type":"dismissInlineCompletions","session":change.id,"rejected":rejected}),
            );
            change.editor.update(cx, |state, cx| state.refresh(cx));
            cx.notify();
        }
    }

    /// The cursor moved. A change elsewhere stays, grey text doesn't.
    pub(in crate::workbench) fn leave_inline(&mut self, cx: &mut Context<Self>) {
        let Some(change) = &self.inline.change else {
            return self.cancel_inline(false, cx);
        };
        self.inline.timer = None;
        let is_near = self.change_facts(change, cx).is_near;
        if let Some(change) = &mut self.inline.change
            && !is_near
            && std::mem::take(&mut change.jumped)
        {
            let editor = change.editor.clone();
            editor.update(cx, |state, cx| state.refresh(cx));
        }
        cx.notify();
    }

    pub(super) fn change_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(change) = &self.inline.change else {
            return false;
        };
        if !change.editor.focus_handle(cx).is_focused(w) {
            return false;
        }
        let step = self.change_facts(change, cx).step();
        let has_other = change.what.other.is_some() && step == Some(Step::Accept);
        let is_plain = !key.modifiers.modified();
        let action = match key.key.as_str() {
            "escape" if is_plain => InlineAction::Hide,
            "tab" if self.tab_focus.on => return false,
            "tab" if is_plain => match step {
                Some(Step::Accept) => InlineAction::Commit,
                Some(Step::Jump) => InlineAction::Jump,
                None => return false,
            },
            "tab" if key.modifiers == Modifiers::shift() && has_other => {
                InlineAction::CommitAlternativeAction
            }
            _ => return false,
        };
        self.change_action(&action, w, cx)
    }

    /// Does what a command asks of a change. False without one.
    pub(super) fn change_action(
        &mut self,
        action: &InlineAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(change) = &mut self.inline.change else {
            return false;
        };
        let other = matches!(action, InlineAction::CommitAlternativeAction);
        match action {
            InlineAction::Trigger => return false,
            InlineAction::Hide => self.cancel_inline(true, cx),
            InlineAction::Jump => self.jump_to_change(w, cx),
            InlineAction::Commit if change.what.look == Look::Jump => self.jump_to_change(w, cx),
            InlineAction::Commit | InlineAction::CommitAlternativeAction
                if !change.accepting && (!other || change.what.other.is_some()) =>
            {
                change.accepting = true;
                let session = change.id;
                self.send(
                    json!({"type":"acceptInlineCompletion","session":session,"index":0,"other":other}),
                );
            }
            _ => {}
        }
        true
    }

    /// A click on the picture, or on the sign at the edge.
    pub(in crate::workbench) fn change_pressed(
        &mut self,
        is_sign: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(change) = &self.inline.change else {
            return;
        };
        if change.since.elapsed() < PATIENCE {
            return;
        }
        let is_near = self.change_facts(change, cx).is_near;
        let action = match is_sign && !is_near {
            true => InlineAction::Jump,
            false => InlineAction::Commit,
        };
        self.change_action(&action, w, cx);
    }

    fn jump_to_change(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let away = |change: &mut Change| change.there.is_some();
        if let Some(change) = self.inline.change.take_if(away) {
            // The host opens the other file and has the app ask again there.
            self.send(json!({"type":"jumpedInlineCompletion","session":change.id}));
            change.editor.update(cx, |state, cx| state.refresh(cx));
            return cx.notify();
        }
        let Some(change) = &mut self.inline.change else {
            return;
        };
        change.jumped = true;
        let (id, editor) = (change.id, change.editor.clone());
        let [start, end] = change.what.target;
        let only_jumps = change.what.look == Look::Jump;
        self.set_selection(self.active, start, start, cx);
        let near = |line, character| Pos { line, character };
        let first = near(start.line.saturating_sub(1), 0);
        Self::reveal_editor(&editor, first, near(end.line + 1, 0), 2, cx);
        self.focus_editor(w, cx);
        if only_jumps {
            self.inline.change = None;
            self.send(json!({"type":"jumpedInlineCompletion","session":id}));
        }
        editor.update(cx, |state, cx| state.refresh(cx));
        cx.notify();
    }

    /// Writes an accepted change into its file.
    pub(super) fn take_next_edit(
        &mut self,
        edit: host::CompletionEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(change) = (self.inline.change).take_if(|change| change.accepting) else {
            return false;
        };
        change.editor.update(cx, |state, cx| state.refresh(cx));
        let doc = self.tabs.get(self.active).and_then(Tab::open_text);
        doc.is_some_and(|doc| {
            doc.editor == change.editor
                && doc.version == edit.version
                && doc.key() == Some(&edit.path)
        }) && self.insert_suggestion(edit.text, Some(edit.position), edit.tabstops, w, cx)
    }
}

/// How many letters wide a text is, with wide ones as two.
fn columns(text: &str) -> usize {
    text.chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}

/// A text with other lines in the place of some.
fn with_lines(text: &Rope, start: usize, count: usize, lines: &[String]) -> Rope {
    let mut all = text.clone();
    let mut new = lines.join("\n");
    let from = text.line_start_offset(start);
    let to = match count {
        0 => {
            new.push('\n');
            from
        }
        _ => text.line_end_offset(start + count - 1),
    };
    all.replace(from..to, &new);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_jumps_first_and_accepts_there() {
        let far = Facts::default();
        assert_eq!(far.step(), Some(Step::Jump));
        let accepts = |facts: Facts| facts.step() == Some(Step::Accept);
        assert!(accepts(Facts {
            is_near: true,
            ..far
        }));
        assert!(accepts(Facts {
            jumped: true,
            ..far
        }));
        // After another one was accepted, it needs no jump if it was visible.
        let next = Facts {
            in_flow: true,
            ..far
        };
        assert!(
            !accepts(next)
                && accepts(Facts {
                    was_seen: true,
                    ..next
                })
        );
    }

    #[test]
    fn a_collapsed_change_opens_with_a_jump() {
        let near = Facts {
            collapses: true,
            is_near: true,
            ..Default::default()
        };
        assert!(near.is_collapsed() && near.step() == Some(Step::Jump));
        let jumped = Facts {
            jumped: true,
            ..near
        };
        assert!(!jumped.is_collapsed() && jumped.step() == Some(Step::Accept));
        assert!(
            !Facts {
                in_flow: true,
                ..near
            }
            .is_collapsed()
        );
        let place = Facts {
            only_jumps: true,
            ..near
        };
        assert!(!place.is_collapsed() && place.step() == Some(Step::Jump));
    }

    #[test]
    fn tab_still_indents_unless_changes_follow_each_other() {
        let near = Facts {
            indents: true,
            is_near: true,
            ..Default::default()
        };
        assert_eq!(near.step(), None);
        assert_eq!(
            Facts {
                in_flow: true,
                ..near
            }
            .step(),
            Some(Step::Accept)
        );
    }

    #[test]
    fn new_lines_take_the_place_of_old_ones() {
        let text = Rope::from("a\nb\nc");
        let lines = |lines: &[&str]| lines.iter().map(ToString::to_string).collect::<Vec<_>>();
        let new =
            |start, count, all: &[&str]| with_lines(&text, start, count, &lines(all)).to_string();
        assert_eq!(new(1, 1, &["x", "y"]), "a\nx\ny\nc");
        assert_eq!(new(1, 0, &["x"]), "a\nx\nb\nc");
        assert_eq!(new(0, 3, &["x"]), "x");
    }
}
