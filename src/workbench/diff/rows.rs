//! Which source line, control or webview is in a row of the list. All rows are
//! equally high, so a wrapped line and a webview take several of them.
use super::{Layout, Model, Source, lenses::LensLines, line, model::Side, reviews::Review};
use crate::workbench::fonts::Letters;
use gpui::Pixels;
use std::{collections::BTreeMap, mem::discriminant, ops::Range, rc::Rc, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    /// A row of the comparison, and which part of its wrapped text.
    Line {
        row: usize,
        part: usize,
    },
    /// The control in place of hidden lines, by the index of their region.
    Hidden(usize),
    /// The labels over moved blocks of the original and the modified text.
    Moved([Option<usize>; 2]),
    /// Code lenses above a line of the original or the modified text.
    Lenses([Option<usize>; 2]),
    Inset,
    /// The empty line after the last line break. Only a text that can be
    /// edited has it, and rows below it.
    Tail(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Inset(u64),
    /// Room below a line, for an editor or for discussions.
    Space,
    Moved([Option<usize>; 2]),
    Lenses([Option<usize>; 2]),
    Hidden(usize),
    Wrapped,
}

/// Rows of the comparison that do not take exactly one row of the list.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Gap {
    kind: Kind,
    row: usize,
    rows: usize,
    at: usize,
    height: usize,
}

/// What besides the comparison itself decides the rows.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Extra {
    pub wrap: Option<(Letters, [Pixels; 2])>,
    /// The columns between the stops of tabs, if lines are wrapped.
    pub tab: usize,
    /// Regions with their hidden lines of the modified text.
    pub hidden: Vec<(usize, Range<usize>)>,
    /// Webviews with the line above them and their height, in their order.
    pub insets: Vec<(u64, usize, usize)>,
    pub lenses: LensLines,
    /// Empty rows above everything.
    pub top: usize,
    /// The side with an editor, if there is one.
    pub typed: Side,
    /// Lines of that text with rows below them in its editor.
    pub spaces: Vec<(usize, usize)>,
    /// Discussions below lines of texts without an editor, in their order.
    pub reviews: Vec<Review>,
    /// Rows of the empty line at the end.
    pub tail: usize,
    /// How many rows the lines of that text take in its editor.
    pub heights: Option<Rc<[usize]>>,
}

pub(super) struct Rows {
    model: Arc<Model>,
    layout: Layout,
    extra: Extra,
    gaps: Vec<Gap>,
}

impl Rows {
    pub fn plain(model: Arc<Model>, layout: Layout) -> Self {
        Self::new(model, layout, Extra::default(), |_| 1)
    }

    /// `parts` says how many rows a wrapped line takes.
    pub fn new(
        model: Arc<Model>,
        layout: Layout,
        extra: Extra,
        mut parts: impl FnMut(usize) -> usize,
    ) -> Self {
        let gap = |kind, row, rows, height| Gap {
            kind,
            row,
            rows,
            at: 0,
            height,
        };
        let hidden = extra
            .hidden
            .iter()
            .filter_map(|(region, lines)| {
                let row = model.modified_row(lines.start, layout)?;
                // The control lies on the first line in an editor.
                let heights = extra.heights.as_ref().filter(|_| lines.start == 0);
                let height = heights.and_then(|rows| rows.first().copied()).unwrap_or(1);
                (!lines.is_empty()).then(|| gap(Kind::Hidden(*region), row, lines.len(), height))
            })
            .collect::<Vec<_>>();
        let covers = |row: usize| {
            let count = hidden.partition_point(|gap| gap.row <= row);
            count > 0 && row < hidden[count - 1].row + hidden[count - 1].rows
        };
        let mut gaps = Vec::new();
        if extra.top > 0 {
            gaps.push(gap(Kind::Space, 0, 0, extra.top));
        }
        for &(handle, line, height) in &extra.insets {
            if let Some(row) = model.modified_row(line, layout)
                && !covers(row)
            {
                gaps.push(gap(Kind::Inset(handle), row + 1, 0, height));
            }
        }
        // What is below the same line on both sides is side by side.
        let mut below = BTreeMap::<usize, [usize; 3]>::new();
        for &(line, height) in &extra.spaces {
            if let Some(row) = model.side_row(extra.typed, line, layout) {
                below.entry(row).or_default()[2] += height;
            }
        }
        for review in &extra.reviews {
            if let Some(row) = review.row(&model, layout) {
                below.entry(row).or_default()[review.side.index()] += review.rows;
            }
        }
        for (row, heights) in below.into_iter().filter(|(row, _)| !covers(*row)) {
            let height = heights.into_iter().max().unwrap_or(0);
            gaps.push(gap(Kind::Space, row + 1, 0, height));
        }
        if layout == Layout::Split {
            let mut labels = BTreeMap::<_, [Option<usize>; 2]>::new();
            for (i, block) in model.moves.iter().enumerate() {
                let old = model.original_row(block.old.start, layout);
                let new = model.modified_row(block.new.start, layout);
                for (row, side) in [(old, Side::Old), (new, Side::New)] {
                    if let Some(row) = row {
                        labels.entry(row).or_default()[side.index()] = Some(i);
                    }
                }
            }
            gaps.extend((labels.into_iter()).map(|(row, i)| gap(Kind::Moved(i), row, 0, 1)));
        }
        gaps.extend(
            lens_rows(&model, layout, &extra.lenses)
                .into_iter()
                .filter(|(row, _)| !covers(*row))
                .map(|(row, lines)| gap(Kind::Lenses(lines), row, 0, 1)),
        );
        if extra.wrap.is_some() {
            for row in (0..model.rows(layout)).filter(|&row| !covers(row)) {
                let height = parts(row);
                if height > 1 {
                    gaps.push(gap(Kind::Wrapped, row, 1, height));
                }
            }
        }
        gaps.extend(hidden);
        // Webviews belong to the line before them, labels to the one after.
        gaps.sort_by_key(|gap| {
            let order = match gap.kind {
                Kind::Space => 0,
                Kind::Inset(_) => 1,
                Kind::Moved(_) => 2,
                Kind::Lenses(_) => 3,
                _ => 4,
            };
            (gap.row, order)
        });
        let (mut row, mut at) = (0, 0);
        for gap in &mut gaps {
            gap.at = at + gap.row - row;
            row = gap.row + gap.rows;
            at = gap.at + gap.height;
        }
        Self {
            model,
            layout,
            extra,
            gaps,
        }
    }

    /// Whether there are more empty rows for the widget of Find than here.
    pub fn grows(&self, next: &Self) -> bool {
        next.extra.top > self.extra.top
    }

    /// Whether nothing changed since these rows were made.
    pub fn current(&self, model: &Arc<Model>, layout: Layout, extra: &Extra) -> bool {
        Arc::ptr_eq(&self.model, model) && self.layout == layout && self.extra == *extra
    }

    pub fn len(&self) -> usize {
        self.end() + self.extra.tail
    }

    /// The row after the last line of the comparison.
    pub fn end(&self) -> usize {
        self.display(self.model.rows(self.layout))
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// How many lines the text with an editor has.
    pub fn lines(&self) -> usize {
        self.text().len()
    }

    fn text(&self) -> &Source {
        self.model.side(self.extra.typed)
    }

    fn before(&self, index: usize) -> Option<&Gap> {
        let count = self.gaps.partition_point(|gap| gap.at <= index);
        self.gaps[..count].last()
    }

    pub fn item(&self, index: usize) -> Item {
        if let Some(row) = index
            .checked_sub(self.end())
            .filter(|_| self.extra.tail > 0)
        {
            return Item::Tail(row);
        }
        let Some(gap) = self.before(index) else {
            return Item::Line {
                row: index,
                part: 0,
            };
        };
        let offset = index - gap.at;
        if offset >= gap.height {
            let row = gap.row + gap.rows + offset - gap.height;
            return Item::Line { row, part: 0 };
        }
        match gap.kind {
            Kind::Inset(_) | Kind::Space => Item::Inset,
            Kind::Moved(blocks) => Item::Moved(blocks),
            Kind::Lenses(lines) => Item::Lenses(lines),
            Kind::Hidden(region) => Item::Hidden(region),
            Kind::Wrapped => Item::Line {
                row: gap.row,
                part: offset,
            },
        }
    }

    /// The first list row of a line, or of the control that hides it.
    pub fn display(&self, row: usize) -> usize {
        let count = self.gaps.partition_point(|gap| gap.row <= row);
        self.gaps[..count].last().map_or(row, |gap| {
            if row < gap.row + gap.rows {
                gap.at
            } else {
                gap.at + gap.height + row - gap.row - gap.rows
            }
        })
    }

    /// The list row after all parts of a line.
    pub fn below(&self, row: usize) -> usize {
        let start = self.display(row);
        match self.before(start) {
            Some(gap) if gap.at == start => start + gap.height,
            _ => start + 1,
        }
    }

    /// The rows of the comparison in a part of the list. Hidden lines at
    /// either end are not in it, and rows of webviews are none.
    pub fn source(&self, list: Range<usize>) -> Range<usize> {
        let edge = |index: usize, start: bool| match self.item(index) {
            Item::Line { row, .. } => row + usize::from(!start),
            Item::Tail(_) => self.model.rows(self.layout),
            item => {
                let gap = self.before(index).unwrap();
                let whole = start && matches!(item, Item::Hidden(_));
                gap.row + if whole { gap.rows } else { 0 }
            }
        };
        let start = edge(list.start, true);
        let end = list.end.checked_sub(1).map_or(0, |last| edge(last, false));
        start..end.max(start)
    }

    /// Where the same line or webview is after something changed.
    pub fn anchor(&self, next: &Self, index: usize) -> usize {
        let last = next.len().saturating_sub(1);
        let row = match self.item(index) {
            Item::Line { row, part } => {
                let row = self.model.carry(row, self.layout, &next.model, next.layout);
                let start = next.display(row);
                let height = next.below(row) - start;
                return (start + part.min(height - 1)).min(last);
            }
            Item::Tail(row) => return (next.end() + row).min(last),
            _ => {
                let gap = self.before(index).unwrap();
                let row = self
                    .model
                    .carry(gap.row, self.layout, &next.model, next.layout);
                // Something above a line stays there. A webview has a number.
                let same = |other: &&Gap| match gap.kind {
                    Kind::Inset(_) => other.kind == gap.kind,
                    kind => discriminant(&other.kind) == discriminant(&kind) && other.row == row,
                };
                if let Some(target) = next.gaps.iter().find(same) {
                    return target.at + (index - gap.at).min(target.height - 1);
                }
                row
            }
        };
        next.display(row).min(last)
    }

    /// The list row there of a row of this comparison.
    pub fn target(&self, next: &Self, row: usize, layout: Layout) -> usize {
        next.display(self.model.carry(row, layout, &next.model, next.layout))
    }

    /// The empty rows that an editor needs above each line of its text to have
    /// it in the same row, and those at its end. A line that is not in
    /// the list has none, and neither have the rows that the editor has for
    /// itself below a line.
    pub fn above(&self) -> (Vec<(usize, usize)>, usize) {
        let mut spaces = Vec::new();
        let mut used = 0;
        let height = |line: usize| {
            let own = self.extra.heights.as_ref().and_then(|rows| rows.get(line));
            own.copied().unwrap_or(1)
        };
        let own = |line: usize| {
            let spaces = &self.extra.spaces;
            let at = spaces.binary_search_by_key(&line, |space| space.0);
            at.map_or(0, |at| spaces[at].1)
        };
        let mut hidden = self.hidden().peekable();
        for line in 0..self.lines() {
            while hidden.next_if(|lines| lines.end <= line).is_some() {}
            let is_hidden = hidden.peek().is_some_and(|lines| lines.contains(&line));
            // The first line is always there, below the control.
            if is_hidden && line > 0 {
                continue;
            }
            let row = self.model.side_row(self.extra.typed, line, self.layout);
            let Some(row) = row else {
                break;
            };
            let at = self.display(row);
            if at > used {
                spaces.push((line, at - used));
            }
            used = at.max(used) + height(line);
            if !is_hidden {
                used += own(line);
            }
        }
        (spaces, self.end().saturating_sub(used))
    }

    /// The hidden lines of the text with an editor.
    fn hidden(&self) -> impl Iterator<Item = Range<usize>> {
        let lines = self.extra.hidden.iter().map(|(_, lines)| lines);
        lines.filter(|lines| !lines.is_empty()).filter_map(|lines| {
            if self.extra.typed == Side::New {
                return Some(lines.clone());
            }
            // They are the same lines on both sides.
            let row = self.model.modified_row(lines.start, self.layout)?;
            let start = self.model.row(row, self.layout).old?;
            Some(start..start + lines.len())
        })
    }

    /// The lines of this text that are not in the list, with the empty one at
    /// the end.
    pub fn folded(&self) -> Vec<Range<usize>> {
        let mut folded = Vec::from_iter(self.hidden());
        let text = self.text();
        if self.extra.tail == 0
            && text.ends_line()
            && let Some(last) = folded.last_mut().filter(|last| last.end == text.len())
        {
            last.end += 1;
        }
        folded
    }

    /// The first line of this text that no control hides.
    pub fn first(&self) -> usize {
        let first = self.hidden().next().filter(|lines| lines.start == 0);
        first.map_or(0, |lines| lines.end)
    }

    /// The controls in place of hidden lines, by the index of their region.
    pub fn controls(&self) -> impl Iterator<Item = (usize, Range<usize>)> {
        self.gaps.iter().filter_map(|gap| match gap.kind {
            Kind::Hidden(region) => Some((region, gap.at..gap.at + gap.height)),
            _ => None,
        })
    }

    /// The discussions that are not among hidden lines, and their rows.
    pub fn reviews(&self) -> Vec<(Review, Range<usize>)> {
        let mut used = BTreeMap::<(usize, usize), usize>::new();
        let reviews = self.extra.reviews.iter().filter_map(|review| {
            let row = review.row(&self.model, self.layout)?;
            let is_line = matches!(self.item(self.display(row)), Item::Line { row: shown, .. } if shown == row);
            let used = used.entry((row, review.side.index())).or_default();
            let start = self.below(row) + *used;
            *used += review.rows;
            is_line.then_some((*review, start..start + review.rows))
        });
        reviews.collect()
    }

    /// The line of a side in a row of the comparison.
    pub fn line_in(&self, side: Side, row: usize) -> Option<usize> {
        line::sides(self.layout, &self.model.row(row, self.layout))[side.index()]
    }

    pub fn insets(&self) -> impl Iterator<Item = (u64, Range<usize>)> {
        self.gaps.iter().filter_map(|gap| match gap.kind {
            Kind::Inset(handle) => Some((handle, gap.at..gap.at + gap.height)),
            _ => None,
        })
    }
}

/// Lines beside each other have their code lenses in the same row.
fn lens_rows(
    model: &Model,
    layout: Layout,
    [old, new]: &LensLines,
) -> BTreeMap<usize, [Option<usize>; 2]> {
    let mut rows = BTreeMap::<_, [Option<usize>; 2]>::new();
    let old = old.as_deref().filter(|_| layout == Layout::Split);
    for &line in old.unwrap_or_default() {
        if let Some(row) = model.original_row(line, layout) {
            rows.entry(row).or_default()[0] = Some(line);
        }
    }
    for &line in new.as_deref().unwrap_or_default() {
        if let Some(row) = model.modified_row(line, layout) {
            rows.entry(row).or_default()[1] = Some(line);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUTS: [Layout; 2] = [Layout::Split, Layout::Unified];

    fn model() -> Arc<Model> {
        Arc::new(Model::new(
            "a\nx\ny\nz\nb\nc\nd\ne\nf\n".into(),
            "a\nu\nb\nc\nd\ne\nf\nv\n".into(),
        ))
    }

    fn line(row: usize) -> Item {
        Item::Line { row, part: 0 }
    }

    fn mono() -> Letters {
        Letters {
            font: gpui::font("mono"),
            size: gpui::px(13.),
        }
    }

    #[test]
    fn stacked_and_tall_webviews_keep_lines_ranges_and_the_place_after_a_resize() {
        let model = model();
        let make = |layout, insets: &[(u64, usize, usize)]| {
            let extra = Extra {
                insets: insets.into(),
                ..Default::default()
            };
            Rows::new(model.clone(), layout, extra, |_| 1)
        };
        let insets = [(1, 1, 2), (2, 1, 3), (9, 3, 4096)];
        for layout in LAYOUTS {
            let rows = make(layout, &insets);
            let count = model.rows(layout);
            assert_eq!(rows.len(), count + 4101);
            let first = model.modified_row(1, layout).unwrap() + 1;
            let shown = rows.insets().collect::<Vec<_>>();
            assert_eq!(shown[0], (1, first..first + 2));
            assert_eq!(shown[1], (2, first + 2..first + 5));
            for index in first..first + 5 {
                assert_eq!(rows.item(index), Item::Inset);
                assert!(rows.source(index..index + 1).is_empty());
            }
            assert_eq!(rows.source(first - 1..first + 6), first - 1..first + 1);
            for row in 0..count {
                assert_eq!(rows.item(rows.display(row)), line(row));
            }
            assert_eq!(rows.source(0..rows.len()), 0..count);
        }
        let (from, to) = (make(Layout::Split, &insets), make(Layout::Unified, &insets));
        let at = |rows: &Rows| rows.insets().nth(2).unwrap().1.start;
        assert_eq!(from.anchor(&to, at(&from) + 32), at(&to) + 32);
        // A webview that is gone leaves the line after it.
        let none = make(Layout::Split, &[]);
        let row = model.modified_row(3, Layout::Split).unwrap() + 1;
        assert_eq!(from.anchor(&none, at(&from) + 32), row);
    }

    #[test]
    fn an_editor_has_its_lines_in_the_same_rows() {
        let model = model();
        for layout in LAYOUTS {
            for (wrap, heights) in [
                (None, [1; 8]),
                (Some((mono(), [gpui::px(80.); 2])), [1, 3, 1, 1, 2, 1, 1, 1]),
            ] {
                let extra = Extra {
                    wrap,
                    insets: vec![(1, 0, 2)],
                    tail: 2,
                    heights: Some(Rc::from(heights)),
                    ..Default::default()
                };
                let rows = Rows::new(model.clone(), layout, extra, |row| {
                    // The first line of the original is longer.
                    let new = model.row(row, layout).new.map_or(1, |line| heights[line]);
                    if row == 0 { 4 } else { new }
                });
                let mut at = 0;
                let (spaces, rest) = rows.above();
                let above = |line| {
                    let own = spaces.iter().find(|(own, _)| *own == line);
                    own.map_or(0, |(_, rows)| *rows)
                };
                assert_eq!(heights.len(), model.new.len());
                for (line, height) in heights.into_iter().enumerate() {
                    at += above(line);
                    let row = model.modified_row(line, layout).unwrap();
                    assert_eq!(at, rows.display(row), "{layout:?} {line}");
                    at += height;
                }
                at += rest;
                assert_eq!(at + 2, rows.len());
                assert_eq!(rows.item(at - 1), line_part(&rows, at - 1));
                assert_eq!(
                    (rows.item(at), rows.item(at + 1)),
                    (Item::Tail(0), Item::Tail(1))
                );
                assert_eq!(
                    rows.source(at..at + 2),
                    model.rows(layout)..model.rows(layout)
                );
                assert_eq!(rows.source(0..at + 2), 0..model.rows(layout));
                let plain = Rows::plain(model.clone(), layout);
                assert_eq!(rows.anchor(&plain, at), plain.len() - 1);
                assert_eq!(rows.anchor(&rows, at + 1), at + 1);
            }
        }
    }

    fn line_part(rows: &Rows, index: usize) -> Item {
        let item = rows.item(index);
        assert!(matches!(item, Item::Line { .. }), "{item:?}");
        item
    }

    #[test]
    fn hidden_lines_take_one_row_with_the_webviews_in_them() {
        let model = model();
        for layout in LAYOUTS {
            let start = model.modified_row(3, layout).unwrap();
            let extra = Extra {
                hidden: vec![(7, 3..6)],
                insets: vec![(2, 2, 2), (1, 4, 10)],
                ..Default::default()
            };
            let rows = Rows::new(model.clone(), layout, extra, |_| 1);
            assert_eq!(
                rows.insets().map(|(handle, _)| handle).collect::<Vec<_>>(),
                [2]
            );
            assert_eq!(rows.len(), model.rows(layout) - 3 + 1 + 2);
            let control = rows.display(start);
            assert_eq!(rows.item(control), Item::Hidden(7));
            assert_eq!(rows.display(start + 2), control);
            assert_eq!(rows.item(control + 1), line(start + 3));
            assert_eq!(rows.source(control..control + 2), start + 3..start + 4);
            assert!(rows.source(control..control + 1).is_empty());
            assert_eq!(rows.source(control - 3..control + 1), start - 1..start);
            // Lines in the region stay at its control, and come back to their place.
            let plain = Rows::plain(model.clone(), layout);
            assert_eq!(plain.anchor(&rows, start + 1), control);
            assert_eq!(rows.anchor(&plain, control), start);
            assert_eq!(rows.anchor(&plain, control + 1), start + 3);
        }
    }

    #[test]
    fn an_editor_folds_the_hidden_lines() {
        let model = Arc::new(Model::new(
            "a\nb\nc\nx\nd\ne\nf\n".into(),
            "a\nb\nc\ny\nd\ne\nf\n".into(),
        ));
        let wrap = Some((mono(), [gpui::px(80.); 2]));
        for layout in LAYOUTS {
            for (wrap, first) in [(None, 1), (wrap.clone(), 3)] {
                let extra = Extra {
                    heights: Some(Rc::from([first, 1, 1, 1, 1, 1, 1])),
                    wrap,
                    hidden: vec![(0, 0..2), (4, 4..4), (5, 5..7)],
                    // The rows of a hidden line are not there.
                    spaces: vec![(2, 1), (5, 2)],
                    ..Default::default()
                };
                let rows = Rows::new(model.clone(), layout, extra, |_| 1);
                assert_eq!(rows.first(), 2);
                // The empty line at the end goes with the others.
                assert_eq!(rows.folded(), [0..2, 5..8]);
                let after = model.rows(layout) - 4 + first + 1;
                let controls = Vec::from_iter(rows.controls());
                assert_eq!(controls, [(0, 0..first), (5, after..after + 1)]);
                assert_eq!(rows.len(), after + 1);
                // The first line is below the control and takes as many rows.
                let (spaces, rest) = rows.above();
                let removed = usize::from(layout == Layout::Unified);
                assert_eq!(spaces, Vec::from_iter((removed > 0).then_some((3, 1))));
                assert_eq!(rest, 1);
                assert_eq!(rows.display(model.modified_row(2, layout).unwrap()), first);
            }
        }
        let extra = Extra {
            hidden: vec![(0, 5..7)],
            tail: 1,
            ..Default::default()
        };
        let rows = Rows::new(model, Layout::Split, extra, |_| 1);
        assert_eq!(rows.first(), 0);
        assert_eq!(rows.folded().iter().collect::<Vec<_>>(), [&(5..7)]);
    }

    #[test]
    fn an_editor_can_have_the_original() {
        let model = Arc::new(Model::new(
            "a\nb\nx\ny\nc\nd\ne\nf\n".into(),
            "new\na\nb\nc\nd\ne\nf\ng\n".into(),
        ));
        let extra = Extra {
            typed: Side::Old,
            heights: Some(Rc::from([1, 2, 1, 1, 1, 1, 1, 1])),
            wrap: Some((mono(), [gpui::px(80.); 2])),
            // Lines of the modified text, which are d and e.
            hidden: vec![(0, 4..6)],
            spaces: vec![(7, 1)],
            tail: 1,
            ..Default::default()
        };
        let rows = Rows::new(model.clone(), Layout::Split, extra, |row| match row {
            2 => 2,
            _ => 1,
        });
        assert_eq!((rows.lines(), rows.first()), (8, 0));
        assert_eq!(rows.folded().iter().collect::<Vec<_>>(), [&(5..7)]);
        // One is new above a, the control is in place of d and e, and g is new.
        let (spaces, rest) = rows.above();
        assert_eq!(spaces, [(0, 1), (7, 1)]);
        assert_eq!(rest, 1);
        let place = |line| rows.display(model.original_row(line, Layout::Split).unwrap());
        assert_eq!([0, 1, 2, 4, 7].map(place), [1, 2, 4, 6, 8]);
    }

    #[test]
    fn code_lenses_have_a_row_above_their_line() {
        let model = model();
        let extra = Extra {
            // Below a webview, beside each other, in a hidden region.
            lenses: [Some([0, 5].into()), Some([2, 3, 7].into())],
            insets: vec![(1, 1, 2)],
            hidden: vec![(0, 4..6)],
            ..Default::default()
        };
        let rows = Rows::new(model.clone(), Layout::Split, extra.clone(), |_| 1);
        assert_eq!(rows.item(0), Item::Lenses([Some(0), None]));
        assert_eq!(rows.item(1), line(0));
        // Three lines instead of one, and the webview after the first of them.
        assert_eq!([rows.item(3), rows.item(4)], [Item::Inset; 2]);
        assert_eq!(rows.item(7), Item::Lenses([None, Some(2)]));
        assert_eq!(rows.item(8), line(4));
        assert_eq!(rows.item(9), Item::Lenses([Some(5), Some(3)]));
        assert_eq!(rows.item(10), line(5));
        assert_eq!(rows.item(11), Item::Hidden(0));
        assert_eq!(rows.display(5), 10);
        assert!(rows.source(9..10).is_empty());
        assert_eq!(rows.source(8..11), 4..6);
        // The line stays where it is when its code lenses come.
        let plain = Rows::plain(model.clone(), Layout::Split);
        assert_eq!(plain.anchor(&rows, 5), 10);
        assert_eq!(rows.anchor(&plain, 9), 5);
        // A lens at the top stays there while something else changes.
        let other = Extra {
            insets: vec![(1, 1, 6)],
            ..extra.clone()
        };
        let other = Rows::new(model.clone(), Layout::Split, other, |_| 1);
        assert_eq!((rows.anchor(&other, 0), rows.anchor(&other, 9)), (0, 13));

        let rows = Rows::new(model, Layout::Unified, extra, |_| 1);
        let all = (0..rows.len()).map(|index| rows.item(index));
        let lenses: Vec<_> = all.filter(|item| matches!(item, Item::Lenses(_))).collect();
        let new = |line| Item::Lenses([None, Some(line)]);
        assert_eq!(lenses, [new(2), new(3), new(7)]);
    }

    #[test]
    fn wrapped_lines_take_a_row_for_each_part() {
        let model = model();
        let wrap = Some((mono(), [gpui::px(80.); 2]));
        for layout in LAYOUTS {
            let extra = Extra {
                wrap: wrap.clone(),
                insets: vec![(1, 0, 2)],
                ..Default::default()
            };
            let rows = Rows::new(model.clone(), layout, extra, |row| match row {
                0 => 3,
                1 => 2,
                _ => 1,
            });
            assert_eq!(rows.len(), model.rows(layout) + 2 + 1 + 2);
            assert_eq!(rows.item(2), Item::Line { row: 0, part: 2 });
            assert_eq!(rows.item(3), Item::Inset);
            assert_eq!(rows.item(5), line(1));
            assert_eq!(rows.item(6), Item::Line { row: 1, part: 1 });
            assert_eq!(rows.item(7), line(2));
            assert_eq!(rows.source(1..2), 0..1);
            assert_eq!(rows.source(6..8), 1..3);
            let plain = Rows::plain(model.clone(), layout);
            assert_eq!(rows.anchor(&plain, 2), 0);
            assert_eq!(rows.anchor(&plain, 6), 1);
            assert_eq!(plain.anchor(&rows, 2), 7);
        }
    }
}
