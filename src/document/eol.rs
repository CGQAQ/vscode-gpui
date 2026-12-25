//! GPUI owns the actual text undo stack. It exposes change events but no
//! slots for metadata edits or programmatic groups. Keep a parallel list
//! only after an EOL conversion or a grouped workspace edit. Text entries
//! record destination fingerprints instead of storing a second buffer.
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

struct Step {
    edit: Edit,
    // Only nonzero ids may span more than one native undo transaction.
    group: u64,
    // The same nonzero id is in the history of every file of one change.
    link: u64,
}

enum Edit {
    Toggle,
    /// The file itself was created or renamed.
    File,
    /// Something that belongs to the text but isn't in it, with its number.
    Beside(u64),
    Text {
        destination: u64,
        toggle: bool,
    },
}

#[derive(Default)]
pub struct EolHistory {
    undo: VecDeque<Step>,
    redo: VecDeque<Step>,
    replaying: Option<bool>,
    next_group: u64,
    open: bool,
    prepared: Option<(bool, bool)>,
    linked: u64,
}

fn fingerprint(text: &str) -> u64 {
    let mut state = DefaultHasher::new();
    text.hash(&mut state);
    state.finish()
}

fn push(stack: &mut VecDeque<Step>, step: Step) {
    if stack.len() >= 1000 {
        stack.pop_front();
    }
    stack.push_back(step);
}

impl EolHistory {
    // The next concrete change records these stops. Undo, redo and
    // unmarked changes (e.g. typing) all close the last workspace group.
    pub fn workspace_step(&mut self, before: bool, after: bool) {
        self.prepared = Some((before, after));
    }

    /// The next change is part of a change in several files.
    pub fn link_step(&mut self, link: u64) {
        self.workspace_step(true, true);
        self.linked = link;
    }

    /// The change in several files that the next undo or redo belongs to.
    pub fn link(&self, undo: bool) -> Option<u64> {
        let stack = if undo { &self.undo } else { &self.redo };
        stack.back().map(|step| step.link).filter(|link| *link != 0)
    }

    pub fn has_link(&self, link: u64) -> bool {
        let mut steps = self.undo.iter().chain(&self.redo);
        steps.any(|step| step.link == link)
    }

    fn record(&mut self, edit: Edit) {
        self.redo.clear();
        let group = if let Some((before, after)) = self.prepared.take() {
            if before || !self.open {
                self.next_group += 1;
            }
            self.open = !after;
            self.next_group
        } else {
            self.open = false;
            0
        };
        let link = std::mem::take(&mut self.linked);
        push(&mut self.undo, Step { edit, group, link });
    }

    pub fn push(&mut self) {
        self.replaying = None;
        self.record(Edit::Toggle);
    }

    /// A change in several files created or renamed this one.
    pub fn mark_file(&mut self, link: u64) {
        self.replaying = None;
        self.prepared = None;
        self.linked = link;
        self.record(Edit::File);
    }

    pub fn mark_beside(&mut self, number: u64) {
        self.cancel();
        self.prepared = None;
        self.linked = 0;
        self.record(Edit::Beside(number));
    }

    /// If such a step is next, it is done with that.
    pub fn take_beside(&mut self, undo: bool) -> Option<u64> {
        let (from, to) = self.stacks(undo);
        let &Edit::Beside(number) = &from.back()?.edit else {
            return None;
        };
        push(to, from.pop_back()?);
        self.cancel();
        self.open = false;
        Some(number)
    }

    pub fn has_file_step(&self, link: u64) -> bool {
        let mut steps = self.undo.iter().chain(&self.redo);
        steps.any(|step| step.link == link && matches!(step.edit, Edit::File))
    }

    /// Whether the next step is one of the file, without a text.
    pub fn is_file_step(&self, undo: bool) -> bool {
        let stack = if undo { &self.undo } else { &self.redo };
        matches!(stack.back(), Some(step) if matches!(step.edit, Edit::File))
    }

    /// Nobody can take back what happened to the file any more. Answers
    /// whether there was such a step.
    pub fn drop_file_steps(&mut self, undo: bool) -> bool {
        let before = self.undo.len() + self.redo.len();
        while self.is_file_step(undo) {
            self.stacks(undo).0.pop_back();
        }
        before != self.undo.len() + self.redo.len()
    }

    // Return the destination of a grouped text step if replay must continue
    // automatically. A mismatched destination must never undo another edit.
    pub fn continuation(&self, undo: bool) -> Option<Option<u64>> {
        let stack = if undo { &self.undo } else { &self.redo };
        let mut steps = stack.iter().rev();
        let current = steps.next()?;
        if current.group == 0 || current.group != steps.next()?.group {
            return None;
        }
        Some(match current.edit {
            Edit::Toggle | Edit::File | Edit::Beside(_) => None,
            Edit::Text { destination, .. } => Some(destination),
        })
    }

    pub fn reached(text: &str, target: u64) -> bool {
        fingerprint(text) == target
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
        self.open = false;
        self.prepared = None;
        self.linked = 0;
        let (from, to) = self.stacks(undo);
        if matches!(
            from.back(),
            Some(Step {
                edit: Edit::Toggle | Edit::File,
                ..
            })
        ) {
            push(to, from.pop_back().unwrap());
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
            let (mut group, mut link) = (0, 0);
            while let Some(step) = from.pop_back() {
                let Edit::Text {
                    destination,
                    toggle: changed,
                } = step.edit
                else {
                    // Never guess at the order across a missing text boundary.
                    *self = Self::default();
                    return false;
                };
                toggle ^= changed;
                if destination == target {
                    (group, link) = (step.group, step.link);
                    break;
                }
                if changed || step.group != 0 {
                    // A combined edit is always an atomic native transaction.
                    // A different destination means the native history diverged.
                    *self = Self::default();
                    return false;
                }
            }
            push(
                to,
                Step {
                    edit: Edit::Text {
                        destination: fingerprint(before),
                        toggle,
                    },
                    group,
                    link,
                },
            );
            toggle
        } else {
            self.redo.clear();
            if !conversion
                && self.undo.len() == 1000
                && self.undo.iter().all(|step| {
                    step.group == 0 && matches!(step.edit, Edit::Text { toggle: false, .. })
                })
            {
                self.undo.clear();
            }
            if conversion || !self.undo.is_empty() || self.prepared.is_some() {
                self.record(Edit::Text {
                    destination: fingerprint(before),
                    toggle: conversion,
                });
            }
            conversion
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_stops_group_text_and_eol_across_calls_in_both_directions() {
        let mut history = EolHistory::default();
        history.workspace_step(true, false);
        history.text_changed("", "hell", false);
        history.workspace_step(false, false);
        history.text_changed("hell", "hello", false);
        history.workspace_step(false, true);
        history.push();
        history.workspace_step(false, true);
        history.text_changed("hello", "hello!", false);
        assert_eq!(history.continuation(true), None);
        assert!(!history.replay(true));
        assert!(!history.text_changed("hello!", "hello", false));
        assert_eq!(history.continuation(true), Some(None));
        assert!(history.replay(true));
        assert_eq!(history.continuation(true), Some(Some(fingerprint("hell"))));
        assert!(!history.replay(true));
        history.text_changed("hello", "hell", false);
        assert_eq!(history.continuation(true), None);
        assert!(!history.replay(true));
        history.text_changed("hell", "", false);
        assert_eq!(history.continuation(false), Some(Some(fingerprint("hell"))));
        assert!(!history.replay(false));
        history.text_changed("", "hell", false);
        assert_eq!(
            history.continuation(false),
            Some(Some(fingerprint("hello")))
        );
        assert!(!history.replay(false));
        history.text_changed("hell", "hello", false);
        assert_eq!(history.continuation(false), None);
        assert!(history.replay(false));
        assert_eq!(history.continuation(false), None);
    }

    #[test]
    fn a_link_stays_with_its_step_in_both_directions() {
        let mut history = EolHistory::default();
        history.link_step(7);
        history.text_changed("old", "new", false);
        assert_eq!(history.link(true), Some(7));
        assert_eq!(history.link(false), None);
        history.text_changed("new", "newer", false);
        assert_eq!(history.link(true), None);
        assert!(history.has_link(7));
        history.replay(true);
        history.text_changed("newer", "new", false);
        assert_eq!(history.link(true), Some(7));
        history.replay(true);
        history.text_changed("new", "old", false);
        assert_eq!(history.link(true), None);
        assert_eq!(history.link(false), Some(7));
        history.replay(false);
        history.text_changed("old", "new", true);
        assert_eq!(history.link(true), Some(7));
        history.replay(true);
        history.text_changed("new", "old", false);
        // Another change ends what could be done again.
        history.text_changed("old", "other", false);
        assert!(!history.has_link(7));
    }

    #[test]
    fn a_step_of_the_file_stands_between_those_of_its_text() {
        let mut history = EolHistory::default();
        history.text_changed("", "a", false);
        history.mark_file(3);
        history.text_changed("a", "ab", false);
        assert!(history.has_file_step(3) && !history.is_file_step(true));
        history.replay(true);
        assert!(!history.text_changed("ab", "a", false));
        assert!(history.is_file_step(true) && history.link(true) == Some(3));
        assert!(history.replay(true));
        assert!(history.is_file_step(false) && history.link(true).is_none());
        assert!(history.replay(false));
        // Nobody else can take it back any more.
        assert!(history.drop_file_steps(true) && !history.drop_file_steps(true));
        assert!(!history.has_link(3));
    }

    #[test]
    fn steps_beside_a_text_keep_their_order() {
        let mut history = EolHistory::default();
        history.text_changed("", "a", false);
        history.mark_beside(4);
        history.mark_beside(5);
        history.text_changed("a", "ab", false);
        assert_eq!(history.take_beside(true), None);
        assert!(!history.replay(true));
        history.text_changed("ab", "a", false);
        assert_eq!(history.take_beside(true), Some(5));
        assert_eq!(history.take_beside(true), Some(4));
        assert_eq!(history.take_beside(true), None);
        // The editor still knows an earlier step.
        assert!(!history.replay(true));
        history.text_changed("a", "", false);
        assert!(!history.replay(false));
        history.text_changed("", "a", false);
        assert_eq!(history.take_beside(false), Some(4));
        history.mark_beside(6);
        assert_eq!(history.take_beside(false), None);
        assert_eq!(history.take_beside(true), Some(6));
    }

    #[test]
    fn a_link_is_gone_when_the_editor_undid_something_else() {
        let mut history = EolHistory::default();
        history.link_step(7);
        history.text_changed("old", "new", false);
        history.replay(true);
        history.text_changed("new", "unexpected", false);
        assert!(!history.has_link(7));
    }

    #[test]
    fn typing_and_explicit_stops_end_workspace_groups() {
        let mut history = EolHistory::default();
        history.workspace_step(true, false);
        history.text_changed("", "a", false);
        history.text_changed("a", "ab", false);
        history.workspace_step(false, false);
        history.text_changed("ab", "abc", false);
        assert_eq!(history.continuation(true), None);
        history.workspace_step(true, false);
        history.text_changed("abc", "abcd", false);
        assert_eq!(history.continuation(true), None);
    }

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
