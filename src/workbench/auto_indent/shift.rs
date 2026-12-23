//! Tab, Shift+Tab and the commands that indent lines, by the rules of the
//! shift command in VS Code.
use super::*;
use document::Tracked;
use gpui_kit::component::input::{EditorMode, InputModeKind};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Shift {
    /// Adds space at a cursor, and indents selected lines.
    Tab,
    Indent,
    Outdent,
}

/// How to shift the lines of a text.
pub(super) struct Shifting<'a> {
    pub model: &'a Model<'a>,
    pub strategy: Strategy,
    /// Go to the next tab stop, and not by a whole step.
    pub stops: bool,
}

type Edits = Vec<(Range<usize>, String)>;

impl Shifting<'_> {
    /// How many spaces in front of a line belong to what the line above
    /// continues, like the space in front of a star.
    fn extra(&self, row: usize, before: usize) -> usize {
        let model = self.model;
        let indent = leading(model.line(row));
        if row == 0 || model.style.is_aligned(indent) {
            return 0;
        }
        let Some((append, remove)) = model.continued(self.strategy, row - 1) else {
            return 0;
        };
        let added = append.bytes().take_while(|b| *b == b' ').count();
        let most = model.style.step().max(before);
        (before + added).min(most).saturating_sub(remove)
    }

    fn lines(&self, rows: Range<usize>, back: bool) -> Edits {
        let model = self.model;
        let (is_single, mut extra) = (rows.len() == 1, 0);
        let edit = |row: usize| {
            let line = model.line(row);
            let (indent, start) = (leading(line), model.span(row).start);
            let before = std::mem::take(&mut extra);
            if back && indent.is_empty() || !back && !is_single && line.is_empty() {
                return None;
            }
            if !self.stops {
                let step = model.style.step().min(indent.len());
                let end = indent[..step].find('\t').map_or(step, |tab| tab + 1);
                return Some(match back {
                    true => (start..start + end, String::new()),
                    false => (start..start, model.style.stops(1)),
                });
            }
            extra = self.extra(row, before);
            let spaces = indent.bytes().rev().take(extra);
            let spaces = spaces.take_while(|b| *b == b' ').count();
            let indent = &indent[..indent.len() - spaces];
            if back && indent.is_empty() {
                return None;
            }
            let next = match back {
                true => model.style.unshift(indent),
                false => model.style.shift(indent),
            };
            Some((start..start + indent.len(), next))
        };
        rows.filter_map(edit).collect()
    }

    /// What Tab does at a cursor or to a part of a line.
    fn tab(&self, range: &Range<usize>) -> (Range<usize>, String) {
        let model = self.model;
        let row = model.row(range.start);
        let blank = range.is_empty().then(|| model.blank(self.strategy, row));
        blank.flatten().map_or_else(
            || {
                let before = &model.line(row)[..range.start - model.span(row).start];
                (range.clone(), model.style.to_stop(before))
            },
            |indent| (model.span(row), indent),
        )
    }

    pub(super) fn change(&self, ranges: &Ranges, shift: Shift) -> Change {
        /// Where a selection goes.
        enum Place {
            /// Behind the edit that starts here.
            Behind(usize),
            /// Its start keeps its column if this is true.
            Follows(bool),
        }
        let model = self.model;
        let back = shift == Shift::Outdent;
        let (mut edits, mut seen) = (Edits::new(), HashSet::new());
        let mut places = Vec::new();
        for (range, _) in ranges {
            let row = model.row(range.start);
            let line = model.span(row);
            let is_part = row == model.row(range.end) && *range != line;
            if shift == Shift::Tab && (range.is_empty() || is_part) {
                let edit = self.tab(range);
                places.push(Place::Behind(edit.0.start));
                edits.push(edit);
                continue;
            }
            let lines = self.lines(lines_of(model, range), back);
            let is_blank = leading(model.line(row)).len() == line.len();
            let goes_behind = range.is_empty()
                && is_blank
                && (self.stops || !back && line.is_empty())
                && !lines.is_empty();
            places.push(match lines.first() {
                Some((first, _)) if !goes_behind => {
                    let stays = first.start == line.start && range.start <= first.end;
                    Place::Follows(stays && !range.is_empty() && !(back && !self.stops))
                }
                _ if goes_behind => Place::Behind(line.start),
                _ => Place::Follows(false),
            });
            edits.extend(lines);
        }
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        edits.retain(|(range, _)| seen.insert(range.clone()));
        let mut end = 0;
        edits.retain(|(range, _)| {
            let fits = range.start >= end;
            end = end.max(range.end);
            fits
        });
        let tracked = Tracked::new(
            edits
                .iter()
                .map(|(range, text)| (range.clone(), text.len())),
        );
        let follow = |(range, reversed): &(Range<usize>, bool), place: &Place| {
            if let Place::Behind(start) = place
                && let Some(edit) = tracked.iter().find(|edit| edit.old.start == *start)
            {
                return (edit.new.end..edit.new.end, false);
            }
            let line = model.span(model.row(range.start));
            if range.is_empty() {
                let at = tracked.place(range.start, range.start == line.end);
                return (at..at, false);
            }
            let mut start = tracked.place(range.start, false);
            if matches!(place, Place::Follows(true)) {
                let column = range.start - line.start;
                start = start.min(tracked.place(line.start, true) + column);
            }
            (start..tracked.place(range.end, true).max(start), *reversed)
        };
        let ranges = ranges.iter().zip(&places);
        let ranges = ranges.map(|(range, place)| follow(range, place)).collect();
        Change { edits, ranges }
    }
}

impl Workbench {
    /// Tab in the text. False leaves it to grey text that waits for it.
    pub(in crate::workbench) fn tab(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        !EditorMode::has_inline_completion(editor.read(cx)) && self.shift(editor, Shift::Tab, w, cx)
    }

    pub(in crate::workbench) fn outdent(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.shift(editor, Shift::Outdent, w, cx)
    }

    pub(in crate::workbench) fn indent_lines(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.shift(editor, Shift::Indent, w, cx)
    }

    /// Indent or outdent. False if this editor cannot do it now.
    pub(in crate::workbench) fn shift(
        &mut self,
        editor: &Entity<EditorState>,
        shift: Shift,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return false;
        }
        let Some(target) = self.typing_target(editor) else {
            return false;
        };
        let path = target.path.as_deref();
        let stops = self
            .settings
            .at(path, "editor.useTabStops", &target.language)
            != false;
        let (text, ranges) = (state.value(), state.selections());
        let change = self.with_model(&target, &text, |model, strategy, _| {
            let shifting = Shifting {
                model,
                strategy,
                stops,
            };
            shifting.change(&ranges, shift)
        });
        if change.edits.is_empty() {
            return true;
        }
        if shift == Shift::Tab {
            self.indent(editor, change, w, cx);
        } else {
            apply(editor, change, w, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests;
