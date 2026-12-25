//! The suggestions of one request. Typing on only filters and sorts them
//! again, by the same rules as Code - OSS.
use super::score::{Score, Scorer, Word};
use crate::host::Completion;
use std::cmp::Ordering;

pub const SNIPPET: u32 = 28;
/// With more suggestions than this, letters have to be in the right order.
const GRACEFUL: usize = 2_000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Snippets {
    Top,
    #[default]
    Inline,
    Bottom,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub snippets: Snippets,
    /// Letters may be swapped.
    pub graceful: bool,
    /// The first letter has to start a word.
    pub word_start: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            snippets: Snippets::Inline,
            graceful: true,
            word_start: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub data: Completion,
    label: Word,
    filter: Option<Word>,
    /// How close the same word is to the cursor.
    pub distance: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: usize,
    pub score: Score,
}

#[derive(Default)]
pub struct Model {
    pub items: Vec<Item>,
    /// What fits the text now, best first.
    pub rows: Vec<Row>,
    leading: String,
    /// What was in front of the cursor when it was measured how close the
    /// words are. That doesn't count anywhere else.
    pub measured: String,
    filtered: bool,
    /// Whether some source has more for other text.
    pub incomplete: bool,
    rules: Rules,
}

/// The end of a line from a column on, which counts UTF-16 units.
fn from_column(line: &str, column: usize) -> &str {
    let mut units = 0;
    let at = line.char_indices().find(|(_, c)| {
        let here = units;
        units += c.len_utf16();
        here >= column
    });
    at.map_or("", |(at, _)| &line[at..])
}

impl Model {
    pub fn new(items: Vec<Completion>, rules: Rules) -> Self {
        let item = |data: Completion| Item {
            label: Word::new(&data.label),
            filter: data.filter.as_deref().map(Word::new),
            distance: 0,
            data,
        };
        Self {
            incomplete: items.iter().any(|item| item.incomplete),
            items: items.into_iter().map(item).collect(),
            rules,
            ..Default::default()
        }
    }

    pub fn leading(&self) -> &str {
        &self.leading
    }

    /// `leading` is the line of the cursor up to there.
    pub fn filter(&mut self, leading: &str) {
        if self.filtered && self.leading == leading {
            return;
        }
        // More letters only remove rows, which keep the order they have.
        let fewer = self.filtered
            && leading.len() > self.leading.len()
            && leading.starts_with(&self.leading);
        let source: Vec<usize> = match fewer {
            true => self.rows.iter().map(|row| row.item).collect(),
            false => (0..self.items.len()).collect(),
        };
        self.leading = leading.to_owned();
        self.filtered = true;
        let graceful = self.rules.graceful && source.len() <= GRACEFUL;
        let mut scorer = Scorer::new(!self.rules.word_start, graceful);
        let mut word = (usize::MAX, Word::default());
        let mut rows = vec![];
        for (place, item) in source.into_iter().enumerate() {
            let entry = &self.items[item];
            if word.0 != entry.data.start {
                let text = from_column(leading, entry.data.start);
                word = (entry.data.start, Word::new(text));
            }
            if let Some(score) = entry.score(&word.1, &mut scorer) {
                rows.push((place, Row { item, score }));
            }
        }
        let snippet = |row: &Row| self.items[row.item].data.kind == Some(SNIPPET);
        let distance = |row: &Row| match self.measured == self.leading {
            true => self.items[row.item].distance,
            false => 0,
        };
        rows.sort_by(|(at, a), (bt, b)| {
            let kinds = match self.rules.snippets {
                Snippets::Top => snippet(b).cmp(&snippet(a)),
                Snippets::Bottom => snippet(a).cmp(&snippet(b)),
                _ => Ordering::Equal,
            };
            kinds
                .then_with(|| b.score.value.cmp(&a.score.value))
                .then_with(|| distance(a).cmp(&distance(b)))
                .then_with(|| at.cmp(bt))
        });
        self.rows = rows.into_iter().map(|(_, row)| row).collect();
    }

    /// The text that a suggestion has to fit.
    pub fn word(&self, item: &Item) -> &str {
        from_column(&self.leading, item.data.start)
    }

    pub fn row(&self, ix: usize) -> Option<&Item> {
        self.items.get(self.rows.get(ix)?.item)
    }

    /// The rows that fit equally well as the first one.
    pub fn best(&self) -> impl Iterator<Item = (usize, &Item)> {
        let top = self.rows.first().map(|row| row.score.value);
        self.rows
            .iter()
            .take_while(move |row| Some(row.score.value) == top)
            .enumerate()
            .map(|(ix, row)| (ix, &self.items[row.item]))
    }
}

impl Item {
    fn score(&self, word: &Word, scorer: &mut Scorer) -> Option<Score> {
        // Blanks before the word belong to what the suggestion replaces.
        let from = word.blanks().min(self.data.asked - self.data.start);
        if from >= word.len() {
            return Some(Score::default());
        }
        let Some(filter) = &self.filter else {
            return scorer.score(word, from, &self.label);
        };
        let mut score = scorer.score(word, from, filter)?;
        if !filter.same(&self.label) {
            score.places = scorer.any(word, from, &self.label);
        }
        Some(score)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str) -> Completion {
        Completion {
            label: label.into(),
            ..Default::default()
        }
    }

    fn labels(model: &Model) -> Vec<&str> {
        (0..model.rows.len())
            .map(|ix| model.row(ix).unwrap().data.label.as_str())
            .collect()
    }

    fn model(names: &[&str], rules: Rules) -> Model {
        Model::new(names.iter().map(|name| item(name)).collect(), rules)
    }

    #[test]
    fn typing_removes_rows_and_deleting_brings_them_back() {
        let mut list = model(&["alpha", "beta", "albatross", "Ball"], Rules::default());
        list.filter("");
        assert_eq!(labels(&list), ["alpha", "beta", "albatross", "Ball"]);
        assert_eq!(list.rows[0].score, Score::default());
        list.filter("al");
        assert_eq!(labels(&list), ["alpha", "albatross"]);
        assert_eq!(list.rows[0].score.places, [0, 1]);
        list.filter("alb");
        assert_eq!(labels(&list), ["albatross"]);
        list.filter("al");
        assert_eq!(labels(&list), ["alpha", "albatross"]);
        list.filter("x");
        assert!(list.rows.is_empty() && list.best().next().is_none());
    }

    #[test]
    fn a_first_letter_starts_a_word_unless_the_setting_allows_more() {
        let names = ["console", "log", "readLog", "blog"];
        let mut list = model(&names, Rules::default());
        list.filter("log");
        assert_eq!(labels(&list), ["log", "readLog"]);
        let rules = Rules {
            word_start: false,
            ..Default::default()
        };
        let mut list = model(&names, rules);
        list.filter("log");
        assert_eq!(labels(&list), ["log", "readLog", "blog"]);
        // Swapped letters are found as well.
        let mut list = model(&names, Rules::default());
        list.filter("cno");
        assert_eq!(labels(&list), ["console"]);
        let rules = Rules {
            graceful: false,
            ..Default::default()
        };
        let mut list = model(&["console"], rules);
        list.filter("csno");
        assert!(list.rows.is_empty());
    }

    #[test]
    fn snippets_have_their_own_place_in_the_list() {
        let order = |snippets| {
            let mut items = vec![item("for"), item("foreach"), item("form")];
            items[1].kind = Some(SNIPPET);
            let mut list = Model::new(
                items,
                Rules {
                    snippets,
                    ..Default::default()
                },
            );
            list.filter("for");
            labels(&list).join(" ")
        };
        assert_eq!(order(Snippets::Inline), "for foreach form");
        assert_eq!(order(Snippets::Top), "foreach for form");
        assert_eq!(order(Snippets::Bottom), "for form foreach");
    }

    #[test]
    fn every_suggestion_has_its_own_word_to_fit() {
        let mut other = item("Member");
        other.filter = Some(".mem".into());
        other.start = 3;
        other.asked = 4;
        let mut plain = item("member");
        plain.start = 4;
        plain.asked = 4;
        let mut list = Model::new(vec![other, plain], Rules::default());
        // Columns count the two units of the cat.
        list.filter("🐈a.me");
        assert_eq!(labels(&list), ["Member", "member"]);
        assert_eq!(list.rows[0].score.places, [0, 1]);
        list.filter("🐈a.x");
        assert!(list.rows.is_empty());
    }

    #[test]
    fn a_closer_word_wins_between_equals() {
        let mut list = model(&["one", "two"], Rules::default());
        list.items[0].distance = 3;
        list.filter("");
        assert_eq!(labels(&list), ["two", "one"]);
        assert_eq!(list.best().count(), 2);
        // Later letters keep the order, and it starts anew without them.
        let mut list = model(&["other", "outer", "opted"], Rules::default());
        list.items[0].distance = 3;
        list.measured = "o".into();
        list.filter("o");
        assert_eq!(labels(&list), ["outer", "opted", "other"]);
        list.filter("oe");
        assert_eq!(labels(&list), ["outer", "opted", "other"]);
        list.filter("");
        assert_eq!(labels(&list), ["other", "outer", "opted"]);
    }
}
