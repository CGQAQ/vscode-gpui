//! Unchanged lines that are left out until somebody wants to see them.
use super::{Model, Regions, model::Side, options::Hide};
use std::{ops::Range, sync::Arc};

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Region {
    pub old: usize,
    pub new: usize,
    pub len: usize,
    /// Lines that are shown again at the start and at the end.
    pub top: usize,
    pub bottom: usize,
}

impl Region {
    /// The lines of the modified text that are out of sight.
    pub fn hidden(&self) -> Range<usize> {
        self.new + self.top..self.new + self.len - self.bottom
    }

    fn start(&self, side: Side) -> usize {
        match side {
            Side::Old => self.old,
            Side::New => self.new,
        }
    }

    fn hidden_on(&self, side: Side) -> Range<usize> {
        let start = self.start(side);
        start + self.top..start + self.len - self.bottom
    }

    pub fn show_above(&mut self, count: usize) {
        self.top += count.min(self.hidden().len());
    }

    pub fn show_below(&mut self, count: usize) {
        self.bottom += count.min(self.hidden().len());
    }

    pub fn show(&mut self) {
        self.top = self.len - self.bottom;
    }

    pub fn collapse(&mut self) {
        (self.top, self.bottom) = (0, 0);
    }

    /// Show lines up to this one from the side that is closer.
    fn reveal(&mut self, line: usize) {
        let hidden = self.hidden();
        if !hidden.contains(&line) {
            return;
        }
        let (above, below) = (line + 1 - hidden.start, hidden.end - line);
        if above < below {
            self.show_above(above);
        } else {
            self.show_below(below);
        }
    }

    /// Hide only the lines that were hidden before. What is in sight between
    /// them makes two regions of this one.
    fn cut(mut self, before: &[Self], side: Side) -> Vec<Self> {
        let (start, end) = (self.start(side), self.start(side) + self.len);
        let mut parts: Vec<Range<usize>> = Vec::new();
        for lines in before.iter().map(|region| region.hidden_on(side)) {
            let part = lines.start.max(start)..lines.end.min(end);
            match parts.last_mut() {
                _ if part.start >= part.end => {}
                Some(last) if last.end == part.start => last.end = part.end,
                _ => parts.push(part),
            }
        }
        let Some(count) = parts.len().checked_sub(1) else {
            self.show();
            return vec![self];
        };
        let mut from = start;
        let regions = parts.into_iter().enumerate().map(|(i, part)| {
            let to = if i == count { end } else { part.end };
            let region = Self {
                old: self.old + from - start,
                new: self.new + from - start,
                len: to - from,
                top: part.start - from,
                bottom: to - part.end,
            };
            from = to;
            region
        });
        regions.collect()
    }
}

impl Regions {
    /// The text that is the same in this comparison as in the last one.
    fn known(&self, model: &Model) -> Option<Side> {
        let (last, _) = self.of.as_ref()?;
        if self.list.is_empty() && last.changes.is_empty() {
            return None;
        }
        Side::BOTH.into_iter().find(|side| {
            let (a, b) = match side {
                Side::Old => (&last.old, &model.old),
                Side::New => (&last.new, &model.new),
            };
            Arc::ptr_eq(a, b) || a.text == b.text
        })
    }

    pub fn sync(&mut self, model: &Arc<Model>, hide: Hide) {
        let same = |(of, last): &(Arc<Model>, Hide)| Arc::ptr_eq(of, model) && *last == hide;
        if self.of.as_ref().is_some_and(same) {
            join(&mut self.list);
            return;
        }
        let mut next = find(model, hide);
        // Lines that are in sight stay there, whatever happens around them.
        if let Some(side) = self.known(model) {
            let regions = next.into_iter();
            next = (regions.flat_map(|region| region.cut(&self.list, side))).collect();
        }
        // A file without changes stays as it is.
        let lines = [&model.old, &model.new].map(|text| text.len());
        if matches!(&next[..], [region] if lines == [region.len; 2]) {
            next.clear();
        }
        *self = Self {
            list: next,
            of: Some((model.clone(), hide)),
        };
    }
}

/// Two regions with nothing in sight between them are one.
fn join(regions: &mut Vec<Region>) {
    regions.dedup_by(|next, last| {
        let touches = |side| last.hidden_on(side).end == next.hidden_on(side).start;
        let is_one = Side::BOTH.into_iter().all(touches);
        if is_one {
            last.len += next.len;
            last.bottom = next.bottom;
        }
        is_one
    });
}

/// All regions of a comparison, with their lines hidden.
fn find(model: &Model, hide: Hide) -> Vec<Region> {
    let end = (model.old.len(), model.new.len());
    let changes = model.changes.iter().map(|change| change.ranges());
    let mut from = (0, 0);
    let mut regions = Vec::new();
    for (old, new) in changes.chain([(end.0..end.0, end.1..end.1)]) {
        let (at, len) = (from, new.start - from.1);
        from = (old.end, new.end);
        let first = at == (0, 0);
        let last = (at.0 + len, at.1 + len) == end;
        let context = |edge: bool| if edge { 0 } else { hide.context };
        let (above, below) = (context(first), context(last));
        if len < above + below + hide.minimum || len == above + below {
            continue;
        }
        regions.push(Region {
            old: at.0 + above,
            new: at.1 + above,
            len: len - above - below,
            top: 0,
            bottom: 0,
        });
    }
    regions
}

/// Show these lines of the modified text. Says whether some were hidden.
pub(super) fn reveal(regions: &mut [Region], lines: [usize; 2]) -> bool {
    let mut changed = false;
    for line in lines {
        let count = regions.partition_point(|region| region.new <= line);
        if let Some(region) = regions[..count].last_mut()
            && region.hidden().contains(&line)
        {
            region.reveal(line);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIDE: Hide = Hide {
        context: 3,
        minimum: 3,
        reveal: 20,
    };

    fn model(count: usize, changed: &[usize]) -> Model {
        let text = |edited: &str| {
            (0..count)
                .map(|i| match changed.contains(&i) {
                    true => format!("{edited} {i}\n"),
                    false => format!("line {i}\n"),
                })
                .collect::<String>()
        };
        Model::new(text("before"), text("after"))
    }

    fn hidden(regions: &[Region]) -> Vec<Range<usize>> {
        regions.iter().map(Region::hidden).collect()
    }

    #[test]
    fn lines_far_from_changes_are_hidden() {
        let model = model(100, &[20, 50]);
        let regions = find(&model, HIDE);
        assert_eq!(hidden(&regions), [0..17, 24..47, 54..100]);
        assert_eq!(regions[1].old, 24);
        // Nine lines between two changes are the fewest that hide some.
        for (gap, count) in [(8, 0), (9, 1)] {
            let model = super::tests::model(12 + gap, &[5, 6 + gap]);
            let regions = find(&model, HIDE);
            assert_eq!(
                regions
                    .iter()
                    .filter(|r| r.new > 5 && r.new < 6 + gap)
                    .count(),
                count
            );
        }
        let mut regions = Regions::default();
        regions.sync(&Arc::new(super::tests::model(50, &[])), HIDE);
        assert!(regions.list.is_empty());
    }

    #[test]
    fn controls_show_some_or_all_lines_and_keep_them_open() {
        let model = Arc::new(model(100, &[20, 50]));
        let mut all = Regions::default();
        all.sync(&model, HIDE);
        let regions = &mut all.list;
        regions[1].show_above(20);
        assert_eq!(regions[1].hidden(), 44..47);
        regions[1].show_below(20);
        assert!(regions[1].hidden().is_empty());
        regions[1].collapse();
        assert_eq!(regions[1].hidden(), 24..47);
        assert!(reveal(regions, [30, 45]));
        assert_eq!(regions[1].hidden(), 31..45);
        assert!(!reveal(regions, [30, 45]));
        regions[2].show();
        // The same lines stay open when there is one more change.
        let (old, new) = (&model.old.text, &model.new.text);
        let next = Model::new(old.clone(), new.replace("line 70", "after 70"));
        all.sync(&Arc::new(next), HIDE);
        assert_eq!(hidden(&all.list), [0..17, 31..45, 67..67, 100..100]);
    }

    /// The original has 100 lines.
    fn edited(edit: impl Fn(&mut Vec<String>)) -> Arc<Model> {
        let lines = Vec::from_iter((0..100).map(|i| format!("line {i}\n")));
        let mut new = lines.clone();
        new[50] = "changed\n".into();
        edit(&mut new);
        Arc::new(Model::new(lines.concat(), new.concat()))
    }

    #[test]
    fn lines_in_sight_stay_there_while_somebody_types() {
        let mut regions = Regions::default();
        regions.sync(&edited(|_| ()), HIDE);
        assert_eq!(hidden(&regions.list), [0..47, 54..100]);
        reveal(&mut regions.list, [46, 46]);
        // More lines above move everything that is hidden below them.
        regions.sync(&edited(|new| new.insert(46, "x\n".into())), HIDE);
        assert_eq!(hidden(&regions.list), [0..43, 55..101]);
        // Without them the lines between the changes are still in sight.
        regions.sync(&edited(|_| ()), HIDE);
        assert_eq!(hidden(&regions.list), [0..43, 54..100]);
        // A change in hidden lines makes two regions of one, and they stay
        // two when it is gone.
        regions.sync(&edited(|new| new[80] = "x\n".into()), HIDE);
        assert_eq!(hidden(&regions.list), [0..43, 54..77, 84..100]);
        regions.sync(&edited(|_| ()), HIDE);
        assert_eq!(hidden(&regions.list), [0..43, 54..77, 84..100]);
        assert_eq!(regions.list[2].old, 77);
        // Hidden again, they are one.
        regions.list.iter_mut().for_each(Region::collapse);
        let model = edited(|_| ());
        regions.of = Some((model.clone(), HIDE));
        regions.sync(&model, HIDE);
        assert_eq!(hidden(&regions.list), [0..47, 54..100]);
        // The last change is gone, and what was hidden stays so.
        regions.sync(&edited(|new| new[50] = "line 50\n".into()), HIDE);
        assert_eq!(hidden(&regions.list), [0..47, 54..100]);
    }

    #[test]
    fn a_file_with_its_first_change_hides_the_rest() {
        let mut regions = Regions::default();
        regions.sync(&edited(|new| new[50] = "line 50\n".into()), HIDE);
        assert!(regions.list.is_empty());
        regions.sync(&edited(|_| ()), HIDE);
        assert_eq!(hidden(&regions.list), [0..47, 54..100]);
    }
}
