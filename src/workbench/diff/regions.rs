//! Unchanged lines that are left out until somebody wants to see them.
use super::{Model, options::Hide};
use std::ops::Range;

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

    fn opened(&self, line: usize) -> bool {
        (self.new..self.new + self.len).contains(&line) && !self.hidden().contains(&line)
    }
}

/// `before` are the regions so far. Lines that somebody opened stay open.
pub(super) fn find(model: &Model, hide: Hide, before: &[Region]) -> Vec<Region> {
    let end = (model.old.len(), model.new.len());
    let changes = model.changes.iter().map(|change| change.ranges());
    let mut from = (0, 0);
    let mut regions = Vec::new();
    for (old, new) in changes.chain([(end.0..end.0, end.1..end.1)]) {
        let (at, len) = (from, new.start - from.1);
        from = (old.end, new.end);
        let first = at == (0, 0);
        let last = (at.0 + len, at.1 + len) == end;
        // A file without changes stays as it is.
        if first && last {
            continue;
        }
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
    if before.iter().any(|region| region.top + region.bottom > 0) {
        let opened = |line: usize| {
            let count = before.partition_point(|region| region.new <= line);
            count > 0 && before[count - 1].opened(line)
        };
        for region in &mut regions {
            let lines = region.new..region.new + region.len;
            region.top = lines.clone().take_while(|&line| opened(line)).count();
            region.bottom = (lines.start + region.top..lines.end)
                .rev()
                .take_while(|&line| opened(line))
                .count();
        }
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
        let regions = find(&model, HIDE, &[]);
        assert_eq!(hidden(&regions), [0..17, 24..47, 54..100]);
        assert_eq!(regions[1].old, 24);
        // Nine lines between two changes are the fewest that hide some.
        for (gap, count) in [(8, 0), (9, 1)] {
            let model = super::tests::model(12 + gap, &[5, 6 + gap]);
            let regions = find(&model, HIDE, &[]);
            assert_eq!(
                regions
                    .iter()
                    .filter(|r| r.new > 5 && r.new < 6 + gap)
                    .count(),
                count
            );
        }
        assert!(find(&super::tests::model(50, &[]), HIDE, &[]).is_empty());
    }

    #[test]
    fn controls_show_some_or_all_lines_and_keep_them_open() {
        let model = model(100, &[20, 50]);
        let mut regions = find(&model, HIDE, &[]);
        regions[1].show_above(20);
        assert_eq!(regions[1].hidden(), 44..47);
        regions[1].show_below(20);
        assert!(regions[1].hidden().is_empty());
        regions[1].collapse();
        assert_eq!(regions[1].hidden(), 24..47);
        assert!(reveal(&mut regions, [30, 45]));
        assert_eq!(regions[1].hidden(), 31..45);
        assert!(!reveal(&mut regions, [30, 45]));
        regions[2].show();
        // The same lines stay open when there is one more change.
        let next = super::tests::model(100, &[20, 50, 70]);
        let regions = find(&next, HIDE, &regions);
        assert_eq!(hidden(&regions), [0..17, 31..45, 67..67, 100..100]);
    }
}
