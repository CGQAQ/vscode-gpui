//! A snippet lives in one editor, after its insertion has been applied.
//! GPUI's multiple selections perform linked edits as one undo transaction.
//! This model only tracks the ranges and decides when to leave snippet mode.
use gpui_kit::component::input::{InputEdit, InputEditsEvent, Rope};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::Range};

const MAX_STOPS: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Absolute UTF-16 offsets in the entire LF-normalized post-insertion text.
#[derive(serde::Deserialize, Debug)]
pub(crate) struct Tabstop {
    index: usize,
    start: usize,
    end: usize,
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

pub(crate) struct Snippet {
    /// UTF-8 ranges in document order, including empty placeholders.
    ranges: Vec<Range<usize>>,
    /// Indices into ranges, grouped by tabstop number with $0 last.
    groups: Vec<Vec<usize>>,
    /// Only the first occurrence of a field carries the available options.
    choices: BTreeMap<usize, Vec<String>>,
    // Only transformed occurrences are replaced on leaving a group.
    transforms: BTreeMap<usize, Value>,
    pending: Option<PendingTransform>,
    current: usize,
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
        // Convert in one forward pass. A backwards endpoint indicates an
        // overlap, while overshooting a requested offset splits a surrogate.
        stops.sort_by_key(|s| (s.start, s.end, s.index == 0));
        let mut chars = text.chars();
        let (mut units, mut byte) = (0, 0);
        let mut offset = |target: usize| {
            while units < target {
                let ch = chars.next()?;
                units += ch.len_utf16();
                byte += ch.len_utf8();
            }
            (units == target).then_some(byte)
        };
        let mut ranges: Vec<Range<usize>> = Vec::with_capacity(stops.len());
        let mut by_index: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut choices = BTreeMap::new();
        let mut transforms = BTreeMap::new();
        for stop in stops {
            let range = offset(stop.start)?..offset(stop.end)?;
            let group = by_index.entry(stop.index).or_default();
            if let Some(&previous) = group.last() {
                let prev = &ranges[previous];
                // GPUI merges touching selections. All occurrences, including
                // transformed ones, must initially have identical defaults.
                if prev.end >= range.start || text[prev.clone()] != text[range.clone()] {
                    return None;
                }
            } else if stop.index != 0
                && (2..=128).contains(&stop.choices.len())
                && stop.choices[0] == text[range.clone()]
                && stop
                    .choices
                    .iter()
                    .all(|s| s.len() <= 1024 && !s.contains(['\n', '\r', '\0']))
            {
                choices.insert(ranges.len(), stop.choices);
            }
            if let Some(transform) = stop.transform {
                transforms.insert(ranges.len(), transform);
            }
            group.push(ranges.len());
            ranges.push(range);
        }
        let final_group = by_index.remove(&0)?;
        let mut groups = by_index.into_values().collect::<Vec<_>>();
        groups.push(final_group);
        Some(Self {
            ranges,
            groups,
            choices,
            transforms,
            pending: None,
            current: 0,
            len: text.len(),
            finishes: false,
        })
    }

    pub(crate) fn choices(&self) -> Option<&[String]> {
        self.choices
            .get(&self.groups[self.current][0])
            .map(Vec::as_slice)
    }

    pub(crate) fn current_text<'a>(&self, text: &'a str) -> Option<&'a str> {
        let group = &self.groups[self.current];
        let &first = group
            .iter()
            .find(|i| !self.transforms.contains_key(i))
            .unwrap_or(&group[0]);
        text.get(self.ranges[first].clone())
    }

    pub(crate) fn needs_replacement(&self, text: &str, value: &str) -> bool {
        self.groups[self.current]
            .iter()
            .any(|&i| text.get(self.ranges[i].clone()) != Some(value))
    }

    pub(crate) fn selections(&self) -> Vec<(Range<usize>, bool)> {
        self.groups[self.current]
            .iter()
            .map(|&i| (self.ranges[i].clone(), false))
            .collect()
    }

    pub(crate) fn is_first(&self) -> bool {
        self.current == 0
    }

    /// Apply these final selections before dropping the session.
    pub(crate) fn is_final(&self) -> bool {
        self.current + 1 == self.groups.len()
    }

    /// False at either boundary leaves the current group unchanged.
    pub(crate) fn advance(&mut self, backwards: bool) -> bool {
        self.pending = None;
        if backwards && self.current > 0 {
            self.current -= 1;
        } else if !backwards && !self.is_final() {
            self.current += 1;
        } else {
            return false;
        }
        true
    }

    /// A click that drops a mirror or moves one caret independently ends the
    /// session. GPUI returns the primary selection first, even if it is last
    /// in the document.
    pub(crate) fn contains(&self, selections: &[(Range<usize>, bool)]) -> bool {
        let group = &self.groups[self.current];
        if group.len() != selections.len() {
            return false;
        }
        let mut actual: Vec<_> = selections.iter().map(|(range, _)| range).collect();
        actual.sort_unstable_by_key(|r| r.start);
        // Shift+Tab can re-select a complete group whose transformed values
        // now have different lengths. Ordinary typing replaces them together.
        if group
            .iter()
            .zip(&actual)
            .all(|(&i, &range)| range == &self.ranges[i])
        {
            return true;
        }
        let mut relative = None;
        for (&i, selection) in group.iter().zip(actual) {
            let slot = &self.ranges[i];
            if selection.start < slot.start
                || selection.start > selection.end
                || selection.end > slot.end
            {
                return false;
            }
            let position = (selection.start - slot.start, selection.end - slot.start);
            if relative
                .replace(position)
                .is_some_and(|prev| prev != position)
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn transform_request(
        &mut self,
        text: &str,
        version: u64,
        selections: Vec<(Range<usize>, bool)>,
        session: u64,
        backwards: bool,
    ) -> Option<Value> {
        if self.transforms.is_empty()
            || self.is_final()
            || (backwards && self.current == 0)
            || text.len() != self.len
            || !self.contains(&selections)
        {
            return None;
        }
        let mut fields = Vec::new();
        for &i in &self.groups[self.current] {
            if let Some(transform) = self.transforms.get(&i) {
                fields
                    .push(json!({"transform":transform,"text":text.get(self.ranges[i].clone())?}));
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
    /// Results are ordered by occurrence, not by the editor's primary cursor.
    pub(crate) fn transformed(&mut self, before: &str, values: &[String]) -> Option<String> {
        if before.len() != self.len || values.is_empty() {
            return None;
        }
        let active = &self.groups[self.current];
        let mut values = values.iter();
        let mut ranges = self.ranges.clone();
        let mut result = String::with_capacity(self.len);
        let mut cursor = 0;
        for (i, slot) in ranges.iter_mut().enumerate() {
            let gap = before.get(cursor..slot.start)?;
            let text = if self.transforms.contains_key(&i) && active.binary_search(&i).is_ok() {
                let replacement = values.next()?;
                if replacement.contains(['\0', '\r']) {
                    return None;
                }
                replacement.as_str()
            } else {
                before.get(slot.clone())?
            };
            if result.len() + gap.len() + text.len() > MAX_BYTES {
                return None;
            }
            result.push_str(gap);
            cursor = slot.end;
            slot.start = result.len();
            result.push_str(text);
            slot.end = result.len();
        }
        let tail = before.get(cursor..)?;
        if values.next().is_some()
            || result.len() + tail.len() > MAX_BYTES
            || !self.separated(&ranges)
        {
            return None;
        }
        result.push_str(tail);
        self.ranges = ranges;
        self.len = result.len();
        Some(result)
    }

    fn separated(&self, ranges: &[Range<usize>]) -> bool {
        self.groups.iter().all(|group| {
            group
                .windows(2)
                .all(|pair| ranges[pair[0]].end < ranges[pair[1]].start)
        })
    }

    /// Feed each subsequent InputEditsEvent exactly once, before checking the
    /// resulting selections. False cancels tracking without altering the text.
    pub(crate) fn update(&mut self, edits: &InputEditsEvent) -> bool {
        self.pending = None;
        self.finishes = false;
        self.apply(edits.edits())
    }

    fn apply(&mut self, edits: &[(InputEdit, Rope)]) -> bool {
        if self.is_final() || edits.len() > MAX_STOPS * 4 {
            return false;
        }
        let Some((_, text)) = edits.last() else {
            return true;
        };
        let active = &self.groups[self.current];
        let mut ranges = self.ranges.clone();
        let mut len = self.len;
        // Each pair describes one replacement in the preceding snapshot's
        // coordinates. Multi-cursor edits normally arrive right to left.
        for (edit, after) in edits {
            let (start, old, new) = (edit.start_byte, edit.old_end_byte, edit.new_end_byte);
            if start > old
                || old > len
                || start > new
                || new > after.len()
                || after.len() > MAX_BYTES
                || len - old != after.len() - new
                || !after.is_char_boundary(start)
                || !after.is_char_boundary(new)
            {
                return false;
            }
            let Some(&i) = active
                .iter()
                .find(|&&i| ranges[i].start <= start && old <= ranges[i].end)
            else {
                return false;
            };
            // Only the edited placeholder grows at its edges. Shifting by
            // occurrence order handles adjacent stops, including $1$2$0.
            let shift = |pos: usize| new + (pos - old);
            ranges[i].end = shift(ranges[i].end);
            for slot in &mut ranges[i + 1..] {
                slot.start = shift(slot.start);
                slot.end = shift(slot.end);
            }
            len = after.len();
        }
        // Mirrors temporarily disagree within a batch. Compare only after the
        // final edit, and reject a vanished gap between any linked selections.
        if !self.separated(&ranges) {
            return false;
        }
        let Ok(first) = text.try_slice(ranges[active[0]].clone()) else {
            return false;
        };
        for &i in &active[1..] {
            if !text.try_slice(ranges[i].clone()).is_ok_and(|s| s == first) {
                return false;
            }
        }
        self.ranges = ranges;
        self.len = len;
        true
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
            choices: Vec::new(),
            transform: None,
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
        assert!(!s.contains(&[(4..4, false)]));
        assert!(!s.contains(&[(0..0, false), (11..11, false)]));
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
                    index: 0,
                    start: 2,
                    end: 1,
                    choices: Vec::new(),
                    transform: None,
                }]
            )
            .is_none()
        );
        assert!(Snippet::new("", (0..=MAX_STOPS).map(|i| stop(i, 0..0)).collect()).is_none());
        for stops in [
            vec![stop(1, 0..2), stop(2, 1..3), stop(0, 3..3)],
            vec![stop(1, 0..3), stop(0, 1..1)],
            vec![stop(1, 0..1), stop(1, 1..2), stop(0, 3..3)],
            vec![stop(1, 0..1), stop(1, 2..3), stop(0, 3..3)],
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
            edit(0..1, 1, "x + a"), // changed only one mirror
            edit(2..3, 3, "a - a"), // outside the active group
            edit(0..3, 1, "x a"),   // spans a boundary
            edit(0..1, 4, "x + a"), // stale buffer length
        ] {
            assert!(!s.apply(&[invalid]));
            assert_eq!(s.selections(), initial);
        }
        let mut s = Snippet::new(
            "axa",
            vec![stop(1, 1..2), stop(2, 0..1), stop(2, 2..3), stop(0, 3..3)],
        )
        .unwrap();
        assert!(!s.apply(&[edit(1..2, 1, "aa")])); // merged future mirrors
    }
}
