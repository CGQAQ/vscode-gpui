//! The places that Go Back and Go Forward return to. A place is a tab and,
//! for text, a selection. Edits and jumps also have lists of their own.
//! The limits and the rules for a new place are the ones VS Code uses.
use crate::document::Pos;
use std::path::{Path, PathBuf};

/// Moving fewer lines than this updates the current place.
const NEAR: usize = 10;
const LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) tab: String,
    /// A closed file can open again. Other closed tabs are gone.
    pub(super) path: Option<PathBuf>,
    /// The identity of a group, which outlives its number.
    pub(super) group: u64,
    /// Anchor and cursor.
    pub(super) range: Option<(Pos, Pos)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cause {
    /// The cursor moved, or another tab opened.
    Move,
    Edit,
    /// A command such as Go to Definition moved the cursor.
    Jump,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum List {
    All,
    Edits,
    Jumps,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Back,
    Forward,
    /// The place before the last step, so repeating it goes there and back.
    Previous,
    Last,
}

impl Place {
    fn line(&self) -> Option<usize> {
        self.range.map(|(a, b)| a.line.min(b.line))
    }

    /// Opening this place would show what the other one already shows.
    fn repeats(&self, other: &Self) -> bool {
        self.tab == other.tab
            && match (self.line(), other.line()) {
                (Some(a), Some(b)) => a == b,
                (Some(_), None) => false,
                (None, _) => true,
            }
    }
}

#[derive(Default)]
struct Stack {
    places: Vec<Place>,
    index: usize,
    previous: Option<usize>,
    /// The last selection, which can be newer than the last place.
    seen: Option<Place>,
}

impl Stack {
    fn current(&self) -> Option<&Place> {
        self.places.get(self.index)
    }

    fn note(&mut self, place: Place, cause: Cause) {
        if place.range.is_none() {
            self.seen = None;
            if self.current().is_none_or(|now| now.tab != place.tab) {
                self.add(place, false);
            }
            return;
        }
        let new = self.seen.as_ref().is_none_or(|seen| {
            seen.tab != place.tab
                || match (seen.line(), place.line()) {
                    (Some(a), Some(b)) => a.abs_diff(b) >= NEAR || (a != b && cause == Cause::Jump),
                    _ => true,
                }
        });
        self.seen = Some(place.clone());
        self.add(place, !new);
    }

    fn add(&mut self, place: Place, replace: bool) {
        if let Some(now) = self.places.get_mut(self.index)
            && (replace || now.repeats(&place))
        {
            *now = place;
            return;
        }
        // Going somewhere new forgets the places that Go Forward had.
        self.places.truncate(self.index + 1);
        self.places.push(place);
        if self.places.len() > LIMIT {
            self.places.remove(0);
            self.previous = self.previous.and_then(|at| at.checked_sub(1));
        } else if self.places.len() > 1 {
            self.previous = Some(self.index);
        }
        self.index = self.places.len() - 1;
    }

    fn target(&self, step: Step) -> Option<usize> {
        match step {
            Step::Back => self.index.checked_sub(1),
            Step::Forward => Some(self.index + 1),
            Step::Previous => self.previous.or_else(|| self.index.checked_sub(1)),
            Step::Last => self.places.len().checked_sub(1),
        }
        .filter(|&at| at < self.places.len())
    }

    /// Two equal neighbours would make a step that does nothing.
    fn retain(&mut self, keep: impl Fn(&Place) -> bool) {
        let count = self.places.len();
        self.places.retain(keep);
        if self.places.len() == count {
            return;
        }
        self.places.dedup_by(|next, first| next.repeats(first));
        self.index = self.places.len().saturating_sub(1);
        self.previous = None;
    }
}

#[derive(Default)]
pub(super) struct Locations {
    all: Stack,
    edits: Stack,
    jumps: Stack,
}

impl Locations {
    fn stacks(&mut self) -> [&mut Stack; 3] {
        [&mut self.all, &mut self.edits, &mut self.jumps]
    }

    fn stack_mut(&mut self, list: List) -> &mut Stack {
        match list {
            List::All => &mut self.all,
            List::Edits => &mut self.edits,
            List::Jumps => &mut self.jumps,
        }
    }

    fn stack(&self, list: List) -> &Stack {
        match list {
            List::All => &self.all,
            List::Edits => &self.edits,
            List::Jumps => &self.jumps,
        }
    }

    pub(super) fn note(&mut self, place: Place, cause: Cause) {
        let before = self.all.current().cloned();
        self.all.note(place.clone(), cause);
        match cause {
            Cause::Move => {}
            Cause::Edit => self.edits.note(place, cause),
            Cause::Jump => {
                // A jump has two ends, and both are worth returning to.
                if let Some(before) = before {
                    self.jumps.add(before, false);
                }
                self.jumps.note(place, cause);
            }
        }
    }

    /// Navigating changed the selection. It adds no place, but the next move
    /// is measured from here.
    pub(super) fn arrived(&mut self, list: List, place: Place) {
        self.stack_mut(list).seen = Some(place).filter(|place| place.range.is_some());
    }

    pub(super) fn can(&self, list: List, step: Step) -> bool {
        self.stack(list).target(step).is_some()
    }

    /// The place to open next. `now` is where the user is. The shorter lists
    /// first return to their own current place when the user has left it.
    pub(super) fn step(&mut self, list: List, step: Step, now: Option<&Place>) -> Option<Place> {
        let stack = self.stack_mut(list);
        if list != List::All
            && step != Step::Last
            && let Some(current) = stack.current()
            && !now.is_some_and(|now| now.range.is_some() && now.repeats(current))
        {
            return Some(current.clone());
        }
        let target = stack.target(step)?;
        stack.previous = Some(stack.index);
        stack.index = target;
        stack.current().cloned()
    }

    /// A tab closed for good, or its file no longer opens.
    pub(super) fn forget(&mut self, tab: &str) {
        for stack in self.stacks() {
            stack.retain(|place| place.tab != tab);
        }
    }

    /// Forget a deleted file, or every file in a deleted folder.
    pub(super) fn forget_file(&mut self, path: &Path) {
        for stack in self.stacks() {
            stack.retain(|place| !place.path.as_ref().is_some_and(|p| p.starts_with(path)));
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn has(&self, path: &Path) -> bool {
        let places = self.all.places.iter();
        places
            .filter_map(|place| place.path.as_deref())
            .any(|own| own == path)
    }

    /// Places go with the tab that they are in, and are gone with its group.
    pub(super) fn regroup(&mut self, open: &[(String, u64)], groups: &[u64]) {
        self.each(|place| {
            if let Some((_, group)) = open.iter().find(|(tab, _)| *tab == place.tab) {
                place.group = *group;
            }
        });
        for stack in self.stacks() {
            stack.retain(|place| groups.contains(&place.group));
        }
    }

    /// A file that opens again gets a new tab.
    pub(super) fn reopened(&mut self, old: &str, tab: &str) {
        self.each(|place| {
            if place.tab == old {
                place.tab = tab.to_owned();
            }
        });
    }

    pub(super) fn renamed(&mut self, old: &Path, new: &Path) {
        self.each(|place| {
            if let Some(path) = &mut place.path
                && let Ok(rest) = path.strip_prefix(old)
            {
                *path = if rest.as_os_str().is_empty() {
                    new.to_owned()
                } else {
                    new.join(rest)
                };
            }
        });
    }

    fn each(&mut self, change: impl Fn(&mut Place)) {
        for stack in self.stacks() {
            stack.places.iter_mut().for_each(&change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tab: &str, line: usize) -> Place {
        let pos = Pos { line, character: 0 };
        Place {
            tab: tab.into(),
            path: Some(PathBuf::from(format!("/{tab}"))),
            group: 0,
            range: Some((pos, pos)),
        }
    }

    fn lines(list: &Locations, which: List) -> Vec<(String, usize)> {
        list.stack(which)
            .places
            .iter()
            .map(|place| (place.tab.clone(), place.line().unwrap_or(usize::MAX)))
            .collect()
    }

    fn expect(entries: &[(&str, usize)]) -> Vec<(String, usize)> {
        entries
            .iter()
            .map(|&(tab, line)| (tab.into(), line))
            .collect()
    }

    #[test]
    fn small_moves_update_a_place_and_large_ones_add_one() {
        let mut list = Locations::default();
        for line in [0, 4, 9, 18] {
            list.note(at("a", line), Cause::Move);
        }
        // Each move is close to the one before it.
        assert_eq!(lines(&list, List::All), expect(&[("a", 18)]));
        list.note(at("a", 28), Cause::Move);
        list.note(at("b", 0), Cause::Move);
        assert_eq!(
            lines(&list, List::All),
            expect(&[("a", 18), ("a", 28), ("b", 0)])
        );
        assert!(!list.can(List::All, Step::Forward));
        assert_eq!(list.step(List::All, Step::Back, None), Some(at("a", 28)));
        assert_eq!(list.step(List::All, Step::Back, None), Some(at("a", 18)));
        assert_eq!(list.step(List::All, Step::Back, None), None);
        assert_eq!(list.step(List::All, Step::Forward, None), Some(at("a", 28)));
    }

    #[test]
    fn a_short_jump_keeps_both_ends_and_a_new_move_drops_the_future() {
        let mut list = Locations::default();
        list.note(at("a", 5), Cause::Move);
        list.note(at("a", 8), Cause::Jump);
        assert_eq!(lines(&list, List::All), expect(&[("a", 5), ("a", 8)]));
        assert_eq!(lines(&list, List::Jumps), expect(&[("a", 5), ("a", 8)]));
        let back = list.step(List::All, Step::Back, None).unwrap();
        list.arrived(List::All, back);
        list.note(at("a", 6), Cause::Move);
        // The move was small, so the way forward stays open.
        assert_eq!(lines(&list, List::All), expect(&[("a", 6), ("a", 8)]));
        list.note(at("a", 60), Cause::Move);
        assert_eq!(lines(&list, List::All), expect(&[("a", 6), ("a", 60)]));
    }

    #[test]
    fn edits_have_their_own_list_and_return_to_its_current_place_first() {
        let mut list = Locations::default();
        list.note(at("a", 3), Cause::Edit);
        list.note(at("a", 40), Cause::Move);
        list.note(at("a", 41), Cause::Edit);
        list.note(at("b", 7), Cause::Move);
        assert_eq!(lines(&list, List::Edits), expect(&[("a", 3), ("a", 41)]));
        let here = at("b", 7);
        let back =
            |list: &mut Locations, now: &Place| list.step(List::Edits, Step::Back, Some(now));
        assert_eq!(back(&mut list, &here), Some(at("a", 41)));
        assert_eq!(back(&mut list, &at("a", 41)), Some(at("a", 3)));
        assert_eq!(
            list.step(List::Edits, Step::Last, Some(&here)),
            Some(at("a", 41))
        );
        assert_eq!(list.step(List::Jumps, Step::Back, Some(&here)), None);
    }

    #[test]
    fn previous_goes_there_and_back() {
        let mut list = Locations::default();
        for tab in ["a", "b", "c"] {
            list.note(at(tab, 0), Cause::Move);
        }
        let mut previous = || list.step(List::All, Step::Previous, None).unwrap().tab;
        assert_eq!([previous(), previous(), previous()], ["b", "c", "b"]);
    }

    #[test]
    fn closed_and_renamed_tabs_leave_no_empty_steps() {
        let mut list = Locations::default();
        let web = Place {
            tab: "web".into(),
            path: None,
            group: 0,
            range: None,
        };
        list.note(at("a", 0), Cause::Move);
        list.note(web.clone(), Cause::Move);
        list.note(web, Cause::Move);
        list.note(at("a", 0), Cause::Move);
        assert_eq!(list.all.places.len(), 3);
        list.forget("web");
        assert_eq!(lines(&list, List::All), expect(&[("a", 0)]));
        list.renamed(Path::new("/a"), Path::new("/c"));
        list.reopened("a", "c");
        assert_eq!(list.all.places[0].path.as_deref(), Some(Path::new("/c")));
        assert_eq!(lines(&list, List::All), expect(&[("c", 0)]));
        list.forget_file(Path::new("/c"));
        assert!(!list.can(List::All, Step::Last));
    }

    #[test]
    fn places_go_with_their_group() {
        let mut list = Locations::default();
        for (tab, group) in [("a", 1), ("b", 2), ("a", 1), ("c", 2)] {
            let place = Place {
                group,
                ..at(tab, 0)
            };
            list.note(place, Cause::Move);
        }
        // One tab moved to the first group before the second one closed.
        list.regroup(&[("a".into(), 1), ("c".into(), 1)], &[1]);
        assert_eq!(lines(&list, List::All), expect(&[("a", 0), ("c", 0)]));
        assert!(list.all.places.iter().all(|place| place.group == 1));
        assert!(!list.can(List::All, Step::Forward));
    }

    #[test]
    fn old_places_make_room_for_new_ones() {
        let mut list = Locations::default();
        for tab in 0..80 {
            list.note(at(&tab.to_string(), 0), Cause::Move);
        }
        assert_eq!(list.all.places.len(), LIMIT);
        assert_eq!(list.all.places[0].tab, "30");
        assert_eq!(list.all.index, LIMIT - 1);
        assert_eq!(list.step(List::All, Step::Back, None).unwrap().tab, "78");
    }
}
