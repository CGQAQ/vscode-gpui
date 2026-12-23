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

/// The newest text is the last one. No text appears twice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    query: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    replacement: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    include: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    exclude: Vec<String>,
    /// The texts that were stepped to, which keep their places.
    #[serde(skip)]
    stops: [Option<String>; 4],
}

impl History {
    fn texts(&mut self, field: Field) -> &mut Vec<String> {
        match field {
            Field::Query => &mut self.query,
            Field::Replacement => &mut self.replacement,
            Field::Include => &mut self.include,
            Field::Exclude => &mut self.exclude,
        }
    }

    pub fn is_empty(&self) -> bool {
        let fields = [&self.query, &self.replacement, &self.include, &self.exclude];
        fields.into_iter().all(Vec::is_empty)
    }

    pub fn forget(&mut self, field: Field) {
        self.texts(field).clear();
    }

    pub fn add(&mut self, field: Field, text: &str) {
        let stop = &mut self.stops[field as usize];
        if text.is_empty() || text.len() > 4_096 || stop.as_deref() == Some(text) {
            return;
        }
        *stop = None;
        let texts = self.texts(field);
        texts.retain(|other| other != text);
        texts.push(text.to_owned());
        let extra = texts.len().saturating_sub(LIMIT);
        texts.drain(..extra);
    }

    /// What a field shows after one step. Going past the newest text empties
    /// the field. Text that was not searched for yet is kept.
    pub fn step(&mut self, field: Field, shown: &str, back: bool) -> Option<String> {
        if !self.texts(field).iter().any(|text| text == shown) {
            self.add(field, shown);
        }
        let texts = self.texts(field);
        let at = texts.iter().position(|text| text == shown);
        let next = match (at, back) {
            (Some(at), true) => Some(texts[at.checked_sub(1)?].clone()),
            (None, true) => texts.last().cloned(),
            (Some(at), false) => Some(texts.get(at + 1).cloned().unwrap_or_default()),
            (None, false) => None,
        };
        self.stops[field as usize] = next.clone();
        next
    }

    /// A saved window can hold anything. Keep what the fields can show.
    pub fn checked(mut self) -> Self {
        for field in [
            Field::Query,
            Field::Replacement,
            Field::Include,
            Field::Exclude,
        ] {
            for text in std::mem::take(self.texts(field)) {
                self.add(field, &text);
            }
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
        assert_eq!(history.query, ["two", "three", "one"]);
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
    fn saved_texts_are_bounded_and_unique() {
        let many: Vec<_> = (0..200).map(|ix| (ix % 150).to_string()).collect();
        let saved = serde_json::json!({"query": many, "other": 1});
        let mut history = serde_json::from_value::<History>(saved).unwrap().checked();
        assert_eq!(history.query.len(), LIMIT);
        assert_eq!(history.query.last().unwrap(), "49");
        assert_eq!(history.query[0], "100");
        assert!(!history.is_empty());
        history.add(Field::Exclude, &"x".repeat(5_000));
        assert!(history.exclude.is_empty());
        assert_eq!(
            serde_json::to_value(History::default()).unwrap(),
            serde_json::json!({})
        );
    }
}
