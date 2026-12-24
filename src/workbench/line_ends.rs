//! Asks about characters that some programs take for the end of a line. The
//! editor and most compilers do not.
use super::*;
use gpui::PromptLevel;
use std::collections::{HashMap, HashSet};

pub(super) const KEY: &str = "editor.unusualLineTerminators";

/// Line separator and paragraph separator.
const UNUSUAL: [char; 2] = ['\u{2028}', '\u{2029}'];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    Ask,
    Remove,
    Keep,
}

impl Rule {
    fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("auto") => Self::Remove,
            Some("off") => Self::Keep,
            _ => Self::Ask,
        }
    }
}

fn has_unusual(text: &str) -> bool {
    text.contains("\u{2028}") || text.contains("\u{2029}")
}

/// What a text loses, and what is left of it.
fn without(text: &str) -> Option<(document::Tracked, String)> {
    let places = text.match_indices(UNUSUAL);
    let edits: Vec<_> = places.map(|(at, c)| (at..at + c.len(), 0)).collect();
    let is_unusual = !edits.is_empty();
    is_unusual.then(|| (document::Tracked::new(edits), text.replace(UNUSUAL, "")))
}

/// Documents by the number that they have in every view.
#[derive(Default)]
pub(super) struct Store {
    /// Those that a window has shown, with the setting of that time.
    seen: HashMap<u64, Rule>,
    /// Somebody wants to leave these alone.
    ignored: HashSet<u64>,
    asking: HashSet<u64>,
}

impl Workbench {
    /// Look at documents when a window shows them, and again after the
    /// setting has changed.
    pub(super) fn sync_line_ends(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let open: HashSet<_> = self
            .tabs
            .iter()
            .filter_map(Tab::doc)
            .map(|doc| doc.view_id)
            .collect();
        let store = &mut self.line_ends;
        store.seen.retain(|id, _| open.contains(id));
        store.ignored.retain(|id| open.contains(id));
        for group in 0..self.groups.len() {
            let index = self.groups.showing(group);
            let Some(doc) = index.and_then(|index| self.tabs.get(index)?.doc()) else {
                continue;
            };
            let (path, id) = (doc.path.as_deref(), doc.view_id);
            let rule = Rule::read(self.settings.at(path, KEY, doc.language()));
            if self.line_ends.seen.insert(id, rule) != Some(rule) && has_unusual(&doc.text) {
                cx.defer_here(w, move |app, w, cx| app.check_line_ends(id, w, cx));
            }
        }
    }

    /// Look at what an edit has brought into a document. Undoing brings back
    /// what somebody has just removed.
    pub(super) fn edited_line_ends(
        &mut self,
        index: usize,
        is_replayed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs[index].doc() else {
            return;
        };
        let id = doc.view_id;
        let is_seen = self.line_ends.seen.contains_key(&id);
        if is_seen && !is_replayed && has_unusual(&doc.text) {
            cx.defer_here(w, move |app, w, cx| app.check_line_ends(id, w, cx));
        }
    }

    fn line_ends_of(&self, id: u64) -> Option<(usize, &Document)> {
        let mut docs = self.tabs.iter().enumerate();
        docs.find_map(|(index, tab)| Some((index, tab.doc().filter(|doc| doc.view_id == id)?)))
    }

    fn check_line_ends(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some((index, doc)) = self.line_ends_of(id) else {
            return;
        };
        let can_edit = doc.readonly.is_none() && doc.editor.read(cx).is_editable();
        if !can_edit || self.line_ends.ignored.contains(&id) || !has_unusual(&doc.text) {
            return;
        }
        match self.line_ends.seen.get(&id) {
            None | Some(Rule::Keep) => return,
            Some(Rule::Remove) => return self.remove_line_ends(index, w, cx),
            Some(Rule::Ask) => {}
        }
        let detail = format!(
            "The file '{}' contains one or more unusual line terminator characters, like Line Separator (LS) or Paragraph Separator (PS).\n\nIt is recommended to remove them from the file. This can be configured via `{KEY}`.",
            doc.title
        );
        if !self.line_ends.asking.insert(id) {
            return;
        }
        let answer = w.ask(
            PromptLevel::Warning,
            "Detected unusual line terminators",
            Some(&detail),
            &["Remove Unusual Line Terminators", "Ignore"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.line_ends.asking.remove(&id);
                match app.line_ends_of(id) {
                    Some((index, _)) if answer == Ok(0) => app.remove_line_ends(index, w, cx),
                    Some(_) => {
                        app.line_ends.ignored.insert(id);
                    }
                    None => {}
                }
            });
        })
        .detach();
    }

    fn remove_line_ends(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs[index].doc_mut() else {
            return;
        };
        let state = doc.editor.read(cx);
        // Typing on brings the next look at the text.
        if state.is_composing() || state.value() != doc.text {
            return;
        }
        let Some((edits, text)) = without(&doc.text) else {
            return;
        };
        doc.snippet = None;
        let ranges = edits.follow(&state.selections());
        let editor = doc.editor.clone();
        let keep = tracked::Keep::Offset;
        self.edit_text(&editor, &edits, &text, ranges, keep, w, cx);
        self.changed(index, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unusual_line_ends_go() {
        assert!(without("a\r\nb\u{85}\n").is_none());
        let (edits, text) = without("a\u{2028}b\u{2029}\u{2028}\nc").unwrap();
        assert_eq!(text, "ab\nc");
        assert_eq!(edits.place(4, false), 1);
        assert_eq!(edits.place(5, false), 2);
        assert!(edits.fits("a\u{2028}b\u{2029}\u{2028}\nc", &text));
    }

    #[test]
    fn asks_unless_told_otherwise() {
        assert_eq!(Rule::read(&Value::Null), Rule::Ask);
        assert_eq!(Rule::read(&json!("prompt")), Rule::Ask);
        assert_eq!(Rule::read(&json!("auto")), Rule::Remove);
        assert_eq!(Rule::read(&json!("off")), Rule::Keep);
    }
}
