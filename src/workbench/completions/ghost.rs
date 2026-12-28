//! Grey text at the cursor that comes from suggestions. It shows what the
//! selected row of the list adds, or the best suggestion without any list.
use super::{follow::Cause, place::byte, *};
use gpui_kit::component::input::{EditorMode, InputModeKind};
use host::{Completion, InlineAction};

pub(super) struct Ghost {
    editor: Entity<EditorState>,
    offset: usize,
    text: String,
}

/// What a suggestion adds behind the cursor, if it keeps what is before it.
pub(super) fn tail<'a>(item: &'a Completion, leading: &str) -> Option<&'a str> {
    let typed = &leading[byte(leading, item.start)..];
    item.text().strip_prefix(typed)
}

fn rest<'a>(item: &'a Completion, leading: &str) -> Option<&'a str> {
    tail(item, leading).filter(|rest| !rest.is_empty())
}

/// The next suggestion that can be shown this way, `first` included.
fn shown(model: &Model, leading: &str, first: usize, back: bool) -> Option<usize> {
    let count = model.rows.len();
    let step = |ix: &usize| Some(if back { ix + count - 1 } else { ix + 1 } % count);
    std::iter::successors((first < count).then_some(first), step)
        .take(count)
        .find(|ix| (model.row(*ix)).is_some_and(|item| rest(&item.data, leading).is_some()))
}

/// How much of the grey text goes with its next word or line.
fn piece(text: &str, line: bool) -> usize {
    if line {
        return text.find('\n').map_or(text.len(), |at| at + 1);
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let first = text.starts_with(word);
    let end = text.find(|c| word(c) != first).unwrap_or(text.len());
    // Blanks stay with what is before them.
    let Some(blank) = text.find(char::is_whitespace) else {
        return end;
    };
    let after = text[blank..]
        .find(|c: char| !c.is_whitespace())
        .map_or(text.len(), |at| blank + at);
    end.min(after)
}

impl Completions {
    /// The grey text for a cursor.
    pub(in crate::workbench) fn ghost_text(&self, editor: EntityId, offset: usize) -> Option<&str> {
        let ghost = self.ghost.as_ref()?;
        let same = ghost.editor.entity_id() == editor && ghost.offset == offset;
        same.then_some(&ghost.text)
    }

    /// Whether grey text is there instead of a list.
    pub(in crate::workbench) fn is_ghost(&self) -> bool {
        self.ghost.is_some() && self.menu.is_none()
    }
}

impl Workbench {
    pub(in crate::workbench) fn clear_ghost(&mut self, cx: &mut App) {
        if let Some(ghost) = self.completion.ghost.take() {
            let editor = ghost.editor;
            editor.update(cx, EditorMode::clear_inline_completion);
        }
    }

    /// Fits the grey text to the selected suggestion.
    pub(super) fn refresh_ghost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ghost) = self.ghost(window, cx) else {
            return self.clear_ghost(cx);
        };
        let (editor, offset) = (ghost.editor.clone(), ghost.offset);
        self.completion.ghost = Some(ghost);
        editor.update(cx, |state, cx| {
            // An empty text asks for the grey text without changing anything.
            EditorMode::on_text_typed(state, &(offset..offset), "", window, cx)
        });
    }

    fn ghost(&self, window: &Window, cx: &App) -> Option<Ghost> {
        let trigger = self.completion.trigger.as_ref()?;
        let doc = self.suggestion_editor(window, cx)?;
        let open = |menu: &Menu| menu.state == State::Open && !menu.choice;
        let (item, longer) = if trigger.quiet {
            (trigger.model.as_ref()?.row(trigger.chosen)?, None)
        } else if self.completion.menu.as_ref().is_some_and(open) && !self.inline.shown() {
            let item = self.completion.focused()?;
            let longer = self.completion.longer(&item.data);
            if longer.is_none() && !self.suggest_flag(doc, "editor.suggest.preview", false) {
                return None;
            }
            (item, longer)
        } else {
            return None;
        };
        if !Self::ends_line(doc, cx) || doc.editor.read(cx).selections().len() != 1 {
            return None;
        }
        let place = self.typing_place(doc, cx);
        let own = || rest(&item.data, &place.leading);
        Some(Ghost {
            editor: doc.editor.clone(),
            offset: doc.editor.read(cx).cursor(),
            text: longer.or_else(own)?.to_owned(),
        })
    }

    /// Shows the best suggestion as grey text.
    pub(super) fn show_quietly(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = (self.completion.trigger.as_ref()).and_then(|trigger| trigger.model.as_ref());
        let first = self.suggestion_editor(window, cx).and_then(|doc| {
            let model = model.filter(|_| !self.inline.shown())?;
            let first = self.remembered_row(model, doc, cx);
            shown(model, &self.typing_place(doc, cx).leading, first, false)
        });
        if let (Some(first), Some(trigger)) = (first, &mut self.completion.trigger) {
            trigger.chosen = first;
            self.refresh_ghost(window, cx);
        } else {
            // It can fit again after the next letter.
            self.clear_ghost(cx);
        }
    }

    /// Does what a command for grey text asks for.
    pub(in crate::workbench) fn ghost_action(
        &mut self,
        action: &InlineAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.completion.is_ghost() {
            return false;
        }
        match action {
            InlineAction::Trigger | InlineAction::Jump | InlineAction::CommitAlternativeAction => {
                return false;
            }
            InlineAction::Hide => {
                self.cancel_completion(cx);
            }
            InlineAction::ShowNext => self.step_ghost(false, window, cx),
            InlineAction::ShowPrevious => self.step_ghost(true, window, cx),
            InlineAction::Commit => {
                let trigger = self.completion.trigger.as_mut();
                if let Some((model, ix)) = trigger.and_then(|t| Some((t.model.take()?, t.chosen))) {
                    self.insert_item(model, ix, false, window, cx);
                }
            }
            InlineAction::AcceptNextWord => self.accept_piece(false, window, cx),
            InlineAction::AcceptNextLine => self.accept_piece(true, window, cx),
        }
        true
    }

    fn step_ghost(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.suggestion_editor(window, cx).and_then(|doc| {
            let trigger = self.completion.trigger.as_ref()?;
            let model = trigger.model.as_ref()?;
            let count = model.rows.len();
            let from = (trigger.chosen + if back { count - 1 } else { 1 }) % count;
            shown(model, &self.typing_place(doc, cx).leading, from, back)
        });
        if let (Some(next), Some(trigger)) = (next, &mut self.completion.trigger) {
            trigger.chosen = next;
            self.refresh_ghost(window, cx);
        }
    }

    /// Inserts a part of the grey text. What comes next is asked again.
    fn accept_piece(&mut self, line: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ghost) = &self.completion.ghost else {
            return;
        };
        let (at, part) = (ghost.offset, &ghost.text[..piece(&ghost.text, line)]);
        if part.len() == ghost.text.len() {
            self.ghost_action(&InlineAction::Commit, window, cx);
            return;
        }
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text) else {
            return;
        };
        let mut text = doc.text.to_string();
        text.insert_str(at, part);
        let caret = Rope::from(&text[..at + part.len()]).offset_to_position(at + part.len());
        let caret = Pos {
            line: caret.line as usize,
            character: caret.character as usize,
        };
        self.apply_snippet_text(text, vec![caret], None, &[], None, window, cx);
        self.note_input(Cause::Typed, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, start: usize) -> Completion {
        Completion {
            start,
            ..Completion::choice(1, label)
        }
    }

    #[test]
    fn grey_text_continues_what_is_there() {
        assert_eq!(rest(&item("console", 4), "    cons"), Some("ole"));
        assert_eq!(rest(&item("console", 4), "    "), Some("console"));
        // Other letters would have to change.
        assert_eq!(rest(&item("Console", 0), "cons"), None);
        assert_eq!(rest(&item("console", 0), "console"), None);
        assert_eq!(rest(&item("naïve", 2), "é naï"), Some("ve"));
        let snippet = Completion {
            insert: Some("for (${1:a}) {}".into()),
            plain: Some("for (a) {}".into()),
            ..item("for", 0)
        };
        assert_eq!(rest(&snippet, "fo"), Some("r (a) {}"));
    }

    #[test]
    fn parts_of_grey_text_end_after_a_word_or_line() {
        for (text, end) in [
            ("sole.log", 4),
            (".log(x)", 1),
            (" of list", 1),
            ("  of", 2),
            ("a b", 1),
            ("été", 5),
            ("", 0),
        ] {
            assert_eq!(piece(text, false), end, "{text:?}");
        }
        assert_eq!(piece("one two\nthree", true), 8);
        assert_eq!(piece("one two", true), 7);
    }
}
