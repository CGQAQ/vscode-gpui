//! The commands that go through the fields of a snippet, and their keys.
use super::*;
use gpui::Keystroke;

const NEXT: &str = "jumpToNextSnippetPlaceholder";
const PREVIOUS: &str = "jumpToPrevSnippetPlaceholder";
const LEAVE: &str = "leaveSnippet";
const FINISH: &str = "acceptSnippet";

pub(super) const KEYS: [(&str, &str); 4] = [
    (NEXT, "tab"),
    (PREVIOUS, "shift-tab"),
    (LEAVE, "escape"),
    (LEAVE, "shift-escape"),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, NEXT | PREVIOUS | LEAVE | FINISH)
}

/// Where the cursor is in the fields of a snippet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Fields {
    pub on: bool,
    pub next: bool,
    pub previous: bool,
    pub choice: bool,
}

impl Fields {
    pub fn of(snippet: Option<&Snippet>) -> Self {
        let Some(snippet) = snippet else {
            return Self::default();
        };
        Self {
            on: true,
            next: !snippet.is_final(),
            previous: !snippet.is_first(),
            choice: snippet.choices().is_some(),
        }
    }

    /// Whether a command does something now.
    pub fn allows(&self, id: &str) -> bool {
        match id {
            NEXT => self.next,
            PREVIOUS => self.previous,
            LEAVE | FINISH => self.on,
            _ => false,
        }
    }

    fn command(&self, key: &Keystroke) -> Option<&'static str> {
        let held = key.modifiers;
        if held.control || held.alt || held.platform || held.function {
            return None;
        }
        let pressed = |keys: &str| match keys.strip_prefix("shift-") {
            Some(name) => held.shift && key.key == name,
            None => !held.shift && key.key == keys,
        };
        (KEYS.iter())
            .find(|(id, keys)| self.allows(id) && pressed(keys))
            .map(|(id, _)| *id)
    }
}

impl Workbench {
    pub(in crate::workbench) fn snippet_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || window.has_pending_keystrokes() {
            return false;
        }
        let doc = (self.tabs.get(self.active)).and_then(Tab::open_text);
        let Some(id) = doc.and_then(|doc| Fields::of(Some(doc.snippet.as_ref()?)).command(key))
        else {
            return false;
        };
        !self.takes_key(id, key, window, cx) && self.snippet_command(id, window, cx)
    }

    /// Runs a command for the fields. It does nothing outside of them.
    pub(super) fn snippet_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(doc) = (self.tabs.get_mut(self.active)).and_then(Tab::open_text_mut) else {
            return false;
        };
        let Some(snippet) = &mut doc.snippet else {
            return false;
        };
        let state = doc.editor.read(cx);
        if !Fields::of(Some(snippet)).allows(id)
            || !doc.editor.focus_handle(cx).is_focused(window)
            || state.is_composing()
        {
            return false;
        }
        if !snippet.contains(&state.selections()) {
            doc.snippet = None;
            return false;
        }
        match id {
            LEAVE => {
                let range = state.selected_range();
                doc.snippet = None;
                doc.editor
                    .update(cx, |state, cx| state.set_selected_range(range, cx));
                cx.notify();
            }
            FINISH => {
                snippet.finishes = true;
                self.advance_snippet(false, window, cx);
            }
            _ => self.advance_snippet(id == PREVIOUS, window, cx),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(text: &str, stops: Value) -> Snippet {
        Snippet::new(text, serde_json::from_value(stops).unwrap()).unwrap()
    }

    #[test]
    fn keys_go_only_where_a_field_is() {
        let mut two = snippet(
            "ab",
            json!([
                {"index": 1, "start": 0, "end": 1, "choices": ["a", "b"]},
                {"index": 2, "start": 1, "end": 2}, {"index": 0, "start": 2, "end": 2}
            ]),
        );
        let command =
            |fields: Fields, keys: &'static str| fields.command(&Keystroke::parse(keys).unwrap());
        let first = Fields::of(Some(&two));
        assert_eq!(command(first, "tab"), Some(NEXT));
        // Shift+Tab takes away an indentation there.
        assert_eq!(command(first, "shift-tab"), None);
        assert_eq!(command(first, "escape"), Some(LEAVE));
        assert_eq!(command(first, "shift-escape"), Some(LEAVE));
        assert_eq!(command(first, "ctrl-tab"), None);
        assert!(first.choice && !first.previous);

        two.advance(false);
        let second = Fields::of(Some(&two));
        assert_eq!(command(second, "shift-tab"), Some(PREVIOUS));
        assert!(second.previous && second.next && !second.choice);

        let none = Fields::of(None);
        assert_eq!(none, Fields::default());
        assert!(
            ["tab", "shift-tab", "escape"]
                .iter()
                .all(|key| command(none, key).is_none())
        );
        assert!(!none.allows(FINISH) && first.allows(FINISH));
    }
}
