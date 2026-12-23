//! Per-editor cursor history and the selection anchor. Both follow the text:
//! an edit clears the history and moves the anchor with the code around it.
use super::Pos;

type Selections = ((Pos, Pos), Vec<(Pos, Pos)>);
const LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Cursors {
    pub selections: Selections,
    pub scroll: f64,
}

#[derive(Default)]
pub struct Marks {
    undo: Vec<Cursors>,
    redo: Vec<Cursors>,
    // The next recorded change is our own replay of an earlier state.
    replaying: bool,
    pub anchor: Option<usize>,
}

impl Marks {
    /// Record the cursors as they stood before a selection change.
    pub fn moved(&mut self, before: Cursors) {
        if std::mem::take(&mut self.replaying) {
            return;
        }
        if self
            .undo
            .last()
            .is_some_and(|last| last.selections == before.selections)
        {
            return;
        }
        if self.undo.len() == LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
    }

    pub fn edited(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.replaying = false;
    }

    /// Take the previous or next cursor state, keeping `current` to return to.
    pub fn step(&mut self, back: bool, current: Cursors) -> Option<Cursors> {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let next = from.pop()?;
        self.replaying = next.selections != current.selections;
        to.push(current);
        Some(next)
    }

    /// Follow the anchor through one contiguous edit. Text typed at the
    /// anchor goes after it, as in Code OSS.
    pub fn shift(&mut self, old: &str, new: &str) {
        let Some(at) = self.anchor else { return };
        let same = |a: &u8, b: &u8| a == b;
        let prefix = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| same(a, b))
            .count();
        if at <= prefix {
            return;
        }
        let limit = old.len().min(new.len()) - prefix;
        let suffix = old
            .bytes()
            .rev()
            .zip(new.bytes().rev())
            .take(limit)
            .take_while(|(a, b)| same(a, b))
            .count();
        let at = if at >= old.len() - suffix {
            at + new.len() - old.len()
        } else {
            prefix
        };
        self.anchor = Some(new.floor_char_boundary(at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize) -> Cursors {
        let pos = Pos { line, character: 0 };
        Cursors {
            selections: ((pos, pos), vec![]),
            scroll: -(line as f64),
        }
    }

    #[test]
    fn cursor_history_steps_both_ways_and_is_bounded() {
        let mut marks = Marks::default();
        assert_eq!(marks.step(true, at(0)), None);
        for line in 0..60 {
            marks.moved(at(line));
            marks.moved(at(line)); // a repeated state is one step
        }
        assert_eq!(marks.undo.len(), LIMIT);
        assert_eq!(marks.step(true, at(60)), Some(at(59)));
        marks.moved(at(60)); // the replay itself
        assert_eq!(marks.step(true, at(59)), Some(at(58)));
        marks.moved(at(59));
        assert_eq!(marks.step(false, at(58)), Some(at(59)));
        marks.moved(at(58));
        // An ordinary movement discards what could have been redone.
        marks.moved(at(59));
        assert_eq!(marks.step(false, at(3)), None);
        marks.edited();
        assert_eq!(marks.step(true, at(3)), None);
    }

    #[test]
    fn anchor_follows_edits_before_it_and_keeps_text_typed_at_it() {
        let shift = |anchor, old: &str, new: &str| {
            let mut marks = Marks {
                anchor: Some(anchor),
                ..Default::default()
            };
            marks.shift(old, new);
            marks.anchor.unwrap()
        };
        assert_eq!(shift(4, "one two", "one, two"), 5);
        assert_eq!(shift(4, "one two", "one 2 two"), 4);
        assert_eq!(shift(4, "one two", "two"), 0);
        assert_eq!(shift(7, "one two", "one"), 3);
        assert_eq!(shift(3, "one two", "one 😀two"), 3);
        assert_eq!(shift(5, "a😀b", "b"), 0);
        // A repeated character leaves an ambiguous edit before the anchor.
        assert_eq!(shift(2, "aab", "aaab"), 2);
    }
}
