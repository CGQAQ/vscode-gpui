//! What each command folds and unfolds, as `foldingModel.ts` of Code - OSS
//! has it.
use crate::host::FoldArgs;
use gpui_kit::component::input::FoldRange;
use std::collections::{BTreeMap, BTreeSet};

/// The state that a line with a fold gets.
pub(super) type Changes = BTreeMap<usize, bool>;

pub(super) fn contains(range: &FoldRange, line: usize) -> bool {
    range.start_line <= line && line < range.end_line
}

fn is_inside(inner: &FoldRange, outer: &FoldRange) -> bool {
    outer.start_line <= inner.start_line && inner.end_line <= outer.end_line
}

/// The folds of a text and which of them are closed.
pub(super) struct Folds<'a> {
    all: &'a [FoldRange],
    closed: BTreeSet<usize>,
    parents: Vec<Option<usize>>,
}

impl<'a> Folds<'a> {
    pub fn new(all: &'a [FoldRange], closed: BTreeSet<usize>) -> Self {
        let mut open = Vec::<usize>::new();
        let mut parents = Vec::with_capacity(all.len());
        for (ix, fold) in all.iter().enumerate() {
            while open.pop_if(|last| !is_inside(fold, &all[*last])).is_some() {}
            parents.push(open.last().copied());
            open.push(ix);
        }
        Self {
            all,
            closed,
            parents,
        }
    }

    fn is_closed(&self, ix: usize) -> bool {
        self.closed.contains(&self.all[ix].start_line)
    }

    /// The folds around a line, from the inside out.
    fn around(&self, line: usize) -> impl Iterator<Item = usize> {
        let last = self.all.partition_point(|fold| fold.start_line <= line);
        let up = |ix: &usize| self.parents[*ix];
        std::iter::successors(last.checked_sub(1), up)
            .filter(move |ix| contains(&self.all[*ix], line))
    }

    /// The folds in another one, or all, each with its level from 1 on.
    fn inside(&self, outer: Option<usize>) -> impl Iterator<Item = (usize, usize)> {
        let first = outer.map_or(0, |ix| ix + 1);
        let mut levels = vec![0; self.all.len()];
        (first..self.all.len())
            .take_while(move |ix| outer.is_none_or(|out| is_inside(&self.all[*ix], &self.all[out])))
            .map(move |ix| {
                let up = self.parents[ix].filter(|up| *up >= first);
                levels[ix] = up.map_or(1, |up| levels[up] + 1);
                (ix, levels[ix])
            })
    }

    /// Folds at some lines, and so many levels in them.
    fn down(&self, closes: bool, levels: f64, lines: &[usize]) -> Vec<usize> {
        let mut found = vec![];
        for ix in lines.iter().filter_map(|line| self.around(*line).next()) {
            let inner = self.inside(Some(ix));
            let inner = inner.filter(|(_, level)| (*level as f64) < levels);
            found.push(ix);
            found.extend(inner.map(|(ix, _)| ix));
        }
        found.retain(|ix| self.is_closed(*ix) != closes);
        found
    }

    fn up(&self, closes: bool, levels: f64, lines: &[usize]) -> Vec<usize> {
        let around = lines.iter().flat_map(|line| self.around(*line).zip(1..));
        let near = around.filter(|(_, level)| f64::from(*level) <= levels);
        near.map(|(ix, _)| ix)
            .filter(|ix| self.is_closed(*ix) != closes)
            .collect()
    }

    /// A click on the arrow of a line. `others` turns the folds beside it: not
    /// this one, and none in it or around it.
    pub fn pressed(&self, line: usize, others: bool) -> Changes {
        let own = (self.all.iter()).position(|fold| fold.start_line == line);
        let Some(own) = own else {
            return Changes::new();
        };
        let was_closed = self.is_closed(own);
        let turned: Vec<_> = if others {
            let one = &self.all[own];
            let is_beside = |ix: &usize| {
                let other = &self.all[*ix];
                !is_inside(other, one) && !is_inside(one, other)
            };
            let beside: Vec<_> = (0..self.all.len()).filter(is_beside).collect();
            let closed = beside.iter().copied().filter(|ix| self.is_closed(*ix));
            let closed: Vec<_> = closed.collect();
            if closed.is_empty() { beside } else { closed }
        } else {
            let inner = self.inside(Some(own)).map(|(ix, _)| ix);
            let mut same: Vec<_> = inner
                .filter(|ix| self.is_closed(*ix) == was_closed)
                .collect();
            // The parts inside close first, and the one around them later.
            if was_closed || same.is_empty() {
                same.push(own);
            }
            same
        };
        let turn = |ix: usize| (self.all[ix].start_line, !self.is_closed(ix));
        turned.into_iter().map(turn).collect()
    }

    /// `kinds` has what the provider says about its folds, by their lines.
    pub fn changes(
        &self,
        id: &str,
        args: &FoldArgs,
        lines: &[usize],
        kinds: &BTreeMap<usize, String>,
    ) -> Changes {
        let closes = !id.starts_with("editor.unfold");
        let differs = |ix: &usize| self.is_closed(*ix) != closes;
        let all = 0..self.all.len();
        let of_kind = |kind: &str| {
            let has_kind = |ix: &usize| {
                let own = kinds.get(&self.all[*ix].start_line);
                own.is_some_and(|own| own == kind)
            };
            all.clone().filter(has_kind).collect::<Vec<_>>()
        };
        let toggled: Vec<usize> = match id {
            "editor.fold" if args.levels.is_none() && args.direction.is_none() => {
                // The innermost one that is still open.
                let first = |line: &usize| self.around(*line).find(differs);
                lines.iter().filter_map(first).collect()
            }
            "editor.fold" | "editor.unfold" => {
                let levels = args.levels.filter(|n| *n != 0.).unwrap_or(1.);
                match args.direction.as_deref() {
                    Some("up") => self.up(closes, levels, lines),
                    _ => self.down(closes, levels, lines),
                }
            }
            "editor.foldRecursively" | "editor.unfoldRecursively" => {
                self.down(closes, f64::INFINITY, lines)
            }
            "editor.toggleFold" | "editor.toggleFoldRecursively" => {
                let levels = match id.ends_with("Recursively") {
                    true => f64::INFINITY,
                    false => 1.,
                };
                let at = lines.iter().filter_map(|line| self.around(*line).next());
                at.flat_map(|ix| {
                    let line = self.all[ix].start_line;
                    self.down(!self.is_closed(ix), levels, &[line])
                })
                .collect()
            }
            "editor.foldAll" | "editor.unfoldAll" => all.filter(differs).collect(),
            "editor.foldAllExcept" | "editor.unfoldAllExcept" => {
                let kept = lines.iter().filter_map(|line| self.around(*line).next());
                let kept: Vec<_> = kept.map(|ix| &self.all[ix]).collect();
                let is_free = |ix: &usize| {
                    let fold = &self.all[*ix];
                    !(kept.iter()).any(|kept| is_inside(kept, fold) || is_inside(fold, kept))
                };
                all.filter(differs).filter(is_free).collect()
            }
            "editor.foldAllBlockComments" => {
                of_kind("comment").into_iter().filter(differs).collect()
            }
            "editor.foldAllMarkerRegions" | "editor.unfoldAllMarkerRegions" => {
                of_kind("region").into_iter().filter(differs).collect()
            }
            "editor.toggleImportFold" => of_kind("imports"),
            _ => {
                let level = id.strip_prefix("editor.foldLevel");
                let level = level.and_then(|level| level.parse::<usize>().ok());
                let is_free =
                    |ix: &usize| !(lines.iter()).any(|line| contains(&self.all[*ix], *line));
                self.inside(None)
                    .filter(|(_, own)| Some(*own) == level)
                    .map(|(ix, _)| ix)
                    .filter(|ix| differs(ix) && is_free(ix))
                    .collect()
            }
        };
        let toggle = |ix: usize| (self.all[ix].start_line, !self.is_closed(ix));
        toggled.into_iter().map(toggle).collect()
    }
}
