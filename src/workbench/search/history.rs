//! Texts that were searched for before, for each field of the Search view.
use serde::{Deserialize, Serialize};

const LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Query,
    Replacement,
    Include,
    Exclude,
}

/// What one field had. The newest text is the last one, and none is there
/// twice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Texts {
    texts: Vec<String>,
    /// The text that was stepped to, which keeps its place.
    #[serde(skip)]
    stop: Option<String>,
}

impl Texts {
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    pub fn clear(&mut self) {
        self.texts.clear();
    }

    pub fn add(&mut self, text: &str) {
        if text.is_empty() || text.len() > 4_096 || self.stop.as_deref() == Some(text) {
            return;
        }
        self.stop = None;
        self.texts.retain(|other| other != text);
        self.texts.push(text.to_owned());
        let extra = self.texts.len().saturating_sub(LIMIT);
        self.texts.drain(..extra);
    }

    /// What the field shows after one step. Going past the newest text empties
    /// the field. Text that was not searched for yet is kept.
    pub fn step(&mut self, shown: &str, back: bool) -> Option<String> {
        if !self.texts.iter().any(|text| text == shown) {
            self.add(shown);
        }
        let texts = &self.texts;
        let at = texts.iter().position(|text| text == shown);
        let next = match (at, back) {
            (Some(at), true) => Some(texts[at.checked_sub(1)?].clone()),
            (None, true) => texts.last().cloned(),
            (Some(at), false) => Some(texts.get(at + 1).cloned().unwrap_or_default()),
            (None, false) => None,
        };
        self.stop.clone_from(&next);
        next
    }

    /// The text after the one that is shown, if it is not the newest.
    pub fn newer(&mut self, shown: &str) -> Option<String> {
        let at = self.texts.iter().position(|text| text == shown)?;
        let next = self.texts.get(at + 1).cloned()?;
        self.stop = Some(next.clone());
        Some(next)
    }

    /// A saved file can hold anything. Keep what the field can show.
    pub fn check(&mut self) {
        for text in std::mem::take(&mut self.texts) {
            self.add(&text);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    #[serde(skip_serializing_if = "Texts::is_empty")]
    query: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    replacement: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    include: Texts,
    #[serde(skip_serializing_if = "Texts::is_empty")]
    exclude: Texts,
}

impl History {
    fn texts(&mut self, field: Field) -> &mut Texts {
        match field {
            Field::Query => &mut self.query,
            Field::Replacement => &mut self.replacement,
            Field::Include => &mut self.include,
            Field::Exclude => &mut self.exclude,
        }
    }

    pub fn is_empty(&self) -> bool {
        let fields = [&self.query, &self.replacement, &self.include, &self.exclude];
        fields.into_iter().all(Texts::is_empty)
    }

    pub fn forget(&mut self, field: Field) {
        self.texts(field).clear();
    }

    pub fn add(&mut self, field: Field, text: &str) {
        self.texts(field).add(text);
    }

    pub fn step(&mut self, field: Field, shown: &str, back: bool) -> Option<String> {
        self.texts(field).step(shown, back)
    }

    /// The same for a saved window.
    pub fn checked(mut self) -> Self {
        for field in [
            Field::Query,
            Field::Replacement,
            Field::Include,
            Field::Exclude,
        ] {
            self.texts(field).check();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_come_back_from_the_newest_to_the_oldest() {
        let mut history = History::default();
        assert_eq!(history.step(Field::Query, "", true), None);
        for text in ["one", "two", "", "three", "two"] {
            history.add(Field::Query, text);
        }
        let mut back = |shown: &str| history.step(Field::Query, shown, true);
        assert_eq!(back("").as_deref(), Some("two"));
        assert_eq!(back("two").as_deref(), Some("three"));
        assert_eq!(back("three").as_deref(), Some("one"));
        assert_eq!(back("one"), None);
        let mut next = |shown: &str| history.step(Field::Query, shown, false);
        assert_eq!(next("one").as_deref(), Some("three"));
        assert_eq!(next("two").as_deref(), Some(""));
        assert_eq!(next(""), None);
        // Searching for a text on the way does not make it the newest.
        let mut history = History::default();
        for text in ["one", "two", "three"] {
            history.add(Field::Query, text);
        }
        for shown in ["three", "two"] {
            let text = history.step(Field::Query, shown, true).unwrap();
            history.add(Field::Query, &text);
        }
        let next = history.step(Field::Query, "one", false);
        assert_eq!(next.as_deref(), Some("two"));
        history.add(Field::Query, "one");
        assert_eq!(history.query.texts, ["two", "three", "one"]);
        let mut history = History::default();
        for text in ["one", "three", "two"] {
            history.add(Field::Query, text);
        }
        // Text that was only typed is not lost by going back.
        let typed = history.step(Field::Query, "four", true);
        assert_eq!(typed.as_deref(), Some("two"));
        let typed = history.step(Field::Query, "two", false);
        assert_eq!(typed.as_deref(), Some("four"));
        assert_eq!(history.step(Field::Include, "", true), None);
    }

    #[test]
    fn a_list_below_a_field_comes_after_the_newest_text() {
        let mut texts = Texts::default();
        for text in ["one", "two"] {
            texts.add(text);
        }
        assert_eq!(texts.newer("typed"), None);
        assert_eq!(texts.step("typed", true).as_deref(), Some("two"));
        assert_eq!(texts.step("two", true).as_deref(), Some("one"));
        assert_eq!(texts.newer("one").as_deref(), Some("two"));
        assert_eq!(texts.newer("two").as_deref(), Some("typed"));
        assert_eq!(texts.newer("typed"), None);
    }

    #[test]
    fn saved_texts_are_bounded_and_unique() {
        let many: Vec<_> = (0..200).map(|ix| (ix % 150).to_string()).collect();
        let saved = serde_json::json!({"query": many, "other": 1});
        let mut history = serde_json::from_value::<History>(saved).unwrap().checked();
        let texts = &history.query.texts;
        assert_eq!(texts.len(), LIMIT);
        assert_eq!(texts.last().unwrap(), "49");
        assert_eq!(texts[0], "100");
        assert!(!history.is_empty());
        history.add(Field::Exclude, &"x".repeat(5_000));
        assert!(history.exclude.is_empty());
        assert_eq!(
            serde_json::to_value(History::default()).unwrap(),
            serde_json::json!({})
        );
    }
}
