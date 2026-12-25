//! Typed text on its way to an editor. An extension can take it over, as Vim
//! emulation does, and overtype mode replaces the text in front of the caret.
use super::*;
use auto_indent::blank;
use document::Ranges;
use editor_commands::edits;
use gpui::{
    App, Bounds, ClipboardItem, ElementInputHandler, EntityId, EntityInputHandler, InputHandler,
    Pixels, Point, TextInputConfiguration, UTF16Selection, WeakEntity,
};
use gpui_kit::component::input::{self, Rope, RopeExt};
use std::{collections::HashSet, ops::Range};

pub(super) const OVERTYPE: &str = "editor.action.toggleOvertypeInsertMode";

/// Commands with their arguments, in the form the host runs them.
type Commands = Vec<(&'static str, Value)>;

#[derive(Default)]
pub(super) struct Typing {
    /// Built-in commands that an extension registered itself.
    overrides: HashSet<String>,
    pub overtype: bool,
    composing: Option<Composing>,
    spaces: Spaces,
}

/// Undo stops at words: before the first space after a word, and before the
/// next word after several spaces.
#[derive(Default)]
struct Spaces {
    /// The editor with its length and caret after the last typed text.
    last: Option<(EntityId, usize, usize)>,
    /// How many spaces were typed there without a break.
    count: usize,
}

impl Spaces {
    /// Whether one undo should not take back this text together with the text
    /// before it.
    fn stops(&mut self, typed: &str, at: (EntityId, usize, usize)) -> bool {
        if self.last != Some(at) {
            self.count = usize::from(typed == " ");
            return false;
        }
        let before = std::mem::take(&mut self.count);
        if typed == " " {
            self.count = before + 1;
            return before == 0;
        }
        before > 1
    }
}

impl Typing {
    pub(super) fn set(&mut self, ids: Vec<String>) {
        self.overrides = ids.into_iter().collect();
    }

    pub(super) fn is_overridden(&self, id: &str) -> bool {
        self.overrides.contains(id)
    }
}

/// Text for an extension. Code OSS brackets composed text with two more
/// commands and replaces characters around the caret with one of its own.
fn commands(text: &str, caret: usize, replaced: Option<Range<usize>>, composed: bool) -> Commands {
    if composed {
        let mut commands = vec![("compositionStart", json!({}))];
        if !text.is_empty() {
            commands.push(("type", json!({"text":text})));
        }
        commands.push(("compositionEnd", json!({})));
        return commands;
    }
    match replaced {
        Some(range) if range.end == caret => vec![(
            "replacePreviousChar",
            json!({"text":text,"replaceCharCnt":caret.saturating_sub(range.start)}),
        )],
        Some(range) => vec![(
            "compositionType",
            json!({"text":text,"replacePrevCharCnt":caret.saturating_sub(range.start),
                "replaceNextCharCnt":range.end.saturating_sub(caret),"positionDelta":0}),
        )],
        None if text.is_empty() => vec![],
        None => vec![("type", json!({"text":text}))],
    }
}

impl Workbench {
    /// Whether an extension reads what is typed here. Extensions only know the
    /// selection of the active editor in the main window.
    fn is_read(&self, editor: &Entity<EditorState>, id: &str) -> bool {
        self.typing.is_overridden(id)
            && self.host.is_some()
            && self.tabs.get(self.active).and_then(Tab::editor) == Some(editor)
    }

    /// Run a shortcut's typing command where its new owner is.
    pub(super) fn extension_command(
        &self,
        editor: &Entity<EditorState>,
        id: &str,
        args: &Value,
    ) -> bool {
        let read = self.is_read(editor, id);
        if read {
            let args = if args.is_null() { &json!({}) } else { args };
            self.send(json!({"type":"typed","commands":[(id, args)]}));
        }
        read
    }

    /// Send typed text to the extension that asked for it. False means the
    /// editor should insert the text as usual.
    fn extension_typed(
        &mut self,
        editor: &Entity<EditorState>,
        commands: Commands,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_read(editor, "type") {
            return false;
        }
        if commands.is_empty() {
            return true;
        }
        self.selection_input.key(editor.entity_id(), cx);
        self.send(json!({"type":"typed","commands":commands}));
        true
    }

    /// Enter types a line break unless an extension wants to see it.
    pub(super) fn extension_enter(
        &mut self,
        editor: &Entity<EditorState>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        editor.focus_handle(cx).is_focused(w)
            && !editor.read(cx).is_composing()
            && self.extension_typed(editor, commands("\n", 0, None, false), cx)
    }

    pub(super) fn clipboard_editor(
        &self,
        target: gpui::EntityId,
        w: &Window,
        cx: &App,
    ) -> Option<Entity<EditorState>> {
        let own = self.tabs.get(self.active).and_then(Tab::text_editor);
        let editor = self.defaults_in_front(self.active).or(own)?;
        (editor.entity_id() == target
            && editor.focus_handle(cx).is_focused(w)
            && !editor.read(cx).is_composing())
        .then(|| editor.clone())
    }

    /// Copy the selection and let an extension's own command remove it.
    pub(super) fn extension_cut(
        &mut self,
        target: gpui::EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self
            .clipboard_editor(target, w, cx)
            .filter(|editor| self.is_read(editor, "cut"))
        else {
            return false;
        };
        self.send_key(&editor.focus_handle(cx), &input::Copy, w, cx);
        self.extension_command(&editor, "cut", &Value::Null)
    }

    /// Paste through an extension's own command, or with the settings.
    pub(super) fn take_paste(
        &mut self,
        target: gpui::EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.clipboard_editor(target, w, cx) else {
            return false;
        };
        let Some(new) = clipboard::read(self.clipboard_rules(&editor), cx) else {
            return false;
        };
        self.editor_command("paste", &new.arguments(), false, w, cx)
    }

    fn overtypes(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        self.typing.overtype && editor.read(cx).is_editable()
    }

    /// Type a half of a pair, or any text in overtype mode. False leaves the
    /// text to the editor.
    pub(super) fn take_typed(
        &mut self,
        editor: &Entity<EditorState>,
        typed: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        blank::clear(editor, blank::Reach::Typed, w, cx);
        self.type_pair(editor, typed, w, cx) || self.overtype(editor, typed, w, cx)
    }

    /// Replace the characters after each caret. False leaves the text to the
    /// editor.
    fn overtype(
        &mut self,
        editor: &Entity<EditorState>,
        typed: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.overtypes(editor, cx) || matches!(typed, "" | "\n" | "\r" | "\r\n") {
            return false;
        }
        let Some(target) = self.typing_target(editor) else {
            return false;
        };
        let state = editor.read(cx);
        let text = state.value();
        let carets = state.selections();
        let mut chars = typed.chars();
        let surrounds = match (chars.next(), chars.next()) {
            (Some(c), None) => self
                .language_rules
                .get(&target.language)
                .closing_for(c)
                .is_some(),
            _ => false,
        };
        if surrounds && carets.iter().any(|(range, _)| !range.is_empty()) {
            return false;
        }
        let mut spans = carets
            .into_iter()
            .map(|(range, _)| (range, typed.to_owned()))
            .collect::<Vec<_>>();
        edits::overtype(&text, &mut spans);
        let mut replaced = spans
            .iter()
            .map(|(range, typed)| (range.clone(), typed.len()))
            .collect::<Vec<_>>();
        replaced.sort_by_key(|(range, _)| range.start);
        editor.update(cx, |state, cx| {
            if let [(range, _)] = spans.as_slice() {
                let rope = state.text();
                let range = rope.offset_to_offset_utf16(range.start)
                    ..rope.offset_to_offset_utf16(range.end);
                state.replace_text_in_range(Some(range), typed, w, cx);
            } else {
                let ranges = spans.into_iter().map(|(range, _)| (range, false)).collect();
                state.set_selections(ranges, cx);
                state.replace_text_in_range(None, typed, w, cx);
            }
        });
        tracked::note(editor, document::Tracked::new(replaced), cx);
        true
    }

    pub(super) fn toggle_overtype(&mut self, cx: &mut Context<Self>) {
        self.typing.overtype = !self.typing.overtype;
        cx.notify();
    }
}

/// What was there before an input method began to show its text. The editor
/// shows it at one cursor only, in place of what was selected.
pub(super) struct Composing {
    editor: EntityId,
    text: Rope,
    cursors: Ranges,
    replaced: String,
}

/// Stands in front of the editor's own input handler, so all text the
/// platform produces passes here: keys, dead keys and input methods alike.
struct Interceptor {
    editor: Entity<EditorState>,
    inner: ElementInputHandler<EditorState>,
    owner: WeakEntity<Workbench>,
}

/// Text input for one editor, by way of an extension, the rules for pairs or
/// overtype mode.
pub(super) fn interceptor(
    editor: &Entity<EditorState>,
    owner: WeakEntity<Workbench>,
    bounds: Bounds<Pixels>,
) -> impl InputHandler + use<> {
    Interceptor {
        inner: ElementInputHandler::new(bounds, editor.clone()),
        editor: editor.clone(),
        owner,
    }
}

impl Interceptor {
    fn place(&self, cx: &App) -> (EntityId, usize, usize) {
        let state = self.editor.read(cx);
        let ranges = state.selections();
        let caret = ranges.first().map_or(0, |(range, _)| range.end);
        (self.editor.entity_id(), state.text().len(), caret)
    }

    /// End what one undo takes back, if this text begins something new.
    fn stop_undo(&self, typed: &str, cx: &mut App) {
        let at = self.place(cx);
        let owner = &self.owner;
        let stops = owner.update(cx, |app, _| app.typing.spaces.stops(typed, at));
        if stops.unwrap_or(false) {
            // The editor begins a new step after every selection.
            self.editor.update(cx, |state, cx| {
                state.set_selections(state.selections(), cx);
            });
        }
    }

    fn is_read(&self, cx: &App) -> bool {
        self.owner
            .read_with(cx, |app, _| app.is_read(&self.editor, "type"))
            .unwrap_or(false)
    }

    /// The text an input method shows while it is composing.
    fn preview(&mut self, w: &mut Window, cx: &mut App) -> Option<String> {
        let range = self.inner.marked_text_range(w, cx)?;
        self.inner.text_for_range(range, &mut None, w, cx)
    }

    /// Remember the cursors for the text that an input method ends with.
    fn begin_preview(&mut self, cx: &mut App) {
        let state = self.editor.read(cx);
        let text = state.text().clone();
        let replaced = text.slice(state.selected_range()).to_string();
        let composing = Composing {
            editor: self.editor.entity_id(),
            cursors: state.selections(),
            text,
            replaced,
        };
        let _ = self.owner.update(cx, |app, _| {
            app.typing.composing = Some(composing);
        });
    }

    /// Take back what an input method shows, and return to the cursors from
    /// before that.
    fn end_preview(&mut self, w: &mut Window, cx: &mut App) -> Option<String> {
        let text = self.preview(w, cx);
        self.inner.marked_text_range(w, cx)?;
        let before = self.owner.update(cx, |app, _| app.typing.composing.take());
        let before = before.ok().flatten();
        let before = before.filter(|before| before.editor == self.editor.entity_id());
        let replaced = before.as_ref().map_or("", |before| &before.replaced);
        self.inner
            .replace_and_mark_text_in_range(None, replaced, None, w, cx);
        self.inner.unmark_text(w, cx);
        if let Some(before) = before {
            self.editor.update(cx, |state, cx| {
                if *state.text() == before.text {
                    state.set_selections(before.cursors, cx);
                }
            });
        }
        text
    }

    /// Whether some text can do more than appear at the cursors.
    fn is_special(&self, text: &str, cx: &App) -> bool {
        self.owner
            .read_with(cx, |app, cx| {
                app.overtypes(&self.editor, cx)
                    || app.is_half_of_pair(&self.editor, text)
                    || blank::is_pending(&self.editor, cx)
            })
            .unwrap_or(false)
    }

    fn take(&self, text: &str, w: &mut Window, cx: &mut App) -> bool {
        self.owner
            .update(cx, |app, cx| app.take_typed(&self.editor, text, w, cx))
            .unwrap_or(false)
    }

    /// Insert a text the way the platform wants it.
    fn insert(&mut self, range: Option<Range<usize>>, text: &str, w: &mut Window, cx: &mut App) {
        if self.is_special(text, cx) {
            let composed = self.end_preview(w, cx).is_some();
            if (composed || range.is_none()) && self.take(text, w, cx) {
                return;
            }
            let range = range.filter(|_| !composed);
            return self.inner.replace_text_in_range(range, text, w, cx);
        }
        if range.is_none() {
            // The text goes to every cursor, like any other.
            self.end_preview(w, cx);
        }
        self.inner.replace_text_in_range(range, text, w, cx);
    }

    fn send(&self, commands: Commands, cx: &mut App) -> bool {
        self.owner
            .update(cx, |app, cx| {
                app.extension_typed(&self.editor, commands, cx)
            })
            .unwrap_or(false)
    }
}

impl InputHandler for Interceptor {
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut App,
    ) {
        if self.is_read(cx) {
            let composed = self.end_preview(w, cx).is_some();
            let caret = self
                .inner
                .selected_text_range(false, w, cx)
                .map(|selection| selection.range);
            let replaced = range.clone().filter(|range| Some(range) != caret.as_ref());
            let caret = caret.map_or(0, |range| range.end);
            if !self.send(commands(text, caret, replaced, composed), cx) {
                self.inner.replace_text_in_range(range, text, w, cx);
            }
            return;
        }
        let is_plain = range.is_none() && self.inner.marked_text_range(w, cx).is_none();
        if is_plain {
            self.stop_undo(text, cx);
        }
        self.insert(range, text, w, cx);
        let at = is_plain.then(|| self.place(cx));
        let _ = (self.owner).update(cx, |app, _| app.typing.spaces.last = at);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut App,
    ) {
        // Composing replaces the selection and drops other carets, but only
        // the extension knows what the final text is meant to do.
        if self.inner.marked_text_range(w, cx).is_none() {
            let selections = self.editor.read(cx).selections();
            if self.is_read(cx)
                && !matches!(selections.as_slice(), [(range, _)] if range.is_empty())
            {
                return;
            }
            if range.is_none() && !text.is_empty() {
                self.begin_preview(cx);
            } else {
                let _ = self.owner.update(cx, |app, _| app.typing.composing = None);
            }
        } else if range.is_none() && text.is_empty() {
            // Nothing comes of it.
            self.end_preview(w, cx);
            return;
        }
        self.inner
            .replace_and_mark_text_in_range(range, text, selected, w, cx);
    }

    fn unmark_text(&mut self, w: &mut Window, cx: &mut App) {
        let read = self.is_read(cx);
        let preview = self.preview(w, cx);
        let is_special = preview.is_some_and(|text| self.is_special(&text, cx));
        if let Some(text) = self.end_preview(w, cx) {
            if read {
                self.send(commands(&text, 0, None, true), cx);
            } else if !(is_special && self.take(&text, w, cx)) {
                self.inner.replace_text_in_range(None, &text, w, cx);
            }
            return;
        }
        self.inner.unmark_text(w, cx);
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled: bool,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.inner.selected_text_range(ignore_disabled, w, cx)
    }

    fn marked_text_range(&mut self, w: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.inner.marked_text_range(w, cx)
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.inner.text_for_range(range, adjusted, w, cx)
    }

    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut App) {
        self.inner.paste(item, w, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.inner.bounds_for_range(range, w, cx)
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut App,
    ) -> Vec<Bounds<Pixels>> {
        self.inner.selection_bounds_for_range(range, w, cx)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.inner.character_index_for_point(point, w, cx)
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, w: &mut Window, cx: &mut App) {
        self.inner.set_selected_text_range(range, w, cx);
    }

    fn element_bounds(&mut self, w: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.inner.element_bounds(w, cx)
    }

    fn text_length_utf16(&mut self, w: &mut Window, cx: &mut App) -> Option<usize> {
        self.inner.text_length_utf16(w, cx)
    }

    fn accepts_text_input(&mut self, w: &mut Window, cx: &mut App) -> bool {
        self.inner.accepts_text_input(w, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, w: &mut Window, cx: &mut App) -> bool {
        self.inner.prefers_ime_for_printable_keys(w, cx)
    }

    fn text_input_configuration(&mut self, w: &mut Window, cx: &mut App) -> TextInputConfiguration {
        self.inner.text_input_configuration(w, cx)
    }

    fn text_input_editable_range(&mut self, w: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.inner.text_input_editable_range(w, cx)
    }
}

/// Paint nothing, but take over text input after the editor asked for it. GPUI
/// gives the platform the handler that was registered last.
pub(super) fn layer(
    editor: &Entity<EditorState>,
    owner: WeakEntity<Workbench>,
) -> impl IntoElement + use<> {
    let editor = editor.clone();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let bounds = editor.read(cx).text_bounds().unwrap_or(bounds);
            let handler = interceptor(&editor, owner, bounds);
            w.handle_input(&editor.focus_handle(cx), handler, cx);
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_stops_at_words() {
        let id = EntityId::from(1);
        let stops = |typed: &str| {
            let mut spaces = Spaces::default();
            let mut at = (id, 10, 4);
            let mut parts = vec![String::new()];
            for c in typed.chars() {
                let c = c.to_string();
                if spaces.stops(&c, at) {
                    parts.push(String::new());
                }
                parts.last_mut().unwrap().push_str(&c);
                at = (id, at.1 + 1, at.2 + 1);
                spaces.last = Some(at);
            }
            parts
        };
        assert_eq!(stops("ab cd ef"), ["ab", " cd", " ef"]);
        assert_eq!(stops("ab  cd"), ["ab", "  ", "cd"]);
        assert_eq!(stops(" a"), [" a"]);
        // The editor stops by itself where the cursor went somewhere else.
        let mut spaces = Spaces::default();
        assert!(!spaces.stops("a", (id, 10, 4)));
        spaces.last = Some((id, 11, 5));
        assert!(!spaces.stops(" ", (id, 11, 2)));
        assert!(!spaces.stops(" ", (id, 12, 3)));
    }

    #[test]
    fn typed_text_becomes_the_commands_of_code_oss() {
        let run = |text, caret, replaced, composed| {
            json!(commands(text, caret, replaced, composed)).to_string()
        };
        assert_eq!(run("a", 3, None, false), r#"[["type",{"text":"a"}]]"#);
        assert_eq!(run("", 3, None, false), "[]");
        assert_eq!(
            run("é", 3, None, true),
            r#"[["compositionStart",{}],["type",{"text":"é"}],["compositionEnd",{}]]"#
        );
        assert_eq!(
            run("", 3, None, true),
            r#"[["compositionStart",{}],["compositionEnd",{}]]"#
        );
        // An accent menu replaces the letter before the caret.
        assert_eq!(
            run("é", 3, Some(2..3), false),
            r#"[["replacePreviousChar",{"text":"é","replaceCharCnt":1}]]"#
        );
        assert_eq!(
            run("the", 3, Some(1..5), false),
            r#"[["compositionType",{"text":"the","replacePrevCharCnt":2,"replaceNextCharCnt":2,"positionDelta":0}]]"#
        );
    }
}
