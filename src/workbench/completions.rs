//! A suggestion belongs to one editor snapshot. Only an explicit choice can
//! authorize the host to replace text, even if two requests use the same caret.
use super::*;
use gpui::App;
use std::ops::Range;

#[derive(Default)]
pub(super) struct Completions {
    next: u64,
    current: Option<Request>,
}

#[derive(PartialEq)]
enum Phase {
    Loading,
    Choosing,
    Resolving,
}

struct Request {
    session: u64,
    path: PathBuf,
    version: u64,
    selection: (Pos, Pos),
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
    fn completion_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let Tab::Doc(doc) = self.tabs.get(self.active)? else {
            return None;
        };
        (self.picker.is_none() && doc.editor.focus_handle(cx).is_focused(window)).then_some(doc)
    }

    pub(super) fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            return;
        }
        self.cancel_completion(window, cx);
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
            "version":version,"anchor":anchor,"position":position}));
        self.completion.current = Some(Request {
            session,
            path: path.clone(),
            version,
            selection: (anchor, position),
            phase: Phase::Loading,
        });
    }

    pub(super) fn cancel_completion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(request) = self.completion.current.take() else {
            return false;
        };
        self.send(json!({"type":"dismissCompletion", "session":request.session}));
        if matches!(self.picker, Some(Picker::Completions { .. })) {
            self.picker = None;
            if self.query.focus_handle(cx).is_focused(window) {
                self.focus_editor(window, cx);
            }
            cx.notify();
        }
        true
    }

    pub(super) fn suggestions(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<host::Completion>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = &self.completion.current else {
            return;
        };
        if request.session != session || request.phase != Phase::Loading {
            return;
        }
        if request.path != path
            || request.version != version
            || !self
                .completion_editor(window, cx)
                .is_some_and(|doc| request.matches(doc, cx))
        {
            self.cancel_completion(window, cx);
        } else if items.is_empty() {
            self.completion.current = None;
            self.message("info", "No suggestions.", cx);
        } else {
            self.completion.current.as_mut().unwrap().phase = Phase::Choosing;
            self.pick(Picker::Completions { session, items }, window, cx);
        }
    }

    pub(super) fn choose_completion(
        &mut self,
        session: u64,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = &self.completion.current else {
            return;
        };
        if request.session != session || request.phase != Phase::Choosing {
            return;
        }
        if let Some(index) = index
            && self
                .completion_editor(window, cx)
                .is_some_and(|doc| request.matches(doc, cx))
        {
            self.completion.current.as_mut().unwrap().phase = Phase::Resolving;
            self.send(json!({"type":"acceptCompletion","session":session,"index":index}));
        } else {
            self.cancel_completion(window, cx);
        }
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
            .take_if(|r| r.session == edit.session && r.phase == Phase::Resolving)
        else {
            return false;
        };
        let Some(doc) = self.completion_editor(window, cx) else {
            return false;
        };
        if request.path != edit.path
            || request.version != edit.version
            || !request.matches(doc, cx)
            || edit.text.len() > 16 * 1024 * 1024
            || edit.text.contains('\0')
        {
            return false;
        }
        let text = edit.text.replace("\r\n", "\n");
        let Some(caret) = caret_offset(&text, edit.position) else {
            return false;
        };
        let changed = doc.text.as_ref() != text;
        doc.editor.update(cx, |state, cx| {
            if changed {
                // One atomic replacement keeps additional edits and insertion
                // together in undo without resetting scroll to the top.
                let (range, insert) = replacement(&doc.text, &text);
                state.set_selected_range(range, cx);
                state.replace(insert.to_owned(), window, cx);
            }
            state.set_selected_range(caret..caret, cx);
        });
        // Publish both text and selection before the response. The completion
        // command may immediately read the editor or request another list.
        if changed {
            self.changed(self.active, window, cx);
        } else {
            self.send(json!({"type":"selection","path":edit.path,
                "anchor":edit.position,"activePosition":edit.position}));
        }
        true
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
