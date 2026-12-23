//! Messages that were typed for commits, so that Up and Down bring them back.
use std::collections::VecDeque;

const MOST: usize = 100;

/// The last one is the message in the field. Every other one was committed or
/// cleared. The same text is never there twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Messages {
    all: VecDeque<String>,
    at: usize,
    /// What the field holds.
    typed: String,
}

impl Default for Messages {
    fn default() -> Self {
        Self::new(vec![])
    }
}

impl Messages {
    pub fn new(all: Vec<String>) -> Self {
        let mut messages = Self {
            all: VecDeque::new(),
            at: 0,
            typed: String::new(),
        };
        for text in all {
            messages.add(text);
        }
        if messages.all.is_empty() {
            messages.add(String::new());
        }
        messages.typed = messages.all[messages.at].clone();
        messages
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn note(&mut self, text: &str) {
        if self.typed != text {
            self.typed = text.to_owned();
        }
    }

    /// All messages for the next session, unless there is none.
    pub fn saved(&self) -> Option<Vec<String>> {
        let mut messages = self.clone();
        if messages.at_end() {
            messages.replace_last(&self.typed);
        }
        let all: Vec<_> = messages.all.into();
        (all != [""]).then_some(all)
    }

    fn at_end(&self) -> bool {
        self.at + 1 >= self.all.len()
    }

    fn add(&mut self, text: String) {
        self.all.retain(|other| *other != text);
        self.all.push_back(text);
        while self.all.len() > MOST {
            self.all.pop_front();
        }
        self.at = self.all.len() - 1;
    }

    fn replace_last(&mut self, text: &str) {
        if self.all.back().is_some_and(|last| last == text) {
            return;
        }
        self.all.pop_back();
        let last = self.all.len();
        let kept = self.all.iter().position(|other| other == text);
        if let Some(ix) = kept {
            self.all.remove(ix);
            // The one that is shown keeps its place.
            if self.at > ix && self.at < last {
                self.at -= 1;
            }
        }
        self.all.push_back(text.to_owned());
        self.at = self.at.min(self.all.len() - 1);
    }

    /// The field got a new text that nobody typed, as after a commit.
    pub fn replaced(&mut self, before: &str, after: &str) {
        if before != after {
            self.replace_last(before);
            self.add(after.to_owned());
        }
        self.note(after);
    }

    pub fn step(&mut self, shown: &str, back: bool) -> &str {
        if self.at_end() {
            if !back {
                return &self.all[self.at];
            }
            self.replace_last(shown);
            self.at = self.all.len() - 1;
        } else if !self.all.iter().any(|text| text == shown) {
            // Someone changed an old message. It is the newest one now.
            self.replace_last(shown);
            self.at = self.all.len() - 1;
        }
        self.at = if back {
            self.at.saturating_sub(1)
        } else {
            (self.at + 1).min(self.all.len() - 1)
        };
        &self.all[self.at]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_messages_come_back_and_the_new_one_stays() {
        let mut messages = Messages::default();
        messages.replaced("First", "");
        messages.replaced("Second", "");
        assert_eq!(messages.step("Dra", true), "Second");
        assert_eq!(messages.step("Second", true), "First");
        assert_eq!(messages.step("First", true), "First");
        assert_eq!(messages.step("First", false), "Second");
        assert_eq!(messages.step("Second", false), "Dra");
        assert_eq!(messages.step("Dra", false), "Dra");
        assert_eq!(messages.all, ["First", "Second", "Dra"]);
    }

    #[test]
    fn an_old_message_that_was_changed_becomes_the_newest() {
        let mut messages = Messages::new(vec!["First".into(), "Second".into(), String::new()]);
        assert_eq!(messages.step("", true), "Second");
        assert_eq!(messages.step("Second!", true), "Second");
        assert_eq!(messages.step("Second", false), "Second!");
        assert_eq!(messages.step("Second!", false), "Second!");
    }

    #[test]
    fn the_next_session_gets_the_message_that_was_not_committed() {
        let mut messages = Messages::default();
        assert_eq!(messages.saved(), None);
        messages.note("Dra");
        assert_eq!(messages.saved().unwrap(), ["Dra"]);
        messages.replaced("Draft", "");
        messages.note("Next");
        let saved = messages.saved().unwrap();
        assert_eq!(saved, ["Draft", "Next"]);
        assert_eq!(Messages::new(saved).typed(), "Next");
        // Old messages that are only looked at change nothing.
        messages.step("Next", true);
        messages.note("Draft");
        assert_eq!(messages.saved().unwrap(), ["Draft", "Next"]);
    }

    #[test]
    fn a_text_is_there_once_and_old_ones_go() {
        let mut messages = Messages::default();
        for _ in 0..3 {
            messages.replaced("Same", "");
        }
        assert_eq!(messages.all, ["Same", ""]);
        for count in 0..200 {
            messages.replaced(&format!("Message {count}"), "");
        }
        assert_eq!(messages.all.len(), MOST);
        assert_eq!(messages.step("", true), "Message 199");
    }
}
