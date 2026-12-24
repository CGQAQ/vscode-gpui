//! Expand from the original selection and follow the same chain back on shrink.
use super::*;
use gpui::App;
use gpui_kit::component::input::RopeExt;

mod local;

type Selection = (Pos, Pos);

/// So many ranges for one cursor and for all of them fit into a message.
const MOST_RANGES: usize = 256;
const MOST: usize = 20_000;

/// What the editor knows about the place of a cursor.
#[derive(serde::Serialize)]
struct Around {
    position: Pos,
    /// The text in brackets and more, from the inside out.
    brackets: Vec<[Pos; 2]>,
    /// The columns of the word, as its language has it.
    word: Option<[usize; 2]>,
}

#[derive(Default)]
pub(super) struct SmartSelect {
    sequence: u64,
    history: Option<History>,
}

/// A selection and what it grows to.
struct Chain {
    selections: Vec<Selection>,
    index: usize,
}

impl Chain {
    fn new(selection: Selection) -> Self {
        Self {
            selections: vec![selection],
            index: 0,
        }
    }

    fn extend(&mut self, ranges: impl IntoIterator<Item = host::TextRange>, steps: usize) {
        let (a, b) = self.selections[0];
        let (mut first, mut last) = (a.min(b), a.max(b));
        for host::TextRange { start, end } in ranges {
            if start <= first && last <= end && (start, end) != (first, last) {
                self.selections.push((start, end));
                (first, last) = (start, end);
            }
        }
        self.index = steps.min(self.selections.len() - 1);
    }

    fn step(&mut self, shrink: bool) {
        self.index = match shrink {
            true => self.index.saturating_sub(1),
            false => (self.index + 1).min(self.selections.len() - 1),
        };
    }

    /// The cursor is always at the end, as in VS Code.
    fn current(&self) -> Selection {
        let (a, b) = self.selections[self.index];
        (a.min(b), a.max(b))
    }
}

struct History {
    version: u64,
    /// One for each cursor.
    chains: Vec<Chain>,
    /// What the editor has selected since the last step.
    made: Vec<Selection>,
    // Coalesce repeated keystrokes while the provider is still working.
    pending_steps: Option<usize>,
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
            .is_some_and(|h| h.made[0] != selection)
        {
            self.reset_smart_select();
        }
    }

    fn selection_snapshot(&self, cx: &App) -> Option<(u64, Vec<Selection>)> {
        let doc = self.tabs.get(self.active)?.open_text()?;
        let state = doc.editor.read(cx);
        if self.picker.is_some() || state.is_composing() {
            return None;
        }
        let (first, others) = document::selections(state);
        Some((doc.version, [vec![first], others].concat()))
    }

    /// Select what the cursors have grown to.
    fn show_grown(&mut self, mut history: History, cx: &mut Context<Self>) {
        let all: Vec<_> = history.chains.iter().map(Chain::current).collect();
        let (first, others) = (all[0], &all[1..]);
        if others.is_empty() {
            self.set_selection(self.active, first.0, first.1, cx);
        } else if let Some(editor) = self.tabs[self.active].text_editor().cloned() {
            multi_cursor::set(&editor, first, others, cx);
        }
        // Those that touch each other are one now.
        history.made = self.selection_snapshot(cx).map_or(all, |(_, made)| made);
        self.smart_select.history = Some(history);
    }

    pub(super) fn smart_select(&mut self, shrink: bool, cx: &mut Context<Self>) {
        let Some((version, selections)) = self.selection_snapshot(cx) else {
            self.reset_smart_select();
            return;
        };
        self.cancel_completion(cx);
        self.dismiss_signature(cx);
        let is_same = |h: &mut History| h.version == version && h.made == selections;
        if let Some(mut history) = self.smart_select.history.take_if(is_same) {
            if let Some(steps) = &mut history.pending_steps {
                *steps = match shrink {
                    true => steps.saturating_sub(1),
                    false => steps.saturating_add(1),
                };
                self.smart_select.history = Some(history);
                return;
            }
            history
                .chains
                .iter_mut()
                .for_each(|chain| chain.step(shrink));
            self.show_grown(history, cx);
            return;
        }
        self.reset_smart_select();
        // Nothing is smaller now, but the next steps start from this place.
        let steps = usize::from(!shrink);
        let places: Vec<_> = selections.iter().map(|selection| selection.1).collect();
        let Some(mut around) = self.places_around(&places, cx) else {
            return;
        };
        let mut history = History {
            version,
            chains: selections.iter().copied().map(Chain::new).collect(),
            made: selections,
            pending_steps: Some(steps),
        };
        self.smart_select.sequence += 1;
        if let Some(path) = self.active_key()
            && self.host.is_some()
        {
            // Extensions know better than the brackets, if they know a language.
            let others = around.split_off(1);
            let mut message = json!(around[0]);
            message["type"] = json!("selectionRanges");
            message["session"] = json!(self.smart_select.sequence);
            message["path"] = json!(path);
            message["version"] = json!(version);
            message["others"] = json!(others);
            self.send(message);
            self.smart_select.history = Some(history);
            return;
        }
        for (chain, around) in history.chains.iter_mut().zip(&around) {
            chain.extend(self.local_ranges(around, cx), steps);
        }
        history.pending_steps = None;
        self.show_grown(history, cx);
    }

    fn places_around(&self, places: &[Pos], cx: &App) -> Option<Vec<Around>> {
        let doc = self.tabs[self.active].text()?;
        let rope = doc.editor.read(cx).text();
        let bytes: Vec<_> = places.iter().map(|at| at.byte(rope)).collect();
        let brackets = self.brackets.of(doc.editor.entity_id());
        let brackets = brackets.map(|all| all.read(cx).growing(rope, &bytes));
        let mut brackets = brackets.unwrap_or_default().into_iter();
        let rules = self.language_rules.get(doc.language());
        let most = MOST_RANGES.min(MOST / places.len());
        let around = places.iter().map(|&position| {
            let line = rope.slice_line(position.line).to_string();
            let word = rules.word_at(&line, position.character);
            let ranges = brackets.next().unwrap_or_default().into_iter().take(most);
            let ranges = ranges.map(|range| [range.start, range.end].map(|at| Pos::at(rope, at)));
            Around {
                position,
                brackets: ranges.collect(),
                word: word.map(|word| [word.start, word.end]),
            }
        });
        Some(around.collect())
    }

    /// For untitled files, and for all others without an extension host.
    fn local_ranges(&self, around: &Around, cx: &App) -> Vec<host::TextRange> {
        let Some(doc) = self.tabs[self.active].text() else {
            return vec![];
        };
        let rope = doc.editor.read(cx).text();
        let line = around.position.line;
        let place = |character| Pos { line, character }.byte(rope);
        let word = around.word.map(|[start, end]| place(start)..place(end));
        let brackets = around.brackets.iter();
        let brackets = brackets.map(|[start, end]| start.byte(rope)..end.byte(rope));
        let on = |key| self.settings.at(self.active_key(), key, doc.language()) != false;
        let rules = local::Rules {
            parts: on("editor.smartSelect.selectSubwords"),
            spaces: on("editor.smartSelect.selectLeadingAndTrailingWhitespace"),
        };
        let caret = around.position.byte(rope);
        let ranges = local::ranges(&doc.text, caret, word, brackets.collect(), &rules);
        let ranges = ranges.into_iter().map(|range| host::TextRange {
            start: Pos::at(rope, range.start),
            end: Pos::at(rope, range.end),
        });
        ranges.collect()
    }

    pub(super) fn selection_ranges(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<Vec<host::TextRange>>,
        cx: &mut Context<Self>,
    ) {
        if self.smart_select.sequence != session || self.active_key() != Some(path) {
            return;
        }
        let snapshot = self.selection_snapshot(cx);
        let is_same = |h: &mut History| {
            let now = snapshot.as_ref().map(|(version, made)| (*version, made));
            h.pending_steps.is_some() && h.version == version && now == Some((version, &h.made))
        };
        let Some(mut history) = self.smart_select.history.take_if(is_same) else {
            return;
        };
        let steps = history.pending_steps.take().unwrap_or(1);
        for (chain, items) in history.chains.iter_mut().zip(items) {
            chain.extend(items, steps);
        }
        self.show_grown(history, cx);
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
        let mut chain = Chain::new((pos(5), pos(2)));
        let ranges = [(2, 3), (2, 5), (1, 6), (2, 7), (0, 8)];
        let ranges = ranges.map(|(a, b)| host::TextRange {
            start: pos(a),
            end: pos(b),
        });
        chain.extend(ranges, 2);
        assert_eq!(
            chain.selections,
            [(pos(5), pos(2)), (pos(1), pos(6)), (pos(0), pos(8))]
        );
        assert_eq!(chain.current(), (pos(0), pos(8)));
        chain.step(false);
        assert_eq!(chain.index, 2);
        chain.step(true);
        chain.step(true);
        assert_eq!(chain.current(), (pos(2), pos(5)));
        chain.step(true);
        assert_eq!(chain.index, 0);
    }
}
