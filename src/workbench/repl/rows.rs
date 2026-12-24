//! The part of a console on the screen: its rows, where they are scrolled to,
//! and which of them are chosen.
use super::{
    filter::Filter,
    transcript::{Row, Transcript},
};
use crate::workbench::{debug::step, fonts::Text};
use gpui::{FollowMode, ListAlignment, ListState, px};
use std::ops::Range;

/// How the text looks. Rows get another height when it changes.
#[derive(Clone, PartialEq)]
pub(in crate::workbench) struct Look {
    pub text: Text,
    pub wraps: bool,
}

pub(in crate::workbench) struct Rows {
    pub list: ListState,
    rows: Vec<Row>,
    /// The changes of the text and of the filter that the rows have.
    seen: (u64, u64),
    look: Option<Look>,
    /// Where the choice starts and ends.
    chosen: Option<(u64, u64)>,
}

impl Default for Rows {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(200.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            list,
            rows: vec![],
            seen: (0, 0),
            look: None,
            chosen: None,
        }
    }
}

/// What to replace so that a list keeps its place: first the old lines that
/// went away, then the rows in the middle that differ.
fn changes(old: &[Row], new: &[Row]) -> (usize, Range<usize>, usize) {
    let first = new.first().map_or(u64::MAX, |row| row.id);
    let gone = old.partition_point(|row| row.id < first);
    let old = &old[gone..];
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (rest, more) = (old[same..].iter().rev(), new[same..].iter().rev());
    let end = rest.zip(more).take_while(|(a, b)| a == b).count();
    (gone, same..old.len() - end, new.len() - end - same)
}

impl Rows {
    pub fn sync(&mut self, log: &Transcript, filter: &Filter, edits: u64) {
        let seen = (log.changes, edits);
        if self.seen == seen {
            return;
        }
        let rows = log.rows(filter);
        if self.seen.1 == edits {
            let (gone, range, count) = changes(&self.rows, &rows);
            if gone > 0 {
                self.list.splice(0..gone, 0);
            }
            if !range.is_empty() || count > 0 {
                self.list.splice(range, count);
            }
        } else {
            // Another filter shows the end again, as in Code - OSS.
            self.list.reset(rows.len());
            self.follow();
        }
        self.seen = seen;
        self.rows = rows;
    }

    pub fn follow(&self) {
        self.list.set_follow_mode(FollowMode::Tail);
    }

    pub fn set_look(&mut self, look: Look) {
        if self.look.as_ref() != Some(&look) {
            self.list.remeasure();
            self.look = Some(look);
        }
    }

    pub fn ids(&self) -> impl Iterator<Item = u64> {
        self.rows.iter().map(|row| row.id)
    }

    pub fn id(&self, index: usize) -> Option<u64> {
        self.rows.get(index).map(|row| row.id)
    }

    pub fn index(&self, id: u64) -> Option<usize> {
        self.rows.binary_search_by_key(&id, |row| row.id).ok()
    }

    /// The row where the choice ends.
    pub fn current(&self) -> Option<u64> {
        let (_, end) = self.chosen?;
        self.index(end).map(|_| end)
    }

    pub fn chosen(&self) -> impl Iterator<Item = u64> {
        self.ids().filter(|id| self.is_chosen(*id))
    }

    pub fn is_chosen(&self, id: u64) -> bool {
        self.chosen
            .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&id))
    }

    pub fn choose(&mut self, id: u64, extends: bool) {
        let start = self
            .chosen
            .filter(|_| extends)
            .map_or(id, |(start, _)| start);
        self.chosen = Some((start, id));
    }

    pub fn choose_all(&mut self) {
        self.chosen = self
            .rows
            .first()
            .zip(self.rows.last())
            .map(|(a, b)| (a.id, b.id));
    }

    pub fn choose_none(&mut self) {
        self.chosen = None;
    }

    pub fn reveal(&self, id: u64) {
        if let Some(index) = self.index(id) {
            self.list.scroll_to_reveal_item(index);
        }
    }

    /// Choose the row that a key leads to.
    pub fn walk(&mut self, key: &str, extends: bool) -> bool {
        let at = self.current().and_then(|id| self.index(id));
        let Some(id) = step(self.rows.len(), at, key).and_then(|at| self.id(at)) else {
            return false;
        };
        self.choose(id, extends);
        self.reveal(id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::debug::Output;
    use crate::workbench::repl::transcript::Limits;

    fn log(text: &str, lines: usize) -> Transcript {
        let mut log = Transcript::default();
        write(&mut log, text, lines);
        log
    }

    fn write(log: &mut Transcript, text: &str, lines: usize) {
        let output = Output {
            text: text.into(),
            stream: Some("stdout".into()),
            ..Output::default()
        };
        let collapses = true;
        log.append(&output, Limits { lines, collapses });
    }

    #[test]
    fn a_list_only_replaces_what_changed() {
        let mut text = log("a\nb\nc\n", 4);
        let old = text.rows(&Filter::default());
        write(&mut text, "c\n", 4);
        let new = text.rows(&Filter::default());
        assert_eq!(changes(&old, &new), (0, 2..3, 1));
        write(&mut text, "d\ne\nf\n", 4);
        let later = text.rows(&Filter::default());
        assert_eq!(changes(&new, &later), (2, 1..1, 3));
        assert_eq!(changes(&later, &[]), (4, 0..0, 0));
        assert_eq!(changes(&[], &later), (0, 0..0, 4));
    }

    #[test]
    fn rows_are_chosen_with_keys_and_stay_chosen() {
        let mut text = log("a\nb\nc\nd\n", 9);
        let mut rows = Rows::default();
        rows.sync(&text, &Filter::default(), 0);
        assert_eq!((rows.ids().count(), rows.list.item_count()), (4, 4));
        assert!(rows.walk("up", false));
        assert_eq!(rows.current(), Some(3));
        rows.walk("up", true);
        rows.walk("up", true);
        assert_eq!(rows.chosen().collect::<Vec<_>>(), [1, 2, 3]);
        write(&mut text, "e\n", 9);
        rows.sync(&text, &Filter::default(), 0);
        assert_eq!(rows.chosen().count(), 3);
        rows.sync(&text, &Filter::new("!b"), 1);
        assert_eq!(rows.chosen().collect::<Vec<_>>(), [2, 3]);
        assert!(rows.is_chosen(2) && !rows.is_chosen(0));
        rows.choose_all();
        assert_eq!(rows.chosen().count(), 4);
        rows.choose_none();
        assert!(rows.current().is_none() && rows.chosen().next().is_none());
        assert!(!rows.walk("x", false));
    }
}
