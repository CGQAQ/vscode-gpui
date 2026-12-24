//! Inlay hints are drawn into a line but are not part of its text. This is a
//! line that has them, for a screen reader. It has the keyboard while it is read.
use super::*;
use crate::workbench::{signals::Signal, view::roles::Spoken as _};
use gpui::{EntityId, IntoElement, Role, div, px};
use gpui_kit::component::input::RopeExt as _;
use lsp_types::{InlayHint, InlayHintLabel};
use std::collections::{HashMap, HashSet};

pub(super) const START: &str = "inlayHints.startReadingLineWithHint";
pub const STOP: &str = "inlayHints.stopReadingLineWithHint";
pub const CONTEXT: &str = "LineWithHints";

/// Nobody wants to hear more of a line than this many letters.
const LONGEST: usize = 750;

#[derive(Default)]
pub(super) struct LineHints {
    /// What extensions gave for each editor.
    known: HashMap<EntityId, Vec<InlayHint>>,
    reading: Option<Reading>,
}

struct Reading {
    editor: EntityId,
    text: String,
    focus: FocusHandle,
}

fn label(hint: &InlayHint) -> String {
    match &hint.label {
        InlayHintLabel::String(text) => text.clone(),
        InlayHintLabel::LabelParts(parts) => parts.iter().map(|part| &*part.value).collect(),
    }
}

/// `hints` has the places, counted in letters, in their order.
fn with_hints(line: &str, hints: &[(usize, String)]) -> String {
    let letters: Vec<_> = line.chars().collect();
    let (mut text, mut start) = (String::new(), 0);
    for (at, hint) in hints {
        let at = (*at).min(letters.len());
        if at > start {
            text.extend(&letters[start..at]);
            start = at;
        }
        if start > LONGEST {
            text.push('…');
            return text;
        }
        text += hint;
    }
    text.extend(&letters[start..]);
    text
}

impl Workbench {
    pub(super) fn line_hint_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == STOP {
            if self.line_hints.reading.take().is_some() {
                self.focus_editor(w, cx);
                cx.notify();
            }
            return;
        }
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor).cloned() else {
            return;
        };
        let state = editor.read(cx);
        let line = state.cursor_position().line as usize;
        let known = self.line_hints.known.get(&editor.entity_id());
        let known = known.into_iter().flatten();
        let mut hints: Vec<_> = known
            .filter(|hint| hint.position.line as usize == line)
            .map(|hint| (hint.position.character as usize, label(hint)))
            .collect();
        if hints.is_empty() {
            return self.signal(Signal::NoInlayHints, cx);
        }
        hints.sort_by_key(|(at, _)| *at);
        let text = with_hints(&state.text().slice_line(line).to_string(), &hints);
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        self.line_hints.reading = Some(Reading {
            editor: editor.entity_id(),
            text,
            focus,
        });
        cx.notify();
    }

    pub(super) fn reads_line_hints(&self) -> bool {
        self.line_hints.reading.is_some()
    }

    /// Whether one of these commands makes sense now.
    pub(super) fn offers_line_hints(&self, id: &str) -> bool {
        match id {
            START => self.layers.inlays.enabled,
            STOP => self.reads_line_hints(),
            _ => true,
        }
    }

    /// An extension has answered for what an editor shows.
    pub(super) fn keep_line_hints(&mut self, editor: EntityId, hints: &[InlayHint]) {
        let known = &mut self.line_hints.known;
        known.insert(editor, hints.to_vec());
        let shown: HashSet<_> = (self.tabs.iter().flat_map(Tab::texts))
            .map(|doc| doc.editor.entity_id())
            .collect();
        known.retain(|editor, _| shown.contains(editor));
    }

    /// The line is over when something else gets the keyboard.
    pub(super) fn sync_line_hints(&mut self, w: &Window) {
        let reading = &mut self.line_hints.reading;
        reading.take_if(|reading| !reading.focus.is_focused(w));
    }

    /// Nothing to see, but the keyboard is there.
    pub(super) fn line_hint_layer(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<impl IntoElement + use<>> {
        let reading = self.line_hints.reading.as_ref();
        let reading = reading.filter(|reading| reading.editor == editor.entity_id())?;
        Some(
            div()
                .id("line-with-hints")
                .named(Role::Document, reading.text.clone())
                .aria_description(locale::say("Code with Inlay Hint Information").to_owned())
                .key_context(CONTEXT)
                .track_focus(&reading.focus)
                .absolute()
                .bottom_0()
                .left_0()
                .size(px(1.)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_are_read_in_their_places() {
        let hint = |at: usize, text: &str| (at, text.to_owned());
        let hints = [hint(4, "size: "), hint(4, "in cm "), hint(99, " // end")];
        assert_eq!(with_hints("box(4)", &hints), "box(size: in cm 4) // end");
        assert_eq!(with_hints("größe(1)", &[hint(6, "n: ")]), "größe(n: 1)");
        assert_eq!(with_hints("a", &[]), "a");
        let long = "x".repeat(800);
        let read = with_hints(&long, &[hint(751, "a"), hint(760, "b")]);
        assert_eq!(read, format!("{}…", "x".repeat(751)));
    }
}
