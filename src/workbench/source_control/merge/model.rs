//! What a merge knows: every place that one side or both have changed, what
//! the result has taken there, and which places still need a look. The rules
//! are those of VS Code's `mergeEditor/browser/model`.
use super::align;
use crate::workbench::diff::{self, Hunk, Mark, Spot};
use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

/// The side on the left and the one on the right.
pub(in crate::workbench) const SIDES: [usize; 2] = [0, 1];

/// A text by lines, which do not include their ends.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Text {
    raw: String,
    starts: Vec<usize>,
}

impl Text {
    pub fn new(raw: String) -> Self {
        let ends = raw.match_indices('\n').map(|(at, _)| at + 1);
        let starts = std::iter::once(0).chain(ends).collect();
        Self { raw, starts }
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn line(&self, line: usize) -> &str {
        let end = match self.starts.get(line + 1) {
            Some(next) => next - 1,
            None => self.raw.len(),
        };
        &self.raw[self.starts[line]..end]
    }

    pub fn lines(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        (range.start..range.end.min(self.len())).map(|line| self.line(line))
    }

    fn owned(&self, range: Range<usize>) -> Vec<String> {
        self.lines(range).map(Into::into).collect()
    }

    /// A place after the last line or after the end of a line is the end.
    pub fn offset(&self, at: Spot) -> usize {
        if at.line >= self.len() {
            return self.raw.len();
        }
        let line = self.line(at.line);
        let column = line.char_indices().nth(at.column);
        self.starts[at.line] + column.map_or(line.len(), |(byte, _)| byte)
    }

    fn between(&self, range: Range<Spot>) -> &str {
        let start = self.offset(range.start);
        &self.raw[start..self.offset(range.end).max(start)]
    }

    fn columns(&self, line: usize) -> usize {
        self.line(line).chars().count()
    }
}

fn touches(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// What the result has at one place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::workbench) enum State {
    Base,
    One(usize),
    Both {
        first: usize,
        /// Changes in different places of the lines are combined. Otherwise
        /// the lines of one side follow those of the other.
        smart: bool,
    },
    /// Something typed by hand.
    Other,
}

impl State {
    pub fn has(self, side: usize) -> bool {
        match self {
            Self::One(one) => one == side,
            Self::Both { .. } => true,
            Self::Base | Self::Other => false,
        }
    }

    pub fn with(self, side: usize, on: bool, smart: bool) -> Self {
        match (self, on) {
            (Self::Base | Self::Other, true) => Self::One(side),
            (Self::One(first), true) if first != side => Self::Both { first, smart },
            (Self::One(one), false) if one == side => Self::Base,
            (Self::Both { .. }, false) => Self::One(1 - side),
            _ => self,
        }
    }

    pub fn toggle(self, side: usize) -> Self {
        self.with(side, !self.has(side), true)
    }
}

/// Lines of the base that at least one side has changed.
#[derive(Clone, Debug)]
pub(in crate::workbench) struct Block {
    pub base: Range<usize>,
    pub sides: [Range<usize>; 2],
    pub changes: [Vec<Hunk>; 2],
    /// Both sides did the same.
    pub equal: bool,
    /// The combined lines with each side first, if that is possible.
    smart: [Option<Vec<String>>; 2],
}

impl Block {
    pub fn conflicting(&self) -> bool {
        SIDES.iter().all(|&side| self.changed(side))
    }

    pub fn changed(&self, side: usize) -> bool {
        !self.changes[side].is_empty()
    }

    pub fn can_combine(&self) -> bool {
        self.smart[0].is_some()
    }

    /// Whether it makes a difference which side comes first.
    pub fn ordered(&self) -> bool {
        matches!(&self.smart, [Some(a), Some(b)] if a != b)
    }

    fn combine(&self, base: &Text, inputs: &[Text; 2], first: usize) -> Option<Vec<String>> {
        let mut marks: Vec<(&Mark, usize)> = SIDES
            .into_iter()
            .flat_map(|side| {
                let marks = self.changes[side].iter().flat_map(|hunk| &hunk.marks);
                marks.map(move |mark| (mark, side))
            })
            .collect();
        marks.sort_by_key(|(mark, side)| (mark.old.start, mark.old.end, *side != first));
        let start = |line| Spot { line, column: 0 };
        let begin = self.base.start;
        let mut at = match begin.checked_sub(1) {
            Some(line) => Spot {
                line,
                column: base.columns(line),
            },
            None => start(0),
        };
        let mut text = String::new();
        for (mark, side) in marks {
            if at > mark.old.start {
                return None;
            }
            text.push_str(base.between(at..mark.old.start));
            if mark.old.start.line >= base.len() {
                text.push('\n');
            }
            text.push_str(inputs[side].between(mark.new.clone()));
            at = mark.old.end;
        }
        let followed = self.base.end < base.len();
        text.push_str(base.between(at..start(if followed { self.base.end } else { base.len() })));
        let mut lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
        // The ends of the lines around the block have to be left as they were.
        if begin > 0 && !lines.remove(0).is_empty() {
            return None;
        }
        if followed && lines.pop().is_none_or(|last| !last.is_empty()) {
            return None;
        }
        Some(lines)
    }
}

/// Changes of two texts from the same one that belong together.
pub(super) struct Group {
    pub base: Range<usize>,
    pub sides: [Range<usize>; 2],
    pub changes: [Vec<Hunk>; 2],
}

pub(super) fn align(diffs: [&[Hunk]; 2]) -> Vec<Group> {
    let mut all: Vec<_> = SIDES
        .into_iter()
        .flat_map(|side| diffs[side].iter().map(move |hunk| (hunk, side)))
        .collect();
    all.sort_by_key(|(hunk, _)| hunk.old.start);
    // How far the lines after the last change have moved on each side.
    let mut moved = [0isize; 2];
    let mut groups = Vec::new();
    let mut all = all.into_iter().peekable();
    while let Some((hunk, side)) = all.next() {
        let mut base = hunk.old.clone();
        let mut changes = [Vec::new(), Vec::new()];
        let mut next = Some((hunk, side));
        while let Some((hunk, side)) = next {
            base = base.start.min(hunk.old.start)..base.end.max(hunk.old.end);
            moved[side] = hunk.new.end as isize - hunk.old.end as isize;
            changes[side].push(hunk.clone());
            next = all.next_if(|(hunk, _)| touches(&base, &hunk.old));
        }
        let sides = SIDES.map(|side| {
            let list = &changes[side];
            let start = list.first().map_or(moved[side], |hunk| {
                hunk.new.start as isize - hunk.old.start as isize
            });
            let place = |line: usize, by: isize| line.saturating_add_signed(by);
            place(base.start, start)..place(base.end, moved[side])
        });
        groups.push(Group {
            base,
            sides,
            changes,
        });
    }
    groups
}

/// Which places are done. Undoing a step brings this back too.
pub(super) type Handled = Vec<[bool; 2]>;

#[derive(Clone)]
pub(in crate::workbench) struct Model {
    /// Which algorithm compares the texts.
    pub advanced: bool,
    pub base: Text,
    pub inputs: [Text; 2],
    pub diffs: [Vec<Hunk>; 2],
    pub blocks: Vec<Block>,
    pub result: Text,
    /// From the base to the result.
    pub found: Vec<Hunk>,
    pub states: Vec<State>,
    pub handled: Handled,
    /// By the text of the result.
    memory: HashMap<u64, Handled>,
    order: VecDeque<u64>,
}

fn key(text: &str) -> u64 {
    let mut state = DefaultHasher::new();
    text.hash(&mut state);
    state.finish()
}

const STEPS: usize = 1000;

impl Model {
    #[cfg(test)]
    pub fn new(base: String, inputs: [String; 2]) -> Self {
        Self::with(base, inputs, true)
    }

    /// The result starts as the base with every change that has no conflict.
    pub fn with(base: String, inputs: [String; 2], advanced: bool) -> Self {
        Self::between(Text::new(base), inputs.map(Text::new), advanced)
    }

    fn between(base: Text, inputs: [Text; 2], advanced: bool) -> Self {
        let diffs = [&inputs[0], &inputs[1]].map(|side| compare(&base, side, advanced));
        let blocks: Vec<_> = align([&diffs[0], &diffs[1]])
            .into_iter()
            .map(|group| {
                let same = |a: &Hunk, b: &Hunk| {
                    a.old == b.old
                        && inputs[0]
                            .lines(a.new.clone())
                            .eq(inputs[1].lines(b.new.clone()))
                };
                let [a, b] = &group.changes;
                let equal = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b));
                let mut block = Block {
                    base: group.base,
                    sides: group.sides,
                    changes: group.changes,
                    equal,
                    smart: [None, None],
                };
                if block.conflicting() {
                    block.smart = SIDES.map(|first| block.combine(&base, &inputs, first));
                }
                block
            })
            .collect();
        let count = blocks.len();
        let mut model = Self {
            advanced,
            result: base.clone(),
            base,
            inputs,
            diffs,
            blocks,
            found: Vec::new(),
            states: vec![State::Base; count],
            handled: vec![[false; 2]; count],
            memory: HashMap::new(),
            order: VecDeque::new(),
        };
        model.reset();
        model
    }

    /// Start with a text that is there already.
    pub fn open(&mut self, text: String) {
        self.result = Text::new(text);
        self.found = compare(&self.base, &self.result, self.advanced);
        self.states = self.read_states();
        let done = |state: &State| !matches!(state, State::Base | State::Other);
        self.handled = self.states.iter().map(|s| [done(s); 2]).collect();
        self.keep();
    }

    /// The same merge when the other algorithm finds the changes. A new place
    /// is done if all old ones there are.
    pub fn compared_with(&self, advanced: bool) -> Self {
        let mut next = Self::between(self.base.clone(), self.inputs.clone(), advanced);
        next.result = self.result.clone();
        next.found = compare(&next.base, &next.result, advanced);
        next.states = next.read_states();
        let near = |place: &Block| {
            let old = self.blocks.iter().enumerate();
            old.filter(|(_, block)| touches(&block.base, &place.base))
                .map(|(ix, _)| ix)
                .collect::<Vec<_>>()
        };
        let near: Vec<_> = next.blocks.iter().map(near).collect();
        let carry = |old: &Handled| -> Handled {
            let done =
                |places: &Vec<usize>| SIDES.map(|side| places.iter().all(|&ix| old[ix][side]));
            near.iter().map(done).collect()
        };
        next.handled = carry(&self.handled);
        next.memory = (self.memory.iter())
            .map(|(key, old)| (*key, carry(old)))
            .collect();
        next.order = self.order.clone();
        next
    }

    pub fn reset(&mut self) {
        self.result = self.base.clone();
        self.found.clear();
        let changes: Vec<_> = (self.blocks.iter().enumerate())
            .map(|(ix, block)| match [block.changed(0), block.changed(1)] {
                [false, _] => (ix, State::One(1)),
                [_, false] => (ix, State::One(0)),
                _ if block.equal => (ix, State::One(0)),
                _ => (ix, State::Base),
            })
            .collect();
        self.put(&changes);
        for (block, handled) in self.blocks.iter().zip(&mut self.handled) {
            *handled = [!block.conflicting() || block.equal; 2];
        }
        self.keep();
    }

    /// Remember what is done with the current text.
    fn keep(&mut self) {
        let key = key(self.result.raw());
        if self.memory.insert(key, self.handled.clone()).is_none() {
            self.order.push_back(key);
        }
        if self.order.len() > STEPS
            && let Some(old) = self.order.pop_front()
        {
            self.memory.remove(&old);
        }
    }

    /// The lines that a state stands for, and the state that is possible.
    fn content(&self, block: &Block, state: State) -> (Option<Vec<String>>, State) {
        let side = |side: usize| {
            let lines = self.inputs[side].owned(block.sides[side].clone());
            (Some(lines), State::One(side))
        };
        match state {
            State::One(one) if block.changed(one) => side(one),
            State::Both { .. } if !block.changed(0) => side(1),
            State::Both { .. } if !block.changed(1) => side(0),
            State::Both { first, smart: true } => match &block.smart[first] {
                Some(lines) => (Some(lines.clone()), state),
                None => side(1 - first),
            },
            State::Both { first, .. } => {
                let mut lines = side(first).0.unwrap_or_default();
                lines.extend(side(1 - first).0.unwrap_or_default());
                (Some(lines), state)
            }
            _ => (None, State::Base),
        }
    }

    /// Give several places another content. They are done with that.
    pub fn set(&mut self, changes: &[(usize, State)]) {
        self.put(changes);
        self.keep();
    }

    fn put(&mut self, changes: &[(usize, State)]) {
        let gone = |hunk: &Hunk| {
            let mut bases = changes.iter().map(|(ix, _)| &self.blocks[*ix].base);
            bases.any(|base| touches(base, &hunk.old))
        };
        let kept = self.found.iter().filter(|hunk| !gone(hunk));
        let mut edits: Vec<_> = kept
            .map(|hunk| (hunk.old.clone(), self.result.owned(hunk.new.clone())))
            .collect();
        let mut states = Vec::new();
        for &(ix, state) in changes {
            let (lines, state) = self.content(&self.blocks[ix], state);
            edits.extend(lines.map(|lines| (self.blocks[ix].base.clone(), lines)));
            states.push((ix, state));
        }
        edits.sort_by_key(|(old, _)| old.start);
        let mut lines = Vec::new();
        let mut found = Vec::new();
        let mut at = 0;
        for (old, new) in edits {
            lines.extend(self.base.owned(at..old.start));
            let start = lines.len();
            lines.extend(new);
            at = old.end;
            found.push(Hunk {
                old,
                new: start..lines.len(),
                marks: Vec::new(),
            });
        }
        lines.extend(self.base.owned(at..self.base.len()));
        self.result = Text::new(lines.join("\n"));
        self.found = found;
        for (ix, state) in states {
            self.states[ix] = state;
            self.handled[ix] = [true; 2];
        }
    }

    /// The result was changed by hand, or a step was undone or redone.
    /// Comparing it with the base again takes a moment; until then the
    /// changed lines are one more change.
    pub fn edited(&mut self, text: String, replayed: bool) {
        let next = Text::new(text);
        let (old, new) = changed_lines(&self.result, &next);
        if !replayed {
            let last = old.end.saturating_sub(1).max(old.start);
            let base = self.to_base(old.start).start..self.to_base(last).end.saturating_sub(1);
            let base = base.start..base.end.max(base.start);
            let mut near =
                (0..self.blocks.len()).filter(|&ix| touches(&self.blocks[ix].base, &base));
            if let (Some(ix), None) = (near.next(), near.next()) {
                self.handled[ix] = [true; 2];
            }
        }
        self.found = shifted(&self.found, old, new);
        self.result = next;
        self.trim();
        self.states = self.read_states();
        if replayed && let Some(handled) = self.memory.get(&key(self.result.raw())) {
            self.handled = handled.clone();
        }
        self.keep();
    }

    /// Leave out what is the same again.
    fn trim(&mut self) {
        let (base, result) = (&self.base, &self.result);
        self.found.retain_mut(|hunk| {
            let (old, new) = (&mut hunk.old, &mut hunk.new);
            let some = |old: &Range<usize>, new: &Range<usize>| !old.is_empty() && !new.is_empty();
            while some(old, new) && base.line(old.start) == result.line(new.start) {
                (old.start, new.start) = (old.start + 1, new.start + 1);
            }
            while some(old, new) && base.line(old.end - 1) == result.line(new.end - 1) {
                (old.end, new.end) = (old.end - 1, new.end - 1);
            }
            old.start < old.end || new.start < new.end
        });
    }

    /// Take a complete comparison of the base with the result.
    pub fn compared(&mut self, found: Vec<Hunk>) {
        self.found = found;
        self.states = self.read_states();
    }

    /// The line of the base for one of the result, or all those of its change.
    fn to_base(&self, line: usize) -> Range<usize> {
        let mut by = 0;
        for hunk in &self.found {
            if hunk.new.contains(&line) {
                return hunk.old.clone();
            }
            if hunk.new.start > line {
                break;
            }
            by = hunk.old.end as isize - hunk.new.end as isize;
        }
        let line = line.saturating_add_signed(by);
        line..line + 1
    }

    fn read_states(&self) -> Vec<State> {
        (0..self.blocks.len()).map(|ix| self.read(ix)).collect()
    }

    /// What the text of the result says about a place.
    fn read(&self, ix: usize) -> State {
        let block = &self.blocks[ix];
        let range = self.result_range(ix);
        let is = |lines: &mut dyn Iterator<Item = &str>| self.result.lines(range.clone()).eq(lines);
        if is(&mut self.base.lines(block.base.clone())) {
            return State::Base;
        }
        for side in SIDES {
            if block.changed(side) && is(&mut self.inputs[side].lines(block.sides[side].clone())) {
                return State::One(side);
            }
        }
        for smart in [true, false] {
            for first in SIDES {
                let wanted = State::Both { first, smart };
                let (lines, state) = self.content(block, wanted);
                if state == wanted
                    && lines.is_some_and(|lines| is(&mut lines.iter().map(String::as_str)))
                {
                    return state;
                }
            }
        }
        State::Other
    }

    /// The text of an editor.
    pub fn text(&self, editor: usize) -> &Text {
        match editor {
            align::RESULT => &self.result,
            align::BASE => &self.base,
            side => &self.inputs[side],
        }
    }

    /// Where a place is in the result.
    pub fn result_range(&self, ix: usize) -> Range<usize> {
        let base = &self.blocks[ix].base;
        let find = |line: usize| {
            let mut by = 0;
            for hunk in &self.found {
                if hunk.old.contains(&line) || hunk.old.end == line {
                    return Err(hunk.new.clone());
                }
                if hunk.old.end > line {
                    break;
                }
                by = hunk.new.end as isize - hunk.old.end as isize;
            }
            Ok(line.saturating_add_signed(by))
        };
        let start = find(base.start).unwrap_or_else(|hunk| hunk.start);
        start..find(base.end).unwrap_or_else(|hunk| hunk.end).max(start)
    }

    pub fn done(&self, ix: usize) -> bool {
        self.handled[ix] == [true; 2]
    }

    pub fn mark(&mut self, ix: usize, handled: [bool; 2]) {
        self.handled[ix] = handled;
        self.keep();
    }

    /// What was handled in an earlier session.
    pub fn recall(&mut self, handled: &Handled) {
        if handled.len() == self.handled.len() {
            self.handled.clone_from(handled);
            self.keep();
        }
    }

    /// How many places still need a decision.
    pub fn open_count(&self) -> usize {
        self.handled
            .iter()
            .filter(|done| **done != [true; 2])
            .count()
    }

    /// What "Accept All Combination" would change.
    pub fn combinations(&self) -> Vec<(usize, State)> {
        let blocks = self.blocks.iter().enumerate();
        blocks
            .filter(|(ix, block)| {
                let state = self.states[*ix];
                let fits = !block.conflicting() || block.can_combine();
                fits && state != State::Other && !state.has(0)
            })
            .map(|(ix, _)| {
                let state = self.states[ix].with(0, true, false).with(1, true, true);
                (ix, state)
            })
            .collect()
    }
}

pub(super) fn compare(old: &Text, new: &Text, advanced: bool) -> Vec<Hunk> {
    let old: Vec<_> = old.lines(0..old.len()).collect();
    let new: Vec<_> = new.lines(0..new.len()).collect();
    diff::hunks(&old, &new, advanced)
}

/// The lines between the first and the last difference.
fn changed_lines(old: &Text, new: &Text) -> (Range<usize>, Range<usize>) {
    let least = old.len().min(new.len());
    let start = (0..least)
        .take_while(|&i| old.line(i) == new.line(i))
        .count();
    let end = (0..least - start)
        .take_while(|&i| old.line(old.len() - 1 - i) == new.line(new.len() - 1 - i))
        .count();
    (start..old.len() - end, start..new.len() - end)
}

/// The changes after lines of the changed text were replaced.
fn shifted(found: &[Hunk], old: Range<usize>, new: Range<usize>) -> Vec<Hunk> {
    if old.is_empty() && new.is_empty() {
        return found.to_vec();
    }
    let by = new.len() as isize - old.len() as isize;
    let move_by = |line: usize| line.saturating_add_signed(by);
    let mut list = Vec::new();
    let mut before = 0;
    let mut hit: Option<(Range<usize>, Range<usize>)> = None;
    let mut after = Vec::new();
    for hunk in found {
        if hunk.new.end < old.start {
            before = hunk.old.end as isize - hunk.new.end as isize;
            list.push(hunk.clone());
        } else if hunk.new.start > old.end {
            after.push(Hunk {
                new: move_by(hunk.new.start)..move_by(hunk.new.end),
                ..hunk.clone()
            });
        } else {
            let first = hit.get_or_insert((hunk.old.clone(), hunk.new.clone()));
            *first = (first.0.start..hunk.old.end, first.1.start..hunk.new.end);
        }
    }
    let (base, from) = hit.unwrap_or_else(|| {
        let base = |line: usize| line.saturating_add_signed(before);
        (base(old.start)..base(old.end), old.clone())
    });
    let (start, end) = (from.start.min(old.start), from.end.max(old.end));
    list.push(Hunk {
        old: base.start - (from.start - start)..base.end + (end - from.end),
        new: start..move_by(end),
        marks: Vec::new(),
    });
    list.extend(after);
    list
}

#[cfg(test)]
mod cases;
#[cfg(test)]
mod tests;
