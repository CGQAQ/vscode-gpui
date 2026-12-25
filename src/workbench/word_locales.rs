//! The words of languages that write without spaces. The extension host finds
//! them, so a command for words waits until it knows those of its lines.
use super::cursor_motion::{
    locale_words::{Segments, span},
    words::Word,
};
use super::*;
use std::ops::Range;

const KEY: &str = "editor.wordSegmenterLocales";
/// How many lines to remember, and how long to wait for new ones.
const MANY: usize = 2000;
const PATIENCE: Duration = Duration::from_millis(500);

struct Held {
    id: String,
    args: Value,
    from_host: bool,
    /// An extension waits for the answer, once its request is known.
    request: Option<u64>,
    /// The text that it is for.
    editor: gpui::EntityId,
    version: u64,
}

#[derive(Default)]
pub(super) struct State {
    locales: Vec<String>,
    segments: Segments,
    sequence: u64,
    asked: Vec<String>,
    held: Vec<Held>,
}

impl settings::Settings {
    fn word_locales(&self, path: Option<&Path>, language: &str) -> Vec<String> {
        match self.at(path, KEY, language) {
            Value::String(one) if !one.is_empty() => vec![one.clone()],
            Value::Array(all) => (all.iter().filter_map(Value::as_str))
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// The lines around the cursors, and those next to them.
fn around(text: &str, heads: impl Iterator<Item = usize>) -> Vec<&str> {
    let mut lines = Vec::new();
    for at in heads {
        let line = span(text, at);
        if let Some(before) = line.start.checked_sub(1) {
            lines.push(&text[span(text, before)]);
        }
        let after = text[line.end..].find('\n').map(|ix| line.end + ix + 1);
        if let Some(after) = after {
            lines.push(&text[span(text, after)]);
        }
        lines.push(&text[line]);
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// The words from the offsets where they start and end.
fn words(offsets: &[usize], line: &str) -> std::rc::Rc<[Range<usize>]> {
    let pairs = offsets.as_chunks().0.iter().map(|&[from, to]| from..to);
    pairs
        .filter(|word| line.get(word.clone()).is_some())
        .collect()
}

impl Workbench {
    /// The text whose cursors a command moves.
    fn worded_text(&self) -> Option<(&Entity<EditorState>, &str, u64, Vec<String>)> {
        if self.commands_compare() {
            let (doc, uri) = self.compared_text()?;
            let (path, language) = self.comparison_language(uri);
            let locales = self.settings.word_locales(path.as_deref(), language);
            return Some((&doc.editor, doc.text.as_ref(), doc.version, locales));
        }
        let tab = self.tabs.get(self.active)?;
        Some(match (tab, tab.placed_text()) {
            (Tab::Virtual(doc), _) => (
                &doc.editor,
                doc.text.as_ref(),
                doc.version,
                self.settings.word_locales(None, &doc.language),
            ),
            (_, Some((doc, path))) => (
                &doc.editor,
                doc.text.as_ref(),
                doc.version,
                self.settings.word_locales(path, doc.language()),
            ),
            _ => return None,
        })
    }

    /// What the lines have for words, unless only separators matter.
    pub(super) fn word_segments(&self) -> Option<&Segments> {
        let known = &self.word_locales;
        (!known.locales.is_empty()).then_some(&known.segments)
    }

    /// Keeps a command for words until the host has found them.
    pub(super) fn waits_for_words(
        &mut self,
        id: &str,
        args: &Value,
        from_host: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((editor, text, version, locales)) = self.worded_text() else {
            return false;
        };
        let known = &self.word_locales;
        let same = known.locales == locales;
        let mut missing = Vec::new();
        if !locales.is_empty() {
            let state = editor.read(cx);
            // The command itself deals with a text that is not ready.
            if state.is_composing() || state.text().len() != text.len() {
                return false;
            }
            let heads = state.selections().into_iter();
            let heads = heads.map(|(range, back)| if back { range.start } else { range.end });
            missing = around(text, heads);
            missing.retain(|line| !(same && known.segments.0.contains_key(*line)));
        }
        let missing: Vec<String> = missing.into_iter().map(str::to_owned).collect();
        let editor = editor.entity_id();
        let known = &mut self.word_locales;
        if !same {
            known.locales.clone_from(&locales);
            known.segments = Segments::default();
        }
        if known.asked.is_empty() && missing.is_empty() {
            return false;
        }
        // Without extensions, nothing else may have started it.
        if self.host.is_none() && !self.start_host(w, cx) {
            return false;
        }
        let known = &mut self.word_locales;
        known.held.push(Held {
            id: id.into(),
            args: args.clone(),
            from_host,
            request: None,
            editor,
            version,
        });
        if known.asked.is_empty() {
            known.sequence += 1;
            known.asked = missing;
            let request = known.sequence;
            let message = json!({"type":"segmentWords","id":request,
                "locales":locales,"lines":known.asked});
            self.send(message);
            // Without an answer the usual words are better than none.
            cx.spawn_in(w, async move |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                let _ = this.update_here(cx, |app, w, cx| {
                    app.receive_words(request, Vec::new(), w, cx);
                });
            })
            .detach();
        }
        true
    }

    pub(super) fn receive_words(
        &mut self,
        id: u64,
        lines: Vec<Vec<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = &mut self.word_locales;
        if known.sequence != id || known.asked.is_empty() {
            return;
        }
        if known.segments.0.len() > MANY {
            known.segments = Segments::default();
        }
        let asked = std::mem::take(&mut known.asked);
        let late = lines.is_empty();
        for (ix, line) in asked.iter().enumerate() {
            let found = lines.get(ix).map_or(&[][..], Vec::as_slice);
            (known.segments.0).insert(line.clone(), words(found, line));
        }
        let held = std::mem::take(&mut known.held);
        // Something else can have changed the text before the first one.
        let version = held.first().map(|held| held.version);
        let same = self.worded_text().map(|(_, _, version, _)| version) == version;
        for held in held {
            let editor = self.worded_text().map(|(editor, ..)| editor.entity_id());
            let ok = same
                && editor == Some(held.editor)
                && if Word::parse(&held.id).is_some() {
                    self.move_cursor(&held.id, &held.args, held.from_host, w, cx)
                } else {
                    self.editor_command(&held.id, &held.args, held.from_host, w, cx)
                };
            if let Some(request) = held.request.filter(|id| !self.answers_later(*id)) {
                self.finish_command(&held.id, request, ok, w, cx);
            }
        }
        if late {
            // Ask for these again the next time.
            let known = &mut self.word_locales.segments.0;
            asked.iter().for_each(|line| drop(known.remove(line)));
        }
    }

    /// Whether the last command of an extension waits for words.
    pub(super) fn answers_later(&mut self, request: u64) -> bool {
        let last = self.word_locales.held.last_mut();
        let Some(held) = last.filter(|held| held.from_host && held.request.is_none()) else {
            return false;
        };
        held.request = Some(request);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_beside_the_cursors_are_needed_too() {
        let text = "one\ntwo\n\nfour\nfive";
        assert_eq!(around(text, [0].into_iter()), ["one", "two"]);
        assert_eq!(around(text, [9].into_iter()), ["", "five", "four"]);
        assert_eq!(around(text, [18, 14].into_iter()), ["five", "four"]);
        assert_eq!(around("", [0].into_iter()), [""]);
    }

    #[test]
    fn words_stay_inside_their_line() {
        assert_eq!(*words(&[0, 3, 4, 6], "abc de"), [0..3, 4..6]);
        assert!(words(&[0, 1, 3, 9, 3], "私は").is_empty());
    }

    #[test]
    fn one_language_can_stand_alone() {
        let mut settings = settings::Settings::default();
        assert!(settings.word_locales(None, "").is_empty());
        settings.user =
            json!({KEY: "ja", "[markdown]": {KEY: ["zh-CN", 3, "th"]}, "[c]": {KEY: ""}});
        assert_eq!(settings.word_locales(None, ""), ["ja"]);
        assert_eq!(settings.word_locales(None, "markdown"), ["zh-CN", "th"]);
        assert!(settings.word_locales(None, "c").is_empty());
    }
}
