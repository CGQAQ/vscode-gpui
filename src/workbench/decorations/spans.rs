//! The ranges that an extension has decorated, and how they follow the text.
use super::*;
use document::Tracked;
use host::HoverText;

/// What a range does with text that is typed at its edges, as
/// `DecorationRangeBehavior` numbers it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Behavior {
    /// Whether text right before the range becomes a part of it.
    before: bool,
    after: bool,
}

impl From<u8> for Behavior {
    fn from(number: u8) -> Self {
        Self {
            before: matches!(number, 0 | 2),
            after: matches!(number, 0 | 3),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Span {
    pub range: Range<usize>,
    /// Which of the looks is its own.
    pub own: Option<usize>,
    /// What a hover over it says.
    pub says: Option<Rc<[HoverText]>>,
}

/// Ranges in the order in which they begin.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Spans {
    list: Vec<Span>,
    /// How far the ranges up to each one reach.
    reach: Vec<usize>,
}

/// The change from one text to another, or none if they are the same.
pub(super) fn between(old: &Rope, new: &Rope) -> Option<Tracked> {
    let same = |(a, b): &(u8, u8)| a == b;
    let first = old.bytes().zip(new.bytes()).take_while(same).count();
    if first == old.len() && first == new.len() {
        return None;
    }
    let most = old.len().min(new.len()) - first;
    let ends = old
        .bytes_at(old.len())
        .reversed()
        .zip(new.bytes_at(new.len()).reversed());
    let last = ends.take(most).take_while(same).count();
    // The same bytes can be parts of different letters.
    let first = old.floor_char_boundary(first);
    let end = old.ceil_char_boundary(old.len() - last);
    let length = new.len() - (old.len() - end) - first;
    Some(Tracked::new([(first..end, length)]))
}

impl Spans {
    pub fn new(mut list: Vec<Span>) -> Self {
        list.sort_by_key(|span| span.range.start);
        let mut spans = Self {
            list,
            reach: vec![],
        };
        spans.measure();
        spans
    }

    fn measure(&mut self) {
        let mut most = 0;
        self.reach.clear();
        self.reach.extend(self.list.iter().map(|span| {
            most = most.max(span.range.end);
            most
        }));
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Span> {
        self.list.iter()
    }

    pub fn ranges(&self) -> Vec<Range<usize>> {
        self.list.iter().map(|span| span.range.clone()).collect()
    }

    /// Those that touch a part of the text.
    pub fn within(&self, shown: Range<usize>) -> impl Iterator<Item = &Span> {
        let first = self.reach.partition_point(|end| *end < shown.start);
        self.list[first..]
            .iter()
            .take_while(move |span| span.range.start <= shown.end)
            .filter(move |span| span.range.end >= shown.start)
    }

    /// Follow a change of the text.
    pub fn follow(&mut self, edits: &Tracked, behavior: Behavior) {
        let Some((old, _)) = edits.cover() else {
            return;
        };
        let first = self.reach.partition_point(|end| *end < old.start);
        for Span { range, .. } in &mut self.list[first..] {
            let start = edits.place(range.start, behavior.before);
            let end = edits.place(range.end, !behavior.after);
            *range = start..end.max(start);
        }
        self.list.sort_by_key(|span| span.range.start);
        self.measure();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(ranges: &[Range<usize>]) -> Spans {
        let span = |range: &Range<usize>| Span {
            range: range.clone(),
            own: None,
            says: None,
        };
        Spans::new(ranges.iter().map(span).collect())
    }

    #[test]
    fn only_ranges_near_the_screen_are_looked_at() {
        let spans = spans(&[40..50, 0..100, 5..6, 60..60]);
        let within = |range| {
            let found = spans.within(range).map(|span| span.range.clone());
            found.collect::<Vec<_>>()
        };
        assert_eq!(within(45..46), [0..100, 40..50]);
        assert_eq!(within(6..7), [0..100, 5..6]);
        assert_eq!(within(60..61), [0..100, 60..60]);
        assert_eq!(within(101..200), [] as [Range<usize>; 0]);
    }

    /// The table of `DecorationRangeBehavior`, with text at both edges.
    #[test]
    fn ranges_grow_at_their_edges_as_their_type_wants() {
        let typed = |number: u8, at: usize| {
            let mut spans = spans(std::slice::from_ref(&(4..8)));
            spans.follow(&Tracked::new([(at..at, 2)]), number.into());
            spans.ranges()[0].clone()
        };
        let all = [
            (0, 4..10, 4..10),
            (1, 6..10, 4..8),
            (2, 4..10, 4..8),
            (3, 6..10, 4..10),
        ];
        for (number, before, after) in all {
            assert_eq!(typed(number, 4), before, "before, {number}");
            assert_eq!(typed(number, 8), after, "after, {number}");
            assert_eq!(typed(number, 6), 4..10, "inside, {number}");
            assert_eq!(typed(number, 1), 6..10, "in front, {number}");
            assert_eq!(typed(number, 9), 4..8, "behind, {number}");
        }
    }

    #[test]
    fn deleted_text_leaves_an_empty_range() {
        let mut list = spans(&[0..2, 4..8, 9..12]);
        list.follow(&Tracked::new([(3..9, 0)]), 0.into());
        assert_eq!(list.ranges(), [0..2, 3..3, 3..6]);
        list.follow(&Tracked::new([(3..3, 5)]), 0.into());
        assert_eq!(list.ranges(), [0..2, 3..8, 3..11]);
        list.follow(&Tracked::new([(5..5, 1)]), 0.into());
        assert_eq!(list.ranges(), [0..2, 3..9, 3..12]);
    }

    #[test]
    fn changes_leave_the_ranges_in_front_of_them_alone() {
        let mut list = spans(&[0..2, 4..8]);
        list.follow(&Tracked::new([(20..25, 1)]), 0.into());
        list.follow(&Tracked::default(), 0.into());
        assert_eq!(list.ranges(), [0..2, 4..8]);
    }
}
