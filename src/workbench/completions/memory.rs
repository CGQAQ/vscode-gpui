//! Which suggestions were accepted before, to select them again.
use super::model::{Item, Model};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MOST: usize = 300;
const MOST_PREFIXES: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    First,
    Recent,
    Prefix,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    kind: Option<u32>,
    text: String,
    /// Later ones have a higher number.
    turn: u64,
}

impl Kept {
    fn is(&self, item: &Item) -> bool {
        self.kind == item.data.kind && self.text == item.data.insert()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// By language and name.
    recent: BTreeMap<String, Kept>,
    /// By language and typed text.
    prefixes: BTreeMap<String, Kept>,
    turn: u64,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        self.recent.is_empty() && self.prefixes.is_empty()
    }

    /// `word` is what was typed before the suggestion took its place.
    pub fn keep(&mut self, mode: Mode, language: &str, word: &str, model: &Model, ix: usize) {
        let Some(item) = model.row(ix) else {
            return;
        };
        let (list, key, most) = match mode {
            Mode::First => return,
            Mode::Recent => (&mut self.recent, &item.data.label, MOST),
            Mode::Prefix => (&mut self.prefixes, &word.to_owned(), MOST_PREFIXES),
        };
        self.turn += 1;
        let kept = Kept {
            kind: item.data.kind,
            text: item.data.insert().to_owned(),
            turn: self.turn,
        };
        list.insert(format!("{language}/{key}"), kept);
        if list.len() > most {
            let oldest = list.iter().min_by_key(|(_, kept)| kept.turn);
            if let Some(key) = oldest.map(|(key, _)| key.clone()) {
                list.remove(&key);
            }
        }
    }

    /// The row to select first.
    pub fn select(
        &self,
        mode: Mode,
        language: &str,
        leading: &str,
        word: &str,
        model: &Model,
    ) -> usize {
        let preferred = || {
            let mut best = model.best().filter(|(_, item)| item.data.preselect);
            best.next().map_or(0, |(ix, _)| ix)
        };
        match mode {
            Mode::First => preferred(),
            Mode::Recent => {
                // What the source prefers goes in front of older choices.
                let prefers = model.best().any(|(_, item)| item.data.preselect);
                if prefers || leading.ends_with(char::is_whitespace) {
                    return preferred();
                }
                let known = model.best().filter_map(|(ix, item)| {
                    let kept = self
                        .recent
                        .get(&format!("{language}/{}", item.data.label))?;
                    kept.is(item).then_some((kept.turn, ix))
                });
                known
                    .max_by_key(|(turn, _)| *turn)
                    .map_or_else(preferred, |(_, ix)| ix)
            }
            Mode::Prefix if word.is_empty() => preferred(),
            Mode::Prefix => {
                // The longest text that starts what is typed now, or none.
                let ends = word.char_indices().map(|(at, c)| at + c.len_utf8());
                let ends = std::iter::once(0).chain(ends).rev();
                let kept = ends
                    .filter_map(|end| self.prefixes.get(&format!("{language}/{}", &word[..end])))
                    .next();
                let same = |ix: &usize| {
                    model
                        .row(*ix)
                        .is_some_and(|item| kept.is_some_and(|k| k.is(item)))
                };
                (0..model.rows.len()).find(same).unwrap_or_else(preferred)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Completion;

    fn model(names: &[&str], typed: &str) -> Model {
        let item = |name: &&str| Completion {
            label: (*name).into(),
            ..Default::default()
        };
        let mut model = Model::new(names.iter().map(item).collect(), Default::default());
        model.filter(typed);
        model
    }

    #[test]
    fn an_accepted_suggestion_is_selected_the_next_time() {
        let mut memory = Memory::default();
        let mut list = model(&["foa", "fob", "foc"], "fo");
        let select = |memory: &Memory, mode| memory.select(mode, "js", "fo", "fo", &list);
        assert_eq!(select(&memory, Mode::Recent), 0);
        memory.keep(Mode::Recent, "js", "fo", &list, 0);
        memory.keep(Mode::Recent, "js", "fo", &list, 1);
        memory.keep(Mode::First, "js", "fo", &list, 0);
        assert_eq!(select(&memory, Mode::Recent), 1);
        assert_eq!(select(&memory, Mode::Prefix), 0);
        assert_eq!(memory.select(Mode::Recent, "ts", "fo", "fo", &list), 0);
        // After a blank nothing was typed that could tell.
        assert_eq!(memory.select(Mode::Recent, "js", "fo ", "", &list), 0);
        // The source knows better.
        list.items[2].data.preselect = true;
        for mode in [Mode::First, Mode::Recent, Mode::Prefix] {
            assert_eq!(memory.select(mode, "js", "fo", "fo", &list), 2);
        }
    }

    #[test]
    fn typed_text_finds_what_was_chosen_for_its_start() {
        let mut memory = Memory::default();
        let list = model(&["console", "const", "continue"], "co");
        memory.keep(Mode::Prefix, "js", "co", &list, 1);
        let select = |word: &str| memory.select(Mode::Prefix, "js", word, word, &list);
        assert_eq!(select("con"), 1);
        assert_eq!(select("c"), 0);
        memory.keep(Mode::Prefix, "js", "", &list, 2);
        let select = |word: &str| memory.select(Mode::Prefix, "js", word, word, &list);
        assert_eq!((select("con"), select("c"), select("")), (1, 2, 0));
        let saved = serde_json::to_string(&memory).unwrap();
        assert_eq!(serde_json::from_str::<Memory>(&saved).unwrap(), memory);
    }

    #[test]
    fn the_oldest_entry_makes_room() {
        let mut memory = Memory::default();
        let names: Vec<_> = (0..=MOST).map(|n| format!("n{n:03}")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let list = model(&names, "");
        for ix in 0..names.len() {
            memory.keep(Mode::Recent, "js", "", &list, ix);
        }
        assert_eq!(memory.recent.len(), MOST);
        assert!(!memory.recent.contains_key("js/n000"));
    }
}
