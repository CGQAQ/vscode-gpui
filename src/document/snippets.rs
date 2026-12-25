//! A snippet lives in one editor, after its insertion has been applied.
//! GPUI's multiple selections perform linked edits as one undo transaction.
//! This model only tracks the fields and decides when to leave snippet mode.
//! After snippetSession.ts of Code - OSS, Copyright (c) Microsoft
//! Corporation, MIT License.
use super::tracked::Tracked;
use gpui::SharedString;
use gpui_kit::component::input::{InputEdit, InputEditsEvent, Rope};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

const MAX_STOPS: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Absolute UTF-16 offsets in the entire LF-normalized post-insertion text.
/// A field comes before those inside of it.
#[derive(serde::Deserialize, Debug, Default)]
pub(crate) struct Tabstop {
    index: usize,
    start: usize,
    end: usize,
    /// How many fields it is in.
    #[serde(default)]
    depth: usize,
    /// The cursor that got this copy of the snippet, the primary one first.
    #[serde(default)]
    cursor: usize,
    /// The snippet has no other field and ends here.
    #[serde(default)]
    alone: bool,
    #[serde(default)]
    choices: Vec<String>,
    transform: Option<Value>,
}

struct PendingTransform {
    session: u64,
    version: u64,
    selections: Vec<(Range<usize>, bool)>,
    backwards: bool,
}

#[derive(Clone, Debug)]
struct Stop {
    /// Its place in the order of the fields. 0 is the end of the snippet.
    index: usize,
    range: Range<usize>,
    parent: Option<usize>,
    /// It came with text of its own. If that is gone, nobody stops here.
    text: bool,
    /// Only the first occurrence of a field needs the available options.
    choices: Vec<String>,
    /// Only transformed occurrences are replaced on leaving a group.
    transform: Option<Value>,
}

/// The fields that one cursor got.
#[derive(Clone, Debug)]
struct Part {
    /// UTF-8 ranges in document order, including empty placeholders.
    stops: Vec<Stop>,
    /// Indices into stops, grouped by tabstop number with $0 last.
    groups: Vec<Vec<usize>>,
    current: usize,
}

impl Part {
    fn new(stops: Vec<Stop>) -> Self {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (i, stop) in stops.iter().enumerate() {
            let key = (stop.index == 0, stop.index);
            groups.entry(key).or_default().push(i);
        }
        Self {
            stops,
            groups: groups.into_values().collect(),
            current: 0,
        }
    }

    fn active(&self) -> &[usize] {
        &self.groups[self.current]
    }

    /// A field and those that it is in.
    fn around(&self, i: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(i), |&i| self.stops[i].parent)
    }

    /// The current fields and those around them grow with text at their
    /// edges. The end never does.
    fn growing(&self) -> Vec<bool> {
        let mut growing = vec![false; self.stops.len()];
        for i in self.active().iter().flat_map(|&i| self.around(i)) {
            growing[i] = self.stops[i].index != 0;
        }
        growing
    }

    fn follow(&mut self, edit: &Tracked, growing: &[bool]) {
        for (stop, &grows) in self.stops.iter_mut().zip(growing) {
            stop.range = if grows {
                let start = edit.place(stop.range.start, true);
                start..edit.place(stop.range.end, false).max(start)
            } else {
                edit.mark(&stop.range)
            };
        }
    }

    fn has_text(&self, i: usize) -> bool {
        let mut inside = self.stops[i..].iter().zip(i..);
        inside.any(|(stop, at)| stop.text && self.around(at).any(|at| at == i))
    }

    /// Whether somebody deleted the text of a field, or of one around it.
    fn is_gone(&self, i: usize) -> bool {
        self.around(i)
            .any(|i| self.stops[i].range.is_empty() && self.has_text(i))
    }

    fn advance(&mut self, backwards: bool) -> bool {
        let first = self.current;
        loop {
            self.current = match backwards {
                true if self.current > 0 => self.current - 1,
                false if self.current + 1 < self.groups.len() => self.current + 1,
                _ => return self.current != first,
            };
            if !self.active().iter().all(|&i| self.is_gone(i)) {
                return true;
            }
        }
    }

    fn covers(&self, i: usize, inner: &Self) -> bool {
        let slot = &self.stops[i].range;
        let within = |stop: &Stop| slot.start <= stop.range.start && stop.range.end <= slot.end;
        inner.stops.iter().all(within)
    }

    /// Puts other snippets in the place of a field. Their fields come right
    /// after those with a lower number.
    fn merge(&mut self, mut inner: BTreeMap<usize, Part>) {
        let mut stops = Vec::<Stop>::with_capacity(self.stops.len());
        // The old number of a field, and the one in the inner snippet.
        let mut order = vec![];
        let mut places = vec![None; self.stops.len()];
        let mut first = None;
        for (i, stop) in self.stops.iter().enumerate() {
            let parent = stop.parent.and_then(|parent| places[parent]);
            if let Some(part) = inner.remove(&i) {
                let base = stops.len();
                let last = part.stops.iter().map(|stop| stop.index).max().unwrap_or(0) + 1;
                first.get_or_insert(base + part.groups[0][0]);
                let mut own = stop.range.len();
                for stop in part.stops {
                    if stop.parent.is_none() {
                        own = own.saturating_sub(stop.range.len());
                    }
                    order.push((
                        order_of(self.stops[i].index),
                        if stop.index == 0 { last } else { stop.index },
                    ));
                    let parent = stop.parent.map(|parent| base + parent).or(parent);
                    stops.push(Stop { parent, ..stop });
                }
                if let Some(parent) = parent {
                    stops[parent].text |= own > 0;
                }
            } else if stop.parent.is_none() || parent.is_some() {
                // What was inside of a replaced field is gone with it.
                places[i] = Some(stops.len());
                order.push((order_of(stop.index), 0));
                stops.push(Stop {
                    parent,
                    ..stop.clone()
                });
            }
        }
        let numbers: BTreeSet<_> = order.iter().copied().collect();
        for (stop, order) in stops.iter_mut().zip(&order) {
            stop.index = match order.0 {
                usize::MAX => 0,
                _ => numbers.range(..=order).count(),
            };
        }
        *self = Self::new(stops);
        if let Some(first) = first {
            let holds = |group: &Vec<usize>| group.contains(&first);
            self.current = self.groups.iter().position(holds).unwrap_or(0);
        }
    }
}

/// The end comes after all numbers.
fn order_of(index: usize) -> usize {
    index.checked_sub(1).map_or(usize::MAX, |_| index)
}

pub(crate) struct Snippet {
    parts: Vec<Part>,
    pending: Option<PendingTransform>,
    /// It is only text with a cursor behind it.
    alone: bool,
    /// Undo that leads back to this text ends the session.
    before: Option<SharedString>,
    len: usize,
    /// Go through all remaining fields without a stop.
    pub(crate) finishes: bool,
}

impl Snippet {
    /// The host supplies the final stop. Return None for unsupported layouts
    /// so the caller can still insert the rendered text as a regular edit.
    pub(crate) fn new(text: &str, mut stops: Vec<Tabstop>) -> Option<Self> {
        if stops.is_empty() || stops.len() > MAX_STOPS || text.len() > MAX_BYTES {
            return None;
        }
        // Convert in one forward pass. Overshooting a requested offset splits
        // a surrogate.
        let places: BTreeSet<_> = stops.iter().flat_map(|s| [s.start, s.end]).collect();
        let (mut chars, mut units, mut byte) = (text.chars(), 0, 0);
        let mut bytes = BTreeMap::new();
        for target in places {
            while units < target {
                let ch = chars.next()?;
                units += ch.len_utf16();
                byte += ch.len_utf8();
            }
            if units != target {
                return None;
            }
            bytes.insert(target, byte);
        }
        stops.sort_by_key(|stop| stop.start);
        let alone = stops.iter().all(|stop| stop.alone);
        let mut parts = BTreeMap::<usize, Vec<Stop>>::new();
        for stop in stops {
            let range = bytes[&stop.start]..bytes[&stop.end];
            let part = parts.entry(stop.cursor).or_default();
            // The field before and those around it, from the inside.
            let open = std::iter::successors(part.len().checked_sub(1), |&i| part[i].parent);
            let open: Vec<_> = open.collect();
            let closed = open.len().checked_sub(stop.depth)?;
            let parent = open.get(closed).copied();
            if range.start > range.end
                || open[..closed]
                    .iter()
                    .any(|&i| part[i].range.end > range.start)
                || parent.is_some_and(|i| part[i].range.end < range.end)
            {
                return None;
            }
            let offered = (2..=128).contains(&stop.choices.len())
                && stop.choices[0] == text[range.clone()]
                && (stop.choices.iter())
                    .all(|s| s.len() <= 1024 && !s.contains(['\n', '\r', '\0']));
            part.push(Stop {
                index: stop.index,
                range,
                parent,
                text: false,
                choices: if offered { stop.choices } else { vec![] },
                transform: stop.transform,
            });
        }
        for part in parts.values_mut() {
            for i in 0..part.len() {
                let inside = (part.iter()).filter(|stop| stop.parent == Some(i));
                let inside: usize = inside.map(|stop| stop.range.len()).sum();
                part[i].text = part[i].range.len() > inside;
            }
        }
        let parts: Vec<_> = parts.into_values().map(Part::new).collect();
        let ends = |part: &Part| part.stops.iter().any(|stop| stop.index == 0);
        parts.iter().all(ends).then_some(Self {
            parts,
            pending: None,
            alone,
            before: None,
            len: text.len(),
            finishes: false,
        })
    }

    /// Without the snippet the document has this text.
    pub(crate) fn since(mut self, before: SharedString) -> Self {
        self.before.get_or_insert(before);
        self
    }

    /// Whether nothing at all came in.
    pub(crate) fn is_empty(&self) -> bool {
        let mut stops = self.parts.iter().flat_map(|part| &part.stops);
        stops.all(|stop| stop.range.is_empty())
    }

    /// Whether somebody is already going through the fields.
    pub(crate) fn goes_on(&self) -> bool {
        self.before.is_some()
    }

    /// What there is after this snippet was inserted while another one was
    /// going on.
    pub(crate) fn within(self, outer: Option<Self>) -> Option<Self> {
        let snippet = match outer {
            Some(mut outer) => match outer.merge(self) {
                Ok(()) => outer,
                Err(alone) => alone,
            },
            None => self,
        };
        Some(snippet).filter(|snippet| !snippet.is_final())
    }

    /// Whether it needs no fields of its own inside of another snippet.
    pub(crate) fn is_plain(&self) -> bool {
        self.alone
    }

    /// The occurrences of a field that other parts are in, one in each.
    fn places(&self, index: usize, inner: &[Part]) -> Option<Vec<(usize, usize)>> {
        let mut free = vec![];
        for (part, fields) in self.parts.iter().enumerate() {
            let stops = fields.stops.iter().enumerate();
            let stops = stops.filter(|(_, stop)| stop.index == index);
            free.extend(stops.map(|(i, _)| (part, i)));
        }
        if inner.len() != free.len() {
            return None;
        }
        let place = |part: &Part| {
            let covers = |&(outer, i): &(usize, usize)| self.parts[outer].covers(i, part);
            Some(free.remove(free.iter().position(covers)?))
        };
        inner.iter().map(place).collect()
    }

    /// A snippet that was inserted in the current fields, or in others that
    /// the cursors are in, becomes a part of this one. It comes back if it is
    /// somewhere else.
    pub(crate) fn merge(&mut self, inner: Self) -> Result<(), Self> {
        // The current field comes first, then the smallest one.
        let first = &self.parts[0];
        let mut all: Vec<_> = first.stops.iter().filter(|stop| stop.index != 0).collect();
        let current = first.stops[first.active()[0]].index;
        all.sort_by_key(|stop| (stop.index != current, stop.range.len()));
        let places = (all.iter()).find_map(|stop| self.places(stop.index, &inner.parts));
        let Some(places) = places.filter(|_| inner.len == self.len) else {
            return Err(inner);
        };
        self.pending = None;
        let mut merged = vec![BTreeMap::new(); self.parts.len()];
        for ((part, i), inner) in places.into_iter().zip(inner.parts) {
            merged[part].insert(i, inner);
        }
        for (part, inner) in self.parts.iter_mut().zip(merged) {
            part.merge(inner);
        }
        Ok(())
    }

    /// The fields that are current, those of the primary cursor first.
    fn active(&self) -> impl Iterator<Item = &Stop> {
        let current = self.parts.iter().map(|part| (part, part.active()));
        current.flat_map(|(part, group)| group.iter().map(|&i| &part.stops[i]))
    }

    pub(crate) fn choices(&self) -> Option<&[String]> {
        let choices = &self.active().next()?.choices;
        (!choices.is_empty()).then_some(choices)
    }

    pub(crate) fn current_text<'a>(&self, text: &'a str) -> Option<&'a str> {
        let plain = self.active().find(|stop| stop.transform.is_none());
        text.get(plain.or(self.active().next())?.range.clone())
    }

    pub(crate) fn needs_replacement(&self, text: &str, value: &str) -> bool {
        self.active()
            .any(|stop| text.get(stop.range.clone()) != Some(value))
    }

    pub(crate) fn selections(&self) -> Vec<(Range<usize>, bool)> {
        self.active()
            .map(|stop| (stop.range.clone(), false))
            .collect()
    }

    /// Apply these final selections before dropping the session.
    pub(crate) fn is_final(&self) -> bool {
        self.parts[0].current + 1 == self.parts[0].groups.len()
    }

    /// Whether no field comes before this one.
    pub(crate) fn is_first(&self) -> bool {
        self.parts[0].current == 0
    }

    /// False at either boundary leaves the current group unchanged. Fields
    /// whose text was deleted are skipped.
    pub(crate) fn advance(&mut self, backwards: bool) -> bool {
        self.pending = None;
        let moved = self.parts.iter_mut().map(|part| part.advance(backwards));
        moved.fold(false, |any, moved| any | moved)
    }

    /// Whether exactly the current fields are selected.
    pub(crate) fn is_at(&self, selections: &[(Range<usize>, bool)]) -> bool {
        let sorted = |ranges: Vec<(Range<usize>, bool)>| {
            let ranges = ranges
                .into_iter()
                .map(|(range, _)| (range.start, range.end));
            ranges.collect::<BTreeSet<_>>()
        };
        sorted(self.selections()) == sorted(selections.to_vec())
    }

    /// A click that drops a mirror ends the session. Any other field that has
    /// all the cursors is fine.
    pub(crate) fn contains(&self, selections: &[(Range<usize>, bool)]) -> bool {
        let mut actual: Vec<_> = selections.iter().map(|(range, _)| range).collect();
        actual.sort_unstable_by_key(|range| (range.start, range.end));
        let indices = self.parts[0]
            .groups
            .iter()
            .map(|group| self.parts[0].stops[group[0]].index);
        indices.filter(|&index| index != 0).any(|index| {
            let mut slots = vec![];
            for part in &self.parts {
                let known = slots.len();
                let group = part.stops.iter().filter(|stop| stop.index == index);
                slots.extend(group.map(|stop| &stop.range));
                if slots.len() == known {
                    return false;
                }
            }
            slots.sort_unstable_by_key(|range| (range.start, range.end));
            slots.len() == actual.len()
                && (slots.iter().zip(&actual))
                    .all(|(slot, range)| slot.start <= range.start && range.end <= slot.end)
        })
    }

    pub(crate) fn transform_request(
        &mut self,
        text: &str,
        version: u64,
        selections: Vec<(Range<usize>, bool)>,
        session: u64,
        backwards: bool,
    ) -> Option<Value> {
        if self.is_final()
            || (backwards && self.is_first())
            || text.len() != self.len
            || !self.contains(&selections)
        {
            return None;
        }
        let mut fields = Vec::new();
        for stop in self.active() {
            if let Some(transform) = &stop.transform {
                fields.push(json!({"transform":transform,"text":text.get(stop.range.clone())?}));
            }
        }
        if fields.is_empty() {
            return None;
        }
        self.pending = Some(PendingTransform {
            session,
            version,
            selections,
            backwards,
        });
        Some(json!({"type":"snippetTransform","session":session,"fields":fields}))
    }

    // A replacement snippet owns a different pending token even if it was
    // inserted without changing the document version or cursor positions.
    pub(crate) fn take_transform(
        &mut self,
        session: u64,
        version: u64,
        selections: &[(Range<usize>, bool)],
    ) -> Option<bool> {
        let pending = self.pending.take_if(|p| p.session == session)?;
        (pending.version == version && pending.selections == selections)
            .then_some(pending.backwards)
    }

    /// Validate and rebase every UTF-8 range before committing any changes.
    /// Results are in the order of the request.
    pub(crate) fn transformed(&mut self, before: &str, values: &[String]) -> Option<String> {
        let transformed = self.active().filter(|stop| stop.transform.is_some());
        let ranges: Vec<_> = transformed.map(|stop| stop.range.clone()).collect();
        if before.len() != self.len || values.is_empty() || values.len() != ranges.len() {
            return None;
        }
        let mut edits: Vec<_> = ranges.into_iter().zip(values).collect();
        edits.sort_by_key(|(range, _)| Reverse((range.start, range.end)));
        let size = edits.iter().map(|(_, value)| value.len()).sum::<usize>();
        if edits.windows(2).any(|two| two[1].0.end > two[0].0.start)
            || edits.iter().any(|(_, value)| value.contains(['\0', '\r']))
            || before.len() + size > MAX_BYTES
        {
            return None;
        }
        let mut parts = self.parts.clone();
        let mut result = before.to_owned();
        for (range, value) in edits {
            before.get(range.clone())?;
            follow(&mut parts, range.clone(), value.len());
            result.replace_range(range, value);
        }
        settle(&mut parts, |at| result.is_char_boundary(at));
        self.parts = parts;
        self.len = result.len();
        Some(result)
    }

    /// Feed each subsequent InputEditsEvent exactly once, before checking the
    /// resulting selections. The known edits are what the only one of the event
    /// consists of. False cancels tracking without altering the text.
    pub(crate) fn update(&mut self, event: &InputEditsEvent, known: Option<&Tracked>) -> bool {
        self.pending = None;
        self.finishes = false;
        match known.zip(event.edits().last()) {
            Some((known, (_, text))) => self.go_along(known, text),
            None => self.apply(event.edits()),
        }
    }

    fn go_along(&mut self, edits: &Tracked, text: &Rope) -> bool {
        let mut len = self.len;
        let steps = edits.iter().rev().map(|edit| {
            let end = edit.old.start + edit.new.len();
            len = (len + edit.new.len()).saturating_sub(edit.old.len());
            (edit.old.clone(), end, len)
        });
        self.go(steps.collect(), text)
    }

    fn apply(&mut self, edits: &[(InputEdit, Rope)]) -> bool {
        let Some((_, text)) = edits.last() else {
            return !self.is_final();
        };
        let steps = edits.iter().map(|(edit, after)| {
            let old = edit.start_byte..edit.old_end_byte;
            (old, edit.new_end_byte, after.len())
        });
        self.go(steps.collect(), text)
    }

    /// Each step is a range that is replaced in the text of the step before,
    /// where the new text ends, and how long all of it is then. Those of several
    /// cursors normally arrive right to left.
    fn go(&mut self, steps: Vec<(Range<usize>, usize, usize)>, text: &Rope) -> bool {
        if self.is_final() || steps.len() > MAX_STOPS * 4 {
            return false;
        }
        let mut parts = self.parts.clone();
        let mut len = self.len;
        for (old, new, after) in steps {
            if old.start > old.end
                || old.end > len
                || old.start > new
                || new > after
                || after > MAX_BYTES
                || len - old.end != after - new
            {
                return false;
            }
            let length = new - old.start;
            follow(&mut parts, old, length);
            len = after;
        }
        if len != text.len() {
            return false;
        }
        settle(&mut parts, |at| text.is_char_boundary(at));
        self.parts = parts;
        self.len = len;
        let before = self.before.as_ref().filter(|before| before.len() == len);
        !before.is_some_and(|before| {
            text.try_slice(0..len)
                .is_ok_and(|text| text == before.as_ref())
        })
    }
}

fn follow(parts: &mut [Part], range: Range<usize>, length: usize) {
    let edit = Tracked::new([(range, length)]);
    for part in parts {
        let growing = part.growing();
        part.follow(&edit, &growing);
    }
}

/// A mark in the middle of replaced text can get into a letter.
fn settle(parts: &mut [Part], is_boundary: impl Fn(usize) -> bool) {
    let floor = |at: usize| (0..=at).rev().find(|&at| is_boundary(at)).unwrap_or(0);
    for stop in parts.iter_mut().flat_map(|part| &mut part.stops) {
        stop.range = floor(stop.range.start)..floor(stop.range.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::input::Point;

    fn stop(index: usize, range: Range<usize>) -> Tabstop {
        Tabstop {
            index,
            start: range.start,
            end: range.end,
            ..Tabstop::default()
        }
    }

    // InputEditsEvent owns private fields. Exercise its public batch format;
    // the tracker uses byte coordinates, independent of row/column metadata.
    fn edit(old: Range<usize>, new_end: usize, after: &str) -> (InputEdit, Rope) {
        let point = Point::new(0, 0);
        (
            InputEdit {
                start_byte: old.start,
                old_end_byte: old.end,
                new_end_byte: new_end,
                start_position: point,
                old_end_position: point,
                new_end_position: point,
            },
            Rope::from(after),
        )
    }

    #[test]
    fn navigation_uses_numeric_order_and_absolute_utf16_offsets() {
        let mut s = Snippet::new(
            "🌐\n東京 / name!",
            vec![stop(0, 12..12), stop(12, 3..5), stop(2, 8..12)],
        )
        .unwrap();
        assert!(!s.advance(true));
        assert_eq!(s.selections(), [(14..18, false)]);
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(5..11, false)]);
        assert!(s.advance(true));
        assert_eq!(s.selections(), [(14..18, false)]);
        assert!(s.advance(false));
        assert!(!s.is_final());
        assert!(s.advance(false));
        assert!(s.is_final());
        assert_eq!(s.selections(), [(18..18, false)]);
        assert!(!s.advance(false));
        assert!(Snippet::new("", vec![stop(0, 0..0)]).unwrap().is_final());
    }

    #[test]
    fn linked_replacements_and_typing_track_every_mirror_and_later_stop() {
        let mut s = Snippet::new(
            "ab + ab : x",
            vec![
                stop(1, 5..7),
                stop(1, 0..2),
                stop(2, 10..11),
                stop(0, 11..11),
            ],
        )
        .unwrap();
        assert_eq!(s.selections(), [(0..2, false), (5..7, false)]);
        assert!(s.apply(&[edit(5..7, 9, "ab + 🙂 : x"), edit(0..2, 4, "🙂 + 🙂 : x"),]));
        assert_eq!(s.selections(), [(0..4, false), (7..11, false)]);
        assert!(s.contains(&[(11..11, false), (4..4, false)]));
        assert!(s.contains(&[(0..4, true), (7..11, true)]));
        assert!(s.contains(&[(0..0, false), (11..11, false)]));
        // The cursor may go to another field, but not to one of two mirrors.
        assert!(s.contains(&[(14..15, false)]));
        assert!(!s.contains(&[(4..4, false)]));
        assert!(!s.contains(&[(5..5, false), (12..12, false)]));
        assert!(s.apply(&[
            edit(11..11, 12, "🙂 + 🙂! : x"),
            edit(4..4, 5, "🙂! + 🙂! : x"),
        ]));
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(16..17, false)]);
        assert!(s.advance(true));
        assert_eq!(s.selections(), [(0..5, false), (8..13, false)]);
        assert!(s.advance(false));
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(17..17, false)]);
    }

    #[test]
    fn empty_stops_keep_their_order_through_insertions_and_deletions() {
        let mut s = Snippet::new("", vec![stop(1, 0..0), stop(2, 0..0), stop(0, 0..0)]).unwrap();
        assert!(s.apply(&[edit(0..0, 4, "🌐")]));
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(4..4, false)]);
        assert!(s.apply(&[edit(4..4, 8, "🌐é\nq")]));
        assert!(s.advance(true));
        assert_eq!(s.selections(), [(0..4, false)]);
        assert!(s.apply(&[edit(0..4, 0, "é\nq")]));
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(0..4, false)]);
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(4..4, false)]);
    }

    #[test]
    fn invalid_boundaries_overlaps_and_unrepresentable_mirrors_are_rejected() {
        assert!(Snippet::new("", vec![]).is_none());
        assert!(Snippet::new("a", vec![stop(1, 0..1)]).is_none());
        assert!(Snippet::new("a🦀", vec![stop(0, 2..2)]).is_none());
        assert!(Snippet::new("a", vec![stop(0, 0..usize::MAX)]).is_none());
        assert!(
            Snippet::new(
                "ab",
                vec![Tabstop {
                    end: 1,
                    ..stop(0, 2..2)
                }]
            )
            .is_none()
        );
        assert!(Snippet::new("", (0..=MAX_STOPS).map(|i| stop(i, 0..0)).collect()).is_none());
        for stops in [
            vec![stop(1, 0..2), stop(2, 1..3), stop(0, 3..3)],
            vec![stop(1, 0..3), stop(0, 1..1)],
            vec![stop(1, 0..1), inside(1, stop(2, 1..2)), stop(0, 3..3)],
            vec![inside(1, stop(1, 0..1)), stop(0, 3..3)],
        ] {
            assert!(Snippet::new("aab", stops).is_none());
        }
    }

    #[test]
    fn choices_follow_their_field_across_linked_edits_and_navigation() {
        let colors = vec!["red".to_string(), "green".to_string()];
        let mut field = stop(1, 0..3);
        field.choices = colors.clone();
        let mut s = Snippet::new(
            "red/red x",
            vec![stop(0, 9..9), stop(2, 8..9), stop(1, 4..7), field],
        )
        .unwrap();
        assert_eq!(s.choices(), Some(colors.as_slice()));
        assert!(s.apply(&[edit(4..7, 9, "red/green x"), edit(0..3, 5, "green/green x")]));
        assert!(s.advance(false));
        assert!(s.choices().is_none());
        assert_eq!(s.selections(), [(12..13, false)]);
        assert!(s.advance(true));
        assert_eq!(s.choices(), Some(colors.as_slice()));
        assert_eq!(s.current_text("green/green x"), Some("green"));
        assert_eq!(s.selections(), [(0..5, false), (6..11, false)]);
    }

    fn inside(depth: usize, stop: Tabstop) -> Tabstop {
        Tabstop { depth, ..stop }
    }

    fn typed(snippet: &mut Snippet, range: Range<usize>, new: &str, after: &str) {
        assert!(snippet.apply(&[edit(range.clone(), range.start + new.len(), after)]));
    }

    fn at(snippet: &Snippet) -> Vec<(usize, usize)> {
        let selections = snippet.selections().into_iter();
        selections
            .map(|(range, _)| (range.start, range.end))
            .collect()
    }

    #[test]
    fn fields_are_inside_of_others_until_somebody_replaces_those() {
        // f(${1:a, ${2:b}}) ${3:c}
        let fields = || {
            vec![
                stop(1, 2..6),
                inside(1, stop(2, 5..6)),
                stop(3, 8..9),
                stop(0, 9..9),
            ]
        };
        let mut s = Snippet::new("f(a, b) c", fields()).unwrap();
        assert_eq!(at(&s), [(2, 6)]);
        assert!(s.advance(false));
        assert_eq!(at(&s), [(5, 6)]);
        // The field around this one grows as well.
        typed(&mut s, 5..6, "xyz", "f(a, xyz) c");
        assert!(s.advance(true));
        assert_eq!(at(&s), [(2, 8)]);
        assert!(s.contains(&[(6..7, false)]));
        // Nobody stops at a field that is gone.
        typed(&mut s, 2..8, "", "f() c");
        assert!(s.advance(false));
        assert_eq!(at(&s), [(4, 5)]);
        assert!(!s.is_first());
        assert!(s.advance(true));
        assert_eq!(at(&s), [(2, 2)]);
        assert!(s.is_first());
    }

    #[test]
    fn edits_elsewhere_move_the_fields() {
        let mut s =
            Snippet::new("f(a, b)", vec![stop(1, 2..3), stop(2, 5..6), stop(0, 7..7)]).unwrap();
        typed(&mut s, 0..0, "use f;\n", "use f;\nf(a, b)");
        assert_eq!(at(&s), [(9, 10)]);
        typed(&mut s, 12..13, "bb", "use f;\nf(a, bb)");
        assert!(s.advance(false));
        assert_eq!(at(&s), [(12, 13)]);
        // Text next to a field that is not current stays outside.
        typed(&mut s, 10..10, "!", "use f;\nf(a!, bb)");
        assert!(s.advance(true));
        assert_eq!(at(&s), [(9, 10)]);
    }

    #[test]
    fn a_snippet_in_a_field_becomes_a_part_of_the_other() {
        // f($1, $2)
        let mut s =
            Snippet::new("f(, )", vec![stop(1, 2..2), stop(2, 4..4), stop(0, 5..5)]).unwrap();
        typed(&mut s, 2..2, "g(a, )", "f(g(a, ), )");
        let inner = |stops| Snippet::new("f(g(a, ), )", stops).unwrap();
        let fields = || vec![stop(1, 4..5), stop(2, 7..7), stop(0, 8..8)];
        assert!(s.merge(inner(fields())).is_ok());
        let mut seen = vec![at(&s)];
        while s.advance(false) {
            seen.push(at(&s));
        }
        assert_eq!(seen.concat(), [(4, 5), (7, 7), (8, 8), (10, 10), (11, 11)]);
        assert!(s.is_final());
        // In another field than the current one, if the cursor is there.
        while s.advance(true) {}
        assert!(s.merge(inner(vec![stop(0, 10..10)])).is_ok());
        assert_eq!(at(&s), [(10, 10)]);
        assert!(s.advance(true));
        assert_eq!(at(&s), [(8, 8)]);
        // Somewhere else it stays on its own.
        assert!(s.merge(inner(vec![stop(1, 0..1), stop(0, 1..1)])).is_err());
        assert!(
            s.merge(Snippet::new("", vec![stop(0, 0..0)]).unwrap())
                .is_err()
        );
    }

    #[test]
    fn mirrors_and_cursors_each_take_a_snippet_of_their_own() {
        let new = || Snippet::new(" + ", vec![stop(1, 0..0), stop(1, 3..3), stop(0, 3..3)]);
        let (mut s, mut other) = (new().unwrap(), new().unwrap());
        assert!(s.apply(&[edit(3..3, 6, " + g()"), edit(0..0, 3, "g() + g()")]));
        // The editor can report both insertions as one.
        let both = Tracked::new([(0..0, 3), (3..3, 3)]);
        assert!(other.go_along(&both, &Rope::from("g() + g()")));
        assert_eq!(at(&other), at(&s));
        assert_eq!(at(&s), [(0, 3), (6, 9)]);
        assert!(!other.go_along(&both, &Rope::from("g() + g()")));
        let part = |cursor, at: usize| {
            [stop(1, at..at), stop(0, at + 1..at + 1)].map(|stop| Tabstop { cursor, ..stop })
        };
        let stops = part(0, 2).into_iter().chain(part(1, 8)).collect();
        assert!(s.merge(Snippet::new("g() + g()", stops).unwrap()).is_ok());
        assert_eq!(at(&s), [(2, 2), (8, 8)]);
        assert!(s.apply(&[edit(8..8, 9, "g() + g(x)"), edit(2..2, 3, "g(x) + g(x)")]));
        assert!(s.advance(false));
        assert_eq!(at(&s), [(4, 4), (11, 11)]);
        assert!(s.advance(false) && s.is_final());

        // The first selection is that of the primary cursor.
        let stops = part(1, 0).into_iter().chain(part(0, 5)).collect();
        let s = Snippet::new("ab cd ef", stops).unwrap();
        assert_eq!(at(&s), [(5, 5), (0, 0)]);
        assert!(!s.contains(&[(5..5, false)]));
        assert!(s.contains(&[(0..0, false), (5..5, false)]));
    }

    #[test]
    fn undo_of_the_insertion_ends_it() {
        let fields = vec![stop(1, 1..2), stop(0, 3..3)];
        let mut s = Snippet::new("(a)", fields).unwrap().since("".into());
        typed(&mut s, 1..2, "bc", "(bc)");
        assert!(!s.apply(&[edit(0..4, 0, "")]));
        let alone = Tabstop {
            alone: true,
            ..stop(0, 3..3)
        };
        assert!(Snippet::new("foo", vec![alone]).unwrap().is_plain());
        assert!(!s.is_plain());

        // Nothing ends with a field that only the inner snippet has.
        let last = |at| Snippet::new("f(g())", vec![stop(0, at..at)]).unwrap();
        assert!(last(4).within(None).is_none());
        let mut outer = Snippet::new("f()", vec![stop(1, 2..2), stop(0, 3..3)]).unwrap();
        typed(&mut outer, 2..2, "g()", "f(g())");
        let both = last(4).within(Some(outer)).unwrap();
        assert!(both.is_at(&[(4..4, false)]) && !both.is_at(&[(3..3, false)]));
    }

    fn transformed_stop(index: usize, range: Range<usize>) -> Tabstop {
        Tabstop {
            transform: Some(json!({"pattern":"(.*)"})),
            ..stop(index, range)
        }
    }

    #[test]
    fn leaving_a_group_rebases_unicode_mirrors_and_reentry_replaces_them_together() {
        let mut field = stop(1, 0..1);
        field.choices = vec!["x".into(), "ab".into()];
        let before = "x-x-x y!";
        let mut s = Snippet::new(
            before,
            vec![
                field,
                transformed_stop(1, 2..3),
                transformed_stop(1, 4..5),
                stop(2, 6..7),
                stop(0, 7..7),
            ],
        )
        .unwrap();
        let selections = s.selections();
        let request = s
            .transform_request(before, 5, selections.clone(), 42, false)
            .unwrap();
        assert_eq!(request["fields"].as_array().unwrap().len(), 2);
        assert_eq!(request["fields"][0]["text"], "x");
        assert_eq!(s.take_transform(42, 5, &selections), Some(false));
        let after = s
            .transformed(before, &["🧪".into(), "Code".into()])
            .unwrap();
        assert_eq!(after, "x-🧪-Code y!");
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(12..13, false)]);
        assert!(s.advance(true));
        assert_eq!(
            s.selections(),
            [(0..1, false), (2..6, false), (7..11, false)]
        );
        assert!(s.contains(&s.selections()));
        assert_eq!(s.current_text(&after), Some("x"));
        assert!(s.needs_replacement(&after, "x"));
        assert_eq!(s.choices().unwrap(), ["x", "ab"]);
        assert!(s.apply(&[
            edit(7..11, 9, "x-🧪-ab y!"),
            edit(2..6, 4, "x-ab-ab y!"),
            edit(0..1, 2, "ab-ab-ab y!"),
        ]));
        assert!(!s.needs_replacement("ab-ab-ab y!", "ab"));
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(9..10, false)]);
        assert!(s.advance(false));
        assert_eq!(s.selections(), [(10..10, false)]);
    }

    #[test]
    fn stale_transform_results_cannot_move_the_caret_or_overwrite_typed_text() {
        let mut s = Snippet::new(
            "a b",
            vec![stop(1, 0..1), transformed_stop(2, 2..3), stop(0, 3..3)],
        )
        .unwrap();
        assert!(
            s.transform_request("a b", 1, s.selections(), 1, false)
                .is_none()
        );
        assert!(s.advance(false));
        let selections = s.selections();
        let request = |s: &mut Snippet| {
            s.transform_request("a b", 1, selections.clone(), 4, true)
                .unwrap()
        };
        request(&mut s);
        assert_eq!(s.take_transform(4, 2, &selections), None);
        request(&mut s);
        assert_eq!(s.take_transform(4, 1, &[(3..3, false)]), None);
        request(&mut s);
        assert_eq!(s.take_transform(3, 1, &selections), None);
        assert_eq!(s.take_transform(4, 1, &selections), Some(true));
        assert_eq!(s.take_transform(4, 1, &selections), None);
        for values in [
            vec![],
            vec!["a".into(), "b".into()],
            vec!["bad\0".into()],
            vec!["bad\r".into()],
        ] {
            assert!(s.transformed("a b", &values).is_none());
            assert_eq!(s.selections(), selections);
        }
        assert_eq!(
            s.transformed("a b", &[String::new()]).as_deref(),
            Some("a ")
        );
        assert!(s.advance(true));
        assert_eq!(s.selections(), [(0..1, false)]);
    }

    #[test]
    fn incompatible_edits_cancel_without_partially_rebasing_stops() {
        let mut s =
            Snippet::new("a + a", vec![stop(1, 0..1), stop(1, 4..5), stop(0, 5..5)]).unwrap();
        let initial = s.selections();
        for invalid in [
            edit(0..1, 4, "x + a"),                       // stale buffer length
            edit(4..9, 4, "a + "),                        // behind the end
            edit(Range { start: 3, end: 2 }, 3, "a + a"), // backwards
        ] {
            assert!(!s.apply(&[invalid]));
            assert_eq!(s.selections(), initial);
        }
    }
}
