//! Expand from the original selection and follow the same chain back on shrink.
use super::*;
use gpui::App;
use gpui_kit::component::input::Rope;

type Selection = (Pos, Pos);

#[derive(Default)]
pub(super) struct SmartSelect {
    sequence: u64,
    history: Option<History>,
}

struct History {
    version: u64,
    selections: Vec<Selection>,
    index: usize,
    // Coalesce repeated keystrokes while the provider is still working.
    pending_steps: Option<usize>,
}

impl History {
    fn current(&self) -> Selection {
        self.selections[self.index]
    }

    fn extend(&mut self, ranges: impl IntoIterator<Item = host::TextRange>) {
        let (a, b) = self.selections[0];
        let (mut first, mut last) = (a.min(b), a.max(b));
        for host::TextRange { start, end } in ranges {
            if start <= first && last <= end && (start, end) != (first, last) {
                self.selections
                    .push(if a > b { (end, start) } else { (start, end) });
                (first, last) = (start, end);
            }
        }
        let steps = self.pending_steps.take().unwrap_or(1);
        self.index = steps.min(self.selections.len() - 1);
    }
}

// Untitled buffers and workspaces without an extension host stay local.
fn local_ranges(text: &str, caret: usize, rope: &Rope) -> Vec<host::TextRange> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..caret].trim_end_matches(word).len();
    let end = text.len() - text[caret..].trim_start_matches(word).len();
    let left = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let right = text[caret..].find('\n').map_or(text.len(), |n| n + caret);
    let line = &text[left..right];
    let trimmed = right - line.trim_start().len()..left + line.trim_end().len();
    [start..end, trimmed, left..right, 0..text.len()]
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| host::TextRange {
            start: Pos::at(rope, r.start),
            end: Pos::at(rope, r.end),
        })
        .collect()
}

impl Workbench {
    pub(super) fn reset_smart_select(&mut self) {
        if self
            .smart_select
            .history
            .take()
            .is_some_and(|h| h.pending_steps.is_some())
        {
            self.send(
                json!({"type":"dismissSelectionRanges", "session":self.smart_select.sequence}),
            );
        }
    }

    pub(super) fn check_smart_select(&mut self, selection: Selection) {
        if self
            .smart_select
            .history
            .as_ref()
            .is_some_and(|h| h.current() != selection)
        {
            self.reset_smart_select();
        }
    }

    fn selection_snapshot(&self, cx: &App) -> Option<(u64, Selection)> {
        let Tab::Doc(doc) = self.tabs.get(self.active)? else {
            return None;
        };
        let state = doc.editor.read(cx);
        if self.picker.is_some() || state.is_composing() || state.selections().len() != 1 {
            return None;
        }
        Some((doc.version, doc.current_selection(cx)))
    }

    pub(super) fn smart_select(&mut self, shrink: bool, cx: &mut Context<Self>) {
        let Some((version, selection)) = self.selection_snapshot(cx) else {
            self.reset_smart_select();
            return;
        };
        self.cancel_completion(cx);
        self.dismiss_signature(cx);
        if let Some(history) = &mut self.smart_select.history
            && history.version == version
            && history.current() == selection
        {
            if let Some(steps) = &mut history.pending_steps {
                if shrink {
                    *steps -= 1;
                    if *steps == 0 {
                        self.reset_smart_select();
                    }
                } else {
                    *steps = steps.saturating_add(1);
                }
                return;
            }
            history.index = if shrink {
                history.index.saturating_sub(1)
            } else {
                (history.index + 1).min(history.selections.len() - 1)
            };
            let (anchor, at) = history.current();
            self.set_selection(self.active, anchor, at, cx);
            return;
        }
        self.reset_smart_select();
        if shrink {
            return;
        }
        let mut history = History {
            version,
            selections: vec![selection],
            index: 0,
            pending_steps: Some(1),
        };
        self.smart_select.sequence += 1;
        if let Some(path) = self.active_path()
            && self.host.is_some()
        {
            self.send(
                json!({"type":"selectionRanges", "session":self.smart_select.sequence,
                "path":path, "version":version, "position":selection.1}),
            );
        } else if let Some(doc) = self.tabs[self.active].doc() {
            let rope = doc.editor.read(cx).text();
            history.extend(local_ranges(&doc.text, selection.1.byte(rope), rope));
            let (anchor, at) = history.current();
            self.set_selection(self.active, anchor, at, cx);
        }
        self.smart_select.history = Some(history);
    }

    pub(super) fn selection_ranges(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<host::TextRange>,
        cx: &mut Context<Self>,
    ) {
        if self.smart_select.sequence != session || self.active_path() != Some(path) {
            return;
        }
        let snapshot = self.selection_snapshot(cx);
        let Some(history) = &mut self.smart_select.history else {
            return;
        };
        if history.pending_steps.is_none()
            || history.version != version
            || snapshot != Some((version, history.current()))
        {
            return;
        }
        history.extend(items);
        let (anchor, at) = history.current();
        self.set_selection(self.active, anchor, at, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(character: usize) -> Pos {
        Pos { line: 0, character }
    }

    #[test]
    fn expansion_contains_both_ends_of_a_backwards_selection() {
        let mut h = History {
            version: 1,
            selections: vec![(pos(5), pos(2))],
            index: 0,
            pending_steps: Some(2),
        };
        h.extend(
            [(2, 3), (2, 5), (1, 6), (2, 7), (0, 8)].map(|(a, b)| host::TextRange {
                start: pos(a),
                end: pos(b),
            }),
        );
        assert_eq!(
            h.selections,
            [(pos(5), pos(2)), (pos(6), pos(1)), (pos(8), pos(0))]
        );
        assert_eq!(h.current(), (pos(8), pos(0)));
    }

    #[test]
    fn local_word_expansion_keeps_unicode_columns() {
        let text = "🐈 値_2 = true\n";
        let ranges = local_ranges(text, text.find('_').unwrap(), &Rope::from(text));
        assert_eq!((ranges[0].start, ranges[0].end), (pos(3), pos(6)));
        assert_eq!(ranges.last().unwrap().end.line, 1);
    }
}
