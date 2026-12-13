//! GPUI owns the actual text undo stack. It exposes change events but no
//! slots for metadata edits. Keep a small parallel list only after an EOL
//! conversion. A text entry records the destination fingerprint, never a
//! second copy of the buffer. One GPUI undo can reverse a whole typing run.
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

enum Step {
    Toggle,
    Text { destination: u64, toggle: bool },
}

#[derive(Default)]
pub struct EolHistory {
    undo: VecDeque<Step>,
    redo: VecDeque<Step>,
    replaying: Option<bool>,
}

fn fingerprint(text: &str) -> u64 {
    let mut state = DefaultHasher::new();
    text.hash(&mut state);
    state.finish()
}

fn push(stack: &mut VecDeque<Step>, step: Step) {
    if stack.len() >= 512 {
        stack.pop_front();
    }
    stack.push_back(step);
}

impl EolHistory {
    pub fn push(&mut self) {
        self.replaying = None;
        self.redo.clear();
        push(&mut self.undo, Step::Toggle);
    }

    fn stacks(&mut self, undo: bool) -> (&mut VecDeque<Step>, &mut VecDeque<Step>) {
        if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        }
    }

    // Return true only when the action is entirely ours. Otherwise let GPUI
    // perform its own undo first and reconcile the emitted text below.
    pub fn replay(&mut self, undo: bool) -> bool {
        self.replaying = None;
        let (from, to) = self.stacks(undo);
        if matches!(from.back(), Some(Step::Toggle)) {
            from.pop_back();
            push(to, Step::Toggle);
            return true;
        }
        if !(from.is_empty() && to.is_empty()) {
            self.replaying = Some(undo);
        }
        false
    }

    pub fn pending(&self) -> bool {
        self.replaying.is_some()
    }
    pub fn cancel(&mut self) {
        self.replaying = None;
    }

    // Returns whether the same transaction also toggles the EOL. A combined
    // WorkspaceEdit or editor.edit supplies its conversion together with text.
    pub fn text_changed(&mut self, before: &str, after: &str, conversion: bool) -> bool {
        if let Some(undo) = self.replaying.take() {
            let (from, to) = self.stacks(undo);
            let target = fingerprint(after);
            let mut toggle = false;
            while let Some(step) = from.pop_back() {
                let Step::Text {
                    destination,
                    toggle: changed,
                } = step
                else {
                    // Never guess at the order across a missing text boundary.
                    *self = Self::default();
                    return false;
                };
                toggle ^= changed;
                if destination == target {
                    break;
                }
                if changed {
                    // A combined edit is always an atomic native transaction.
                    // A different destination means the native history diverged.
                    *self = Self::default();
                    return false;
                }
            }
            push(
                to,
                Step::Text {
                    destination: fingerprint(before),
                    toggle,
                },
            );
            toggle
        } else {
            self.redo.clear();
            if !conversion
                && self.undo.len() == 512
                && !self
                    .undo
                    .iter()
                    .any(|step| matches!(step, Step::Toggle | Step::Text { toggle: true, .. }))
            {
                self.undo.clear();
            }
            if conversion || !self.undo.is_empty() {
                push(
                    &mut self.undo,
                    Step::Text {
                        destination: fingerprint(before),
                        toggle: conversion,
                    },
                );
            }
            conversion
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_pure_changes_and_coalesced_typing_in_undo_order() {
        let mut history = EolHistory::default();
        history.push();
        assert!(!history.text_changed("a", "ab", false));
        assert!(!history.text_changed("ab", "abc", false));
        assert!(!history.replay(true));
        assert!(!history.text_changed("abc", "a", false));
        assert!(history.replay(true));
        assert!(history.replay(false));
        assert!(!history.replay(false));
        assert!(!history.text_changed("a", "abc", false));
        assert!(!history.replay(true));
        assert!(!history.text_changed("abc", "a", false));
        assert!(history.replay(true));
        assert!(!history.text_changed("a", "new", false));
        assert!(!history.replay(false));
    }

    #[test]
    fn combined_text_and_eol_edit_tracks_the_native_step() {
        let mut history = EolHistory::default();
        assert!(history.text_changed("before", "after", true));
        assert!(!history.replay(true));
        assert!(history.text_changed("after", "before", false));
        assert!(!history.replay(false));
        assert!(history.text_changed("before", "after", false));
    }
}
