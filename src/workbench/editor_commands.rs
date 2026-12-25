//! Built-in text editor commands from Code OSS that work on the active editor.
//! Shortcuts, the command palette and extensions share this one entry point,
//! and extensions may read the result as soon as the command returns.
pub(super) mod edits;
mod placed;
mod scroll;
mod words;

use super::*;
pub(super) use edits::Change;
use edits::Edit;
use gpui::EntityInputHandler;
use gpui_kit::component::input::{self, RopeExt};
use placed::Placed;
use scroll::Scroll;
use std::ops::Range;
use words::Deletion;

pub(super) use document::Ranges;
pub(super) const LIMIT: usize = document::MOST;
const SET_ANCHOR: &str = "editor.action.setSelectionAnchor";
const GO_TO_ANCHOR: &str = "editor.action.goToSelectionAnchor";
const SELECT_ANCHOR: &str = "editor.action.selectFromAnchorToCursor";
pub(super) const CANCEL_ANCHOR: &str = "editor.action.cancelSelectionAnchor";

/// Default keys that differ by platform or belong to commands without a
/// palette entry, as (command, macOS, Windows and Linux).
const KEYS: &[(&str, &str, &str)] = &[
    ("deleteWordLeft", "alt-backspace", "ctrl-backspace"),
    ("deleteWordRight", "alt-delete", "ctrl-delete"),
    ("deleteWordPartLeft", "ctrl-alt-backspace", ""),
    ("deleteWordPartRight", "ctrl-alt-delete", ""),
    ("lineBreakInsert", "ctrl-o", ""),
    ("editor.action.transposeLetters", "ctrl-t", ""),
    (typing::OVERTYPE, "cmd-alt-o", "insert"),
    ("scrollLineUp", "ctrl-pageup", "ctrl-up"),
    ("scrollLineDown", "ctrl-pagedown", "ctrl-down"),
    ("scrollPageUp", "cmd-pageup", "alt-pageup"),
    ("scrollPageDown", "cmd-pagedown", "alt-pagedown"),
];
// Linux desktops commonly take these for themselves, so Code OSS leaves them.
const COLUMN_KEYS: &[(&str, &str)] = &[
    ("cursorColumnSelectLeft", "cmd-alt-shift-left"),
    ("cursorColumnSelectRight", "cmd-alt-shift-right"),
    ("cursorColumnSelectUp", "cmd-alt-shift-up"),
    ("cursorColumnSelectDown", "cmd-alt-shift-down"),
    ("cursorColumnSelectPageUp", "cmd-alt-shift-pageup"),
    ("cursorColumnSelectPageDown", "cmd-alt-shift-pagedown"),
];

pub(crate) fn keys(
    os: gpui::OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    use gpui::OperatingSystem::{Linux, Mac};
    let mac = os == Mac;
    KEYS.iter()
        .map(move |&(id, on_mac, other)| (id, if mac { on_mac } else { other }))
        .filter(|(_, key)| !key.is_empty())
        .chain(COLUMN_KEYS.iter().copied().filter(move |_| os != Linux))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Undo,
    Redo,
    SelectAll,
    Backspace,
    Delete,
    Outdent,
}

#[derive(Debug, PartialEq)]
enum Action {
    Scroll(Scroll),
    Reveal {
        line: usize,
        kind: u8,
    },
    Delete(Deletion),
    Edit(Edit),
    LineBreak,
    // Every line, or only the selected ones.
    Reindent {
        selected: bool,
    },
    Type(String),
    // UTF-16 lengths around the caret, then how far the caret moves.
    Compose {
        text: String,
        before: usize,
        after: usize,
        delta: isize,
    },
    Paste(clipboard::Text),
    Key(Key),
    Columns,
    CursorUndo(bool),
    SetAnchor,
    GoToAnchor,
    SelectAnchor,
    CancelAnchor,
    ExpandLines,
    Cancel,
    Select((Pos, Pos)),
    Placed(Placed),
    Nothing,
}

impl Action {
    fn parse(id: &str, args: &Value) -> Option<Self> {
        if let Some(scroll) = Scroll::parse(id, args) {
            return Some(Self::Scroll(scroll));
        }
        if let Some(delete) = Deletion::parse(id) {
            return Some(Self::Delete(match delete {
                Deletion::Inside { .. } => Deletion::Inside {
                    only_word: args["onlyWord"] == true,
                },
                other => other,
            }));
        }
        let id = id.strip_prefix("default:").unwrap_or(id);
        if let Some(edit) = Edit::parse(id) {
            return Some(Self::Edit(edit));
        }
        let text = || args["text"].as_str().map(str::to_owned);
        let count = |key: &str| match &args[key] {
            Value::Null => Some(0),
            value => value.as_u64().map(|n| n as usize),
        };
        Some(match id {
            "revealLine" => Self::Reveal {
                line: match &args["lineNumber"] {
                    Value::String(line) => line.trim().parse::<i64>().ok()?,
                    line => line.as_f64()? as i64,
                }
                .max(0) as usize,
                kind: match args["at"].as_str() {
                    Some("top") => 3,
                    Some("center") => 1,
                    Some("bottom") => 4,
                    _ => 0,
                },
            },
            "type" => Self::Type(text()?),
            "replacePreviousChar" => Self::Compose {
                text: text()?,
                before: count("replaceCharCnt")?,
                after: 0,
                delta: 0,
            },
            "compositionType" => Self::Compose {
                text: text()?,
                before: count("replacePrevCharCnt")?,
                after: count("replaceNextCharCnt")?,
                delta: match &args["positionDelta"] {
                    Value::Null => 0,
                    delta => delta.as_i64()? as isize,
                },
            },
            "compositionStart" | "compositionEnd" => Self::Nothing,
            "lineBreakInsert" => Self::LineBreak,
            "editor.action.reindentlines" => Self::Reindent { selected: false },
            "editor.action.reindentselectedlines" => Self::Reindent { selected: true },
            "paste" => Self::Paste(clipboard::Text {
                text: text()?.replace("\r\n", "\n"),
                each: args["multicursorText"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|text| text.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?,
                line: args["pasteOnNewLine"] == true,
                block: args["isBlock"] == true,
            }),
            "undo" => Self::Key(Key::Undo),
            "redo" => Self::Key(Key::Redo),
            "editor.action.selectAll" => Self::Key(Key::SelectAll),
            "deleteLeft" => Self::Key(Key::Backspace),
            "deleteRight" => Self::Key(Key::Delete),
            "outdent" => Self::Key(Key::Outdent),
            "cursorUndo" => Self::CursorUndo(true),
            "cursorRedo" => Self::CursorUndo(false),
            SET_ANCHOR => Self::SetAnchor,
            GO_TO_ANCHOR => Self::GoToAnchor,
            SELECT_ANCHOR => Self::SelectAnchor,
            CANCEL_ANCHOR => Self::CancelAnchor,
            "expandLineSelection" => Self::ExpandLines,
            "cancelSelection" => Self::Cancel,
            "setSelection" => {
                let at = |line: &str, column: &str| {
                    let number = |key: &str| args["selection"][key].as_u64()?.checked_sub(1);
                    Some(Pos {
                        line: number(line)? as usize,
                        character: number(column)? as usize,
                    })
                };
                Self::Select((
                    at("selectionStartLineNumber", "selectionStartColumn")?,
                    at("positionLineNumber", "positionColumn")?,
                ))
            }
            id if cursor_motion::column_select::handles(id) => Self::Columns,
            id if placed::handles(id) => {
                Placed::parse(id, args).map_or(Self::Nothing, Self::Placed)
            }
            _ => return None,
        })
    }

    fn edits(&self) -> bool {
        matches!(
            self,
            Self::Delete(_)
                | Self::Edit(_)
                | Self::LineBreak
                | Self::Reindent { .. }
                | Self::Type(_)
                | Self::Compose { .. }
                | Self::Paste(_)
                | Self::Key(Key::Undo | Key::Redo | Key::Backspace | Key::Delete | Key::Outdent)
        )
    }
}

/// Commands a shortcut or the palette can run without arguments.
pub(crate) fn handles(id: &str) -> bool {
    Action::parse(id, &Value::Null).is_some()
}

fn head((range, reversed): &(Range<usize>, bool)) -> usize {
    if *reversed { range.start } else { range.end }
}

/// Whole lines from the start of each selection to the line after it.
fn whole_lines(text: &str, ranges: &Ranges) -> Ranges {
    ranges
        .iter()
        .map(|(range, _)| {
            let start = edits::line(text, range.start).start;
            let end = edits::line(text, range.end).end;
            (start..(end + 1).min(text.len()), false)
        })
        .collect()
}

/// Typed text reaches the editor in keystrokes, so brackets close and
/// suggestions open. Letters and spaces have no such effects of their own.
fn keystrokes(text: &str) -> Vec<&str> {
    let plain = |c: char| c.is_alphanumeric() || c == ' ' || !c.is_ascii();
    let mut result = Vec::new();
    let mut start = 0;
    let mut previous = None;
    for (at, c) in text.char_indices() {
        if at > 0 && !(plain(c) && previous.is_some_and(plain)) {
            result.push(&text[start..at]);
            start = at;
        }
        previous = Some(c);
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

pub(super) fn apply(
    editor: &Entity<EditorState>,
    change: Change,
    w: &mut Window,
    cx: &mut gpui::App,
) {
    let change = auto_indent::blank::join(editor, change, cx);
    let lengths = change
        .edits
        .iter()
        .map(|(range, text)| (range.clone(), text.len()));
    let edits = document::Tracked::new(lengths);
    // The editor would make one of selections that touch each other.
    let differ = |(a, new): &(Range<usize>, String), (b, other): &(Range<usize>, String)| {
        new != other || a.end == b.start && !new.is_empty()
    };
    if change
        .edits
        .windows(2)
        .any(|pair| differ(&pair[0], &pair[1]))
    {
        let (next, ranges) = change.apply(&editor.read(cx).value());
        tracked::apply(editor, &edits, &next, ranges, tracked::Keep::Reveal, w, cx);
        return;
    }
    let state = editor.read(cx);
    let before = (state.text().clone(), state.selections());
    let after = change.ranges.clone();
    editor.update(cx, |state, cx| {
        match change.edits.as_slice() {
            [] => {}
            // Undoing one deletion returns the caret, not a selection.
            [(range, text)] if text.is_empty() => {
                let rope = state.text();
                let range = rope.offset_to_offset_utf16(range.start)
                    ..rope.offset_to_offset_utf16(range.end);
                state.replace_text_in_range(Some(range), "", w, cx);
            }
            [(_, text), ..] => {
                let text = text.clone();
                let spans = change.edits.iter().map(|(r, _)| (r.clone(), false));
                state.set_selections(spans.collect(), cx);
                state.replace(text, w, cx);
            }
        }
        state.set_selections(change.ranges, cx);
    });
    if editor.read(cx).text().len() != before.0.len() || *editor.read(cx).text() != before.0 {
        tracked::remember(editor, before, after, cx);
    }
    tracked::note(editor, edits, cx);
}

impl Workbench {
    pub(super) fn editor_command(
        &mut self,
        id: &str,
        args: &Value,
        from_host: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // These can wait for the words of a language without spaces.
        if cursor_motion::words::Word::parse(id).is_some() && self.commands_compare() {
            return self.move_cursor(id, args, from_host, w, cx);
        }
        if self.suggest_command(id, args, w, cx)
            || self.find_in_editor(id, args, w, cx)
            || self.hover_command(id, args, w, cx)
            || self.code_action(id, args, cx)
            || self.read_comparison(id, args, w, cx)
        {
            return true;
        }
        let Some(action) = Action::parse(id, args) else {
            return false;
        };
        let tab = self.tabs.get(self.active);
        let Some((tab, doc)) = tab.and_then(|tab| Some((tab, tab.text()?))) else {
            return false;
        };
        let writable = tab.is_writable();
        let (editor, text) = (doc.editor.clone(), doc.text.clone());
        let state = editor.read(cx);
        if !from_host && !state.is_composing() && self.extension_command(&editor, id, args) {
            return true;
        }
        if state.is_composing()
            || state.value() != text
            || action.edits() && !(writable && state.is_editable())
        {
            return false;
        }
        if matches!(action, Action::Delete(_)) && self.waits_for_words(id, args, from_host, w, cx) {
            return true;
        }
        if from_host {
            self.selection_input.command(&editor);
        }
        let ranges = editor.read(cx).selections();
        let mut added = None;
        let change = match action {
            Action::Nothing => return true,
            Action::Scroll(scroll) => return self.scroll_editor(scroll, from_host, w, cx),
            Action::Columns => return self.select_columns(id, w, cx),
            Action::Reveal { line, kind } => {
                let line = line.min(editor.read(cx).text().lines_len().saturating_sub(1));
                let at = Pos { line, character: 0 };
                Self::reveal_editor(&editor, at, at, kind, cx);
                return true;
            }
            Action::CursorUndo(back) => return self.step_cursors(back, w, cx),
            Action::SetAnchor
            | Action::GoToAnchor
            | Action::SelectAnchor
            | Action::CancelAnchor => {
                let Some(marks) = self.marks() else {
                    return false;
                };
                let next = match (action, marks.anchor) {
                    (Action::SetAnchor, _) => {
                        let at = head(&ranges[0]);
                        marks.anchor = Some(at);
                        let at = Pos::at(editor.read(cx).text(), at);
                        let (line, column) = (at.line + 1, at.character + 1);
                        self.speak(&format!("Anchor set at {line}:{column}"), cx);
                        ranges
                    }
                    (_, None) => return true,
                    (Action::GoToAnchor, Some(at)) => vec![(at..at, false)],
                    (Action::SelectAnchor, Some(at)) => {
                        marks.anchor = None;
                        let head = head(&ranges[0]);
                        vec![(at.min(head)..at.max(head), head < at)]
                    }
                    (_, Some(_)) => {
                        marks.anchor = None;
                        ranges
                    }
                };
                self.select(&editor, next, w, cx);
                return true;
            }
            Action::ExpandLines => {
                self.select(&editor, whole_lines(&text, &ranges), w, cx);
                return true;
            }
            Action::Cancel => {
                let at = head(&self.oldest_selection(&editor, cx));
                self.select(&editor, vec![(at..at, false)], w, cx);
                return true;
            }
            Action::Select((anchor, active)) => {
                let rope = editor.read(cx).text();
                let (a, b) = (anchor.byte(rope), active.byte(rope));
                self.select(&editor, vec![(a.min(b)..a.max(b), a > b)], w, cx);
                return true;
            }
            Action::Placed(place) => return self.place_cursor(&editor, &text, place, w, cx),
            Action::Key(key) => return self.editor_key(&editor, key, w, cx),
            Action::Type(typed) => {
                if text.len() + typed.len() > LIMIT {
                    return false;
                }
                for part in keystrokes(&typed) {
                    if matches!(part, "\n" | "\r") && self.enter(&editor, w, cx) {
                        continue;
                    }
                    let old = document::Before::editor(editor.read(cx));
                    if !self.take_typed(&editor, part, w, cx) {
                        self.type_plain(&editor, part, w, cx);
                    }
                    let mut chars = part.chars();
                    if let (Some(typed), None) = (chars.next(), chars.next()) {
                        let new = editor.read(cx).value();
                        self.after_typing(&editor, &old, &new, typed, w, cx);
                    }
                }
                self.publish_typing(w, cx);
                return true;
            }
            Action::Delete(delete) => {
                let placed = self.tabs[self.active].placed_text();
                let (path, language) =
                    placed.map_or((None, ""), |(doc, path)| (path, doc.language()));
                let separators = self
                    .settings
                    .at(path, "editor.wordSeparators", language)
                    .as_str()
                    .unwrap_or(cursor_motion::words::DEFAULT_SEPARATORS);
                let rules = cursor_motion::locale_words::Rules {
                    separators,
                    segments: self.word_segments(),
                };
                let deleted = |item: &(Range<usize>, bool)| {
                    let caret = vec![item.clone()];
                    let pair = delete
                        .is_word_left()
                        .then(|| self.pairs_to_delete(&editor, &caret, cx))
                        .flatten();
                    match pair.and_then(|pairs| pairs.into_iter().next()) {
                        Some(pair) => pair,
                        None if item.0.is_empty() => delete.range(&text, item.0.start, rules),
                        None => item.0.clone(),
                    }
                };
                edits::delete(ranges.iter().map(deleted).collect())
            }
            Action::Edit(Edit::Cut) => {
                clipboard::cut(&text, &ranges, self.clipboard_rules(&editor))
            }
            Action::Edit(edit) => edit.apply(&text, &ranges),
            Action::LineBreak => {
                let spans = ranges.iter().map(|(range, _)| range.clone());
                match self.line_break_change(&editor, &text, spans, true) {
                    Some(change) => change,
                    None => return false,
                }
            }
            Action::Reindent { selected } => {
                match self.reindent_change(&editor, &text, &ranges, selected) {
                    Some(change) => change,
                    None => return false,
                }
            }
            Action::Paste(new) => {
                if text.len() + new.text.len().saturating_mul(ranges.len()) > LIMIT {
                    return false;
                }
                let rules = self.clipboard_rules(&editor);
                let change = clipboard::pasted(&text, &ranges, &new, rules);
                added = match change.edits.as_slice() {
                    [(range, text)] if ranges.len() == 1 => {
                        Some(range.start..range.start + text.len())
                    }
                    _ => None,
                };
                change
            }
            Action::Compose {
                text: typed,
                before,
                after,
                delta,
            } => {
                let rope = editor.read(cx).text();
                let mut change = edits::insert(
                    ranges
                        .iter()
                        .filter(|(range, _)| range.is_empty())
                        .map(|(range, _)| {
                            let at = Pos::at(rope, range.start);
                            let start = Pos {
                                character: at.character.saturating_sub(before),
                                ..at
                            };
                            let end = Pos {
                                character: at.character.saturating_add(after),
                                ..at
                            };
                            (start.byte(rope)..end.byte(rope), typed.clone())
                        })
                        .collect(),
                    true,
                );
                if change.edits.is_empty() {
                    return true;
                }
                if delta != 0 {
                    let mut next = rope.clone();
                    for (range, text) in change.edits.iter().rev() {
                        next.replace(range.clone(), text);
                    }
                    for (range, _) in &mut change.ranges {
                        let mut at = Pos::at(&next, range.start);
                        at.character = at.character.saturating_add_signed(delta);
                        let at = at.byte(&next);
                        *range = at..at;
                    }
                }
                change
            }
        };
        let changed = !change.edits.is_empty();
        apply(&editor, change, w, cx);
        w.focus(&editor.focus_handle(cx), cx);
        self.publish_command(changed, w, cx);
        if let Some(added) = added {
            self.tidy_paste(&editor, added, w, cx);
        }
        true
    }

    fn select(
        &mut self,
        editor: &Entity<EditorState>,
        ranges: Ranges,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Pos::at(editor.read(cx).text(), head(&ranges[0]));
        editor.update(cx, |state, cx| {
            state.unfold_at(
                lsp_types::Position::new(at.line as u32, at.character as u32),
                cx,
            );
            state.set_selections(ranges, cx);
        });
        w.focus(&editor.focus_handle(cx), cx);
        self.publish_command(false, w, cx);
    }

    fn place_cursor(
        &mut self,
        editor: &Entity<EditorState>,
        text: &str,
        place: Placed,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let rope = editor.read(cx).text();
        let mut ranges = editor.read(cx).selections();
        let placed = self.tabs[self.active].placed_text();
        let (path, language) = placed.map_or((None, ""), |(doc, path)| (path, doc.language()));
        match place {
            Placed::Columns {
                at,
                column,
                extends,
            } => {
                return self.place_columns(at, column, extends, w, cx);
            }
            Placed::Create { at, line } => {
                let count = ranges.len();
                let most = self.settings.most_cursors(path, language);
                ranges = placed::toggle(text, ranges, at.byte(rope), line);
                if ranges.len() > most.max(count) {
                    self.message("info", selecting::limited(most), cx);
                    return true;
                }
            }
            Placed::Word(at) => {
                let separators = self.settings.at(path, "editor.wordSeparators", language);
                let separators = separators.as_str();
                let separators = separators.unwrap_or(cursor_motion::words::DEFAULT_SEPARATORS);
                if let Some(last) = ranges.last_mut() {
                    *last = placed::select_word(text, last, at.byte(rope), separators);
                }
            }
        }
        self.select(editor, ranges, w, cx);
        true
    }

    fn marks(&mut self) -> Option<&mut document::Marks> {
        let doc = self.tabs.get_mut(self.active)?.text_mut()?;
        Some(&mut doc.marks)
    }

    pub(super) fn selection_anchor(&self, editor: &Entity<EditorState>) -> Option<usize> {
        let mut texts = self.tabs.iter().flat_map(Tab::texts);
        texts.find(|doc| doc.editor == *editor)?.marks.anchor
    }

    pub(super) fn editor_context(&self, editor: &Entity<EditorState>) -> &'static str {
        let has_anchor = self.selection_anchor(editor).is_some();
        match (has_anchor, self.selects_columns(editor)) {
            (true, true) => "CodeTextEditor SelectionAnchor ColumnSelection",
            (true, false) => "CodeTextEditor SelectionAnchor",
            (false, true) => "CodeTextEditor ColumnSelection",
            (false, false) => "CodeTextEditor",
        }
    }

    fn step_cursors(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) -> bool {
        // Record a movement that has not been observed yet, or it would be
        // lost from the history it belongs to.
        self.publish_command(false, w, cx);
        let tab = self.tabs.get(self.active);
        let Some(editor) = tab.and_then(Tab::text_editor).cloned() else {
            return false;
        };
        let state = editor.read(cx);
        let current = document::Cursors {
            selections: document::selections(state),
            scroll: state.scroll_y_f64(),
        };
        let Some(next) = self.marks().and_then(|marks| marks.step(back, current)) else {
            return true;
        };
        let (first, others) = next.selections;
        multi_cursor::set(&editor, first, &others, cx);
        editor.update(cx, |state, cx| state.set_scroll_y_f64(next.scroll, cx));
        w.focus(&editor.focus_handle(cx), cx);
        self.publish_command(false, w, cx);
        true
    }

    /// Answer an extension once the command's effect is there to read.
    pub(super) fn finish_command(
        &self,
        id: &str,
        request_id: u64,
        ok: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ok
            && matches!(
                Action::parse(id, &Value::Null),
                Some(Action::Key(Key::Undo | Key::Redo))
            )
        {
            cx.defer_here(w, move |app, _, _| app.reply(request_id, true, Value::Null));
        } else {
            self.reply(request_id, ok, Value::Null);
        }
    }

    fn editor_key(
        &mut self,
        editor: &Entity<EditorState>,
        key: Key,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let focus = editor.focus_handle(cx);
        if !focus.is_rendered(w) {
            return false;
        }
        if matches!(key, Key::Undo | Key::Redo) {
            // The line-ending history listens for these on the workbench
            // itself, which has to be free by then. It follows the focus.
            let app = cx.weak_entity();
            w.defer(cx, move |w, cx| {
                focus.focus(w, cx);
                if key == Key::Undo {
                    focus.dispatch_action(&input::Undo, w, cx);
                } else {
                    focus.dispatch_action(&input::Redo, w, cx);
                }
                let _ = app.update(cx, |app, cx| {
                    if app
                        .tabs
                        .get(app.active)
                        .is_some_and(|tab| tab.editor().is_some())
                    {
                        app.publish_typing(w, cx);
                    }
                });
            });
            return true;
        }
        let action: Box<dyn gpui::Action> = match key {
            Key::Undo | Key::Redo => return false,
            Key::SelectAll => Box::new(input::SelectAll),
            Key::Backspace => Box::new(input::Backspace),
            Key::Delete => Box::new(input::Delete),
            Key::Outdent => Box::new(input::OutdentInline),
        };
        let taken = match key {
            Key::Backspace => self.backspace(editor, w, cx),
            Key::Delete => self.delete(editor, w, cx),
            Key::Outdent => self.outdent(editor, w, cx),
            _ => false,
        };
        if !taken {
            self.send_key(&focus, action.as_ref(), w, cx);
        }
        if key == Key::SelectAll {
            self.publish_command(false, w, cx);
        } else {
            self.publish_typing(w, cx);
        }
        true
    }

    /// Unlike a command that rewrites text, typing keeps a snippet going.
    fn publish_typing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.tabs[self.active], Tab::Virtual(_)) {
            self.virtual_changed(self.active, None, w, cx);
        } else {
            self.changed(self.active, w, cx);
        }
        self.publish_command(false, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_checked_before_anything_moves() {
        let parse = |id: &str, args| Action::parse(id, &args);
        assert_eq!(
            parse("revealLine", json!({"lineNumber":"7","at":"bottom"})),
            Some(Action::Reveal { line: 7, kind: 4 })
        );
        assert_eq!(
            parse("revealLine", json!({"lineNumber":-3})),
            Some(Action::Reveal { line: 0, kind: 0 })
        );
        assert_eq!(parse("revealLine", json!({"lineNumber":"x"})), None);
        assert_eq!(parse("type", json!({"text":4})), None);
        assert_eq!(
            parse("default:type", json!({"text":"a"})),
            Some(Action::Type("a".into()))
        );
        assert_eq!(
            parse("paste", json!({"text":"a","multicursorText":[1]})),
            None
        );
        assert_eq!(
            parse("deleteInsideWord", json!({"onlyWord":true})),
            Some(Action::Delete(Deletion::Inside { only_word: true }))
        );
        assert_eq!(parse("setSelection", json!({"selection":{}})), None);
        assert_eq!(
            parse(
                "setSelection",
                json!({"selection":{"selectionStartLineNumber":2,"selectionStartColumn":1,
                    "positionLineNumber":1,"positionColumn":4}})
            ),
            Some(Action::Select((
                Pos {
                    line: 1,
                    character: 0
                },
                Pos {
                    line: 0,
                    character: 3
                }
            )))
        );
        // Commands that need arguments are not offered without them.
        assert!(!handles("type") && !handles("editorScroll") && handles("scrollLineUp"));
    }

    #[test]
    fn lines_expand_and_typed_text_splits_at_symbols() {
        let text = "one\ntwo\n\nlast";
        assert_eq!(
            whole_lines(text, &vec![(1..2, true), (4..8, false), (10..10, false)]),
            [(0..4, false), (4..9, false), (9..13, false)]
        );
        assert_eq!(
            keystrokes("foo bar(1)\n變數"),
            ["foo bar", "(", "1", ")", "\n", "變數"]
        );
        assert!(keystrokes("").is_empty());
    }

    #[test]
    fn host_offers_exactly_the_commands_handled_here() {
        let source = include_str!("../../host/src/editor-commands.mjs");
        let listed = source.split_once("]);").unwrap().0;
        let listed = listed.split('\'').skip(1).step_by(2).collect::<Vec<_>>();
        assert!(listed.len() > 50, "{listed:?}");
        let args = json!({"text":"a","to":"down","lineNumber":1,"selection":{
            "selectionStartLineNumber":1,"selectionStartColumn":1,
            "positionLineNumber":1,"positionColumn":1}});
        for id in listed {
            assert!(Action::parse(id, &args).is_some(), "{id}");
        }
        for os in [
            gpui::OperatingSystem::Mac,
            gpui::OperatingSystem::Windows,
            gpui::OperatingSystem::Linux,
        ] {
            for (id, _) in keys(os) {
                let here = handles(id) && source.contains(&format!("'{id}'"));
                assert!(here || id == typing::OVERTYPE, "{id}");
            }
        }
    }
}
