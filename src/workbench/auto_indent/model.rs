//! Indentation decisions as pure functions of a text, following Code OSS's
//! autoIndent.ts, enterAction.ts and moveLinesCommand.ts. Rows count from zero.
use super::{
    Strategy,
    rules::{Kind, Rules},
};
use crate::{
    document::indentation::{Indent, leading},
    workbench::cursor_motion::columns,
};
use std::{borrow::Cow, ops::Range};

/// Columns and conversions of whitespace at the start of a line.
#[derive(Clone, Copy)]
pub(super) struct Style {
    tab: usize,
    step: usize,
    spaces: bool,
}

impl From<Indent> for Style {
    fn from(indent: Indent) -> Self {
        Self {
            tab: indent.tab_size.max(1),
            step: indent.step().max(1),
            spaces: indent.insert_spaces,
        }
    }
}

impl Style {
    fn columns(self, indent: &str, tab: usize) -> usize {
        indent.chars().fold(0, |column, c| match c {
            '\t' => (column / tab + 1) * tab,
            _ => column + 1,
        })
    }

    fn unit(self) -> usize {
        if self.spaces { self.step } else { self.tab }
    }

    pub(super) fn stops(self, count: usize) -> String {
        if self.spaces {
            " ".repeat(self.step * count)
        } else {
            "\t".repeat(count)
        }
    }

    pub(super) fn step(self) -> usize {
        self.step
    }

    pub(super) fn is_aligned(self, indent: &str) -> bool {
        self.columns(indent, self.tab).is_multiple_of(self.step)
    }

    /// The space from the end of a text to the next tab stop.
    pub(super) fn to_stop(self, before: &str) -> String {
        if self.spaces {
            let column = columns::visible(before, self.tab);
            " ".repeat(self.step - column % self.step)
        } else {
            self.stops(1)
        }
    }

    pub(super) fn shift(self, indent: &str) -> String {
        self.stops(self.columns(indent, self.tab) / self.unit() + 1)
    }

    pub(super) fn unshift(self, indent: &str) -> String {
        self.stops(self.columns(indent, self.tab).saturating_sub(1) / self.unit())
    }

    fn fill(self, columns: usize, tab: usize) -> String {
        if self.spaces {
            " ".repeat(columns)
        } else {
            "\t".repeat(columns / tab) + &" ".repeat(columns % tab)
        }
    }

    /// Rewrite the whitespace at the start of a text in this style.
    pub(super) fn normalize(self, text: &str) -> String {
        let indent = leading(text);
        self.fill(self.columns(indent, self.step), self.step) + &text[indent.len()..]
    }

    fn space_count(self, indent: &str) -> usize {
        indent
            .chars()
            .map(|c| if c == '\t' { self.tab } else { 1 })
            .sum()
    }
}

/// What the text around an offset is, so that brackets in it do not count.
pub(super) trait Syntax {
    fn literal(&self, span: Range<usize>) -> bool;
    /// Whether a string from an earlier line continues at the start of this one.
    fn continues(&self, line_start: usize) -> bool;
}

pub(super) struct Model<'a> {
    text: &'a str,
    starts: Vec<usize>,
    rules: &'a Rules,
    pub style: Style,
    syntax: &'a dyn Syntax,
}

struct Inherited {
    indent: String,
    more: bool,
    row: Option<usize>,
}

impl Inherited {
    fn new(indent: &str, more: bool, row: usize) -> Self {
        Self {
            indent: leading(indent).to_owned(),
            more,
            row: Some(row),
        }
    }

    fn none() -> Self {
        Self {
            indent: String::new(),
            more: false,
            row: None,
        }
    }
}

/// Enter's replacement, with the caret at an offset in the new text.
#[derive(Debug, PartialEq)]
pub(super) struct Break {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

/// The lines above a row, where the last one may end early.
struct Above<'a> {
    model: &'a Model<'a>,
    last: Option<(usize, &'a str)>,
}

impl Above<'_> {
    fn content(&self, row: usize) -> &str {
        match self.last {
            Some((last, text)) if last == row => text,
            _ => self.model.line(row),
        }
    }

    fn processed(&self, row: usize) -> Cow<'_, str> {
        match self.last {
            Some((last, text)) if last == row => text.into(),
            _ => self.model.processed(row),
        }
    }

    // The nearest earlier line that says something about indentation.
    fn preceding(&self, row: usize) -> Option<usize> {
        (0..row).rev().find(|&row| {
            !self.content(row).trim().is_empty() && !self.model.rules.ignores(&self.processed(row))
        })
    }

    // The first of the lines that each indent only the line after them.
    fn chain(&self, row: usize) -> usize {
        (0..row)
            .rev()
            .find(|&row| !self.model.rules.indents_next(&self.processed(row)))
            .map_or(0, |row| row + 1)
    }

    fn inherited(&self, row: usize, honor_intent: bool) -> Option<Inherited> {
        let rules = self.model.rules;
        if !rules.indents() {
            return None;
        }
        if (0..row).all(|row| self.content(row).is_empty()) {
            return Some(Inherited::none());
        }
        let near = self.preceding(row)?;
        let line = self.processed(near);
        if rules.increases(&line) || rules.indents_next(&line) {
            return Some(Inherited::new(self.content(near), true, near));
        }
        if near == 0 || rules.decreases(&line) {
            return Some(Inherited::new(self.content(near), false, near));
        }
        let previous = self.content(near - 1);
        if rules.indents_next(previous) && !rules.increases(previous) && !rules.decreases(previous)
        {
            let first = self.chain(near - 1);
            return Some(Inherited::new(self.content(first), false, first));
        }
        if honor_intent {
            return Some(Inherited::new(self.content(near), false, near));
        }
        for row in (0..=near).rev() {
            let line = self.processed(row);
            if rules.increases(&line) {
                return Some(Inherited::new(self.content(row), true, row));
            }
            if rules.indents_next(&line) {
                let first = self.chain(row);
                return Some(Inherited::new(self.content(first), false, first));
            }
            if rules.decreases(&line) {
                return Some(Inherited::new(self.content(row), false, row));
            }
        }
        Some(Inherited::new(self.content(0), false, 0))
    }
}

impl<'a> Model<'a> {
    pub(super) fn new(
        text: &'a str,
        rules: &'a Rules,
        style: impl Into<Style>,
        syntax: &'a dyn Syntax,
    ) -> Self {
        Self {
            text,
            starts: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
            rules,
            style: style.into(),
            syntax,
        }
    }

    pub(super) fn row(&self, at: usize) -> usize {
        self.starts.partition_point(|&start| start <= at) - 1
    }

    pub(super) fn span(&self, row: usize) -> Range<usize> {
        let end = self.starts.get(row + 1).map_or(self.text.len(), |n| n - 1);
        self.starts[row]..end
    }

    pub(super) fn line(&self, row: usize) -> &str {
        &self.text[self.span(row)]
    }

    // Brackets inside strings, comments and regular expressions are text.
    fn strip(&self, span: Range<usize>) -> Cow<'_, str> {
        let source = &self.text[span.clone()];
        let Some(token) = &self.rules.token else {
            return source.into();
        };
        let mut result = String::new();
        let mut kept = 0;
        for found in token.find_iter(source) {
            if self
                .syntax
                .literal(span.start + found.start()..span.start + found.end())
            {
                result.push_str(&source[kept..found.start()]);
                kept = found.end();
            }
        }
        if kept == 0 {
            return source.into();
        }
        result.push_str(&source[kept..]);
        result.into()
    }

    fn processed(&self, row: usize) -> Cow<'_, str> {
        self.strip(self.span(row))
    }

    fn above(&self) -> Above<'_> {
        Above {
            model: self,
            last: None,
        }
    }

    // The indentation left after an Enter rule, before its appended text.
    fn base(line: &str, column: usize, remove: usize) -> &str {
        let indent = leading(line);
        let indent = &indent[..indent.len().min(column)];
        &indent[..indent.len().saturating_sub(remove)]
    }

    pub(super) fn enter(&self, strategy: Strategy, range: Range<usize>) -> Break {
        let row = self.row(range.start);
        let line = self.span(row);
        let column = range.start - line.start;
        let kept = Self::base(self.line(row), column, 0);
        let end = |text: String| Break {
            range: range.clone(),
            caret: text.len(),
            text,
        };
        let plain = || end(format!("\n{}", self.style.normalize(kept)));
        match strategy {
            Strategy::None => return end("\n".into()),
            Strategy::Keep => return plain(),
            _ => {}
        }
        let last = self.span(self.row(range.end));
        let before = self.strip(line.start..range.start);
        let after = self.strip(range.end..last.end);
        let previous = match row {
            0 => Cow::Borrowed(""),
            row => self.processed(row - 1),
        };
        if let Some(action) = self.rules.enter(strategy, &previous, &before, &after) {
            let base = Self::base(self.line(row), column, action.remove);
            let line = |append: &str| self.style.normalize(&format!("{base}{append}"));
            return match action.kind {
                Kind::None => end(format!("\n{}", line(&action.append))),
                Kind::Indent => end(format!("\n{}", line(&format!("\t{}", action.append)))),
                Kind::Outdent => end(format!(
                    "\n{}",
                    self.style
                        .normalize(&(self.style.unshift(base) + &action.append))
                )),
                Kind::Split => {
                    let append = if action.append.is_empty() {
                        "\t"
                    } else {
                        &action.append
                    };
                    let inner = line(append);
                    Break {
                        range: range.clone(),
                        text: format!("\n{inner}\n{}", line("")),
                        caret: 1 + inner.len(),
                    }
                }
            };
        }
        if strategy < Strategy::Full || !self.rules.indents() {
            return plain();
        }
        let above = Above {
            model: self,
            last: Some((row, &before)),
        };
        let indent = match above.inherited(row + 1, true) {
            Some(found) => {
                let mut indent = found.indent;
                if found.more {
                    indent = self.style.shift(&indent);
                }
                if self.rules.decreases(&after) {
                    indent = self.style.unshift(&indent);
                }
                indent
            }
            None => leading(&before).to_owned(),
        };
        let indent = self.style.normalize(&indent);
        // Within the old indentation, the text behind the caret moves to the
        // new one, and the caret in front of that text keeps its column.
        let tail = &self.text[range.end..last.end];
        let head = &self.text[last.start..range.end];
        let blank = if leading(head).len() == head.len() {
            tail.len() - tail.trim_start_matches([' ', '\t']).len()
        } else {
            0
        };
        let mut caret = 1 + indent.len();
        if blank < tail.len() && leading(head).len() == head.len() {
            let mut column = self.style.columns(head, self.style.tab);
            if !self.style.spaces {
                column = column.div_ceil(self.style.step);
            }
            caret = 1 + indent.len().min(column);
        }
        Break {
            range: range.start..range.end + blank,
            text: format!("\n{indent}"),
            caret,
        }
    }

    /// The indentation a line should take once a character is typed in it.
    pub(super) fn typed(
        &self,
        strategy: Strategy,
        range: Range<usize>,
        typed: char,
    ) -> Option<String> {
        if strategy < Strategy::Full || !self.rules.indents() {
            return None;
        }
        let row = self.row(range.start);
        let line = self.span(row);
        let before = self.strip(line.start..range.start);
        let after = self.strip(range.end..self.span(self.row(range.end)).end);
        let around = format!("{before}{after}");
        let with = format!("{before}{typed}{after}");
        // Leave a line alone that already closed a block: its indentation may
        // have been chosen on purpose.
        let indent = if !self.rules.decreases(&around) && self.rules.decreases(&with) {
            let found = self.above().inherited(row, false)?;
            if found.more {
                found.indent
            } else {
                self.style.unshift(&found.indent)
            }
        } else if range.is_empty()
            && row > 0
            && around.trim().is_empty()
            && self.rules.indents_next(self.line(row - 1))
            && self.rules.increases(&with)
            && self
                .rules
                .pairs
                .iter()
                .any(|pair| pair.open.ends_with(typed))
        {
            // A block's bracket on its own line belongs to the line above it.
            let found = self.above().inherited(row, false)?;
            if self.style.shift(&found.indent) != leading(self.line(row)) {
                return None;
            }
            found.indent
        } else {
            return None;
        };
        let indent = self.style.normalize(&indent);
        let column = range.start - line.start;
        (indent != self.style.normalize(Self::base(self.line(row), column, 0))).then_some(indent)
    }

    /// What Backspace removes in front of a line's text: everything back to
    /// the previous indentation stop.
    pub(super) fn backspace(&self, at: usize) -> Option<Range<usize>> {
        let start = self.span(self.row(at)).start;
        let head = &self.text[start..at];
        if head.is_empty() || leading(head).len() < head.len() {
            return None;
        }
        let Style { tab, step, .. } = self.style;
        let target = (self.style.columns(head, tab) - 1) / step * step;
        let mut column = 0;
        for (offset, c) in head.char_indices() {
            let next = match c {
                '\t' => (column / tab + 1) * tab,
                _ => column + 1,
            };
            if next > target {
                // A tab can span the stop. Keep it if its end is closer, but
                // always remove something.
                let keep = next - target < target - column && start + offset + 1 < at;
                return Some(start + offset + usize::from(keep)..at);
            }
            column = next;
        }
        None
    }

    /// What Enter at the end of a line would put in front of the next one, and
    /// how much of the indentation it would take away.
    pub(super) fn continued(&self, strategy: Strategy, row: usize) -> Option<(String, usize)> {
        let previous = match row {
            0 => Cow::Borrowed(""),
            row => self.processed(row - 1),
        };
        let action = self
            .rules
            .enter(strategy, &previous, &self.processed(row), "")?;
        let append = match action.kind {
            Kind::Indent => format!("\t{}", action.append),
            Kind::Split if action.append.is_empty() => "\t".to_owned(),
            _ => action.append,
        };
        Some((append, action.remove))
    }

    /// The indentation that Tab gives to a blank line.
    pub(super) fn blank(&self, strategy: Strategy, row: usize) -> Option<String> {
        if !self.line(row).trim_matches([' ', '\t']).is_empty() {
            return None;
        }
        let found = if strategy >= Strategy::Full {
            self.above().inherited(row, false)
        } else {
            None
        };
        let indent = match found {
            Some(found) if found.more => self.style.shift(&found.indent),
            Some(found) => found.indent,
            None => (0..row)
                .rev()
                .find(|&row| !self.line(row).trim().is_empty())
                .and_then(|above| {
                    let previous = match above {
                        0 => Cow::Borrowed(""),
                        row => self.processed(row - 1),
                    };
                    let action =
                        self.rules
                            .enter(strategy, &previous, &self.processed(above), "")?;
                    let base = Self::base(self.line(above), usize::MAX, action.remove);
                    Some(match action.kind {
                        Kind::None | Kind::Outdent => format!("{base}{}", action.append),
                        Kind::Indent => format!("{base}\t{}", action.append),
                        Kind::Split if action.append.is_empty() => format!("{base}\t"),
                        Kind::Split => format!("{base}{}", action.append),
                    })
                })
                .unwrap_or_default(),
        };
        let indent = if indent.is_empty() { "\t" } else { &indent };
        let indent = self.style.normalize(indent);
        (!self.line(row).starts_with(&indent)).then_some(indent)
    }

    // The indentation the lines above ask for, or None without any rules.
    fn wanted(&self, row: usize) -> Option<String> {
        let found = self.above().inherited(row, true)?;
        if let Some(from) = found.row
            && (from..row - 1).all(|row| self.line(row).trim().is_empty())
            && let Some(action) = self.rules.enter(Strategy::Full, "", self.line(from), "")
        {
            let mut indent = Self::base(self.line(from), usize::MAX, action.remove).to_owned();
            match action.kind {
                Kind::Indent | Kind::Split => indent = self.style.shift(&indent),
                Kind::Outdent => indent = self.style.unshift(&indent),
                Kind::None => {}
            }
            if self.rules.decreases(&self.processed(row)) {
                indent = self.style.unshift(&indent);
            }
            return Some(leading(&(indent + &action.append)).to_owned());
        }
        Some(
            match (self.rules.decreases(&self.processed(row)), found.more) {
                (true, true) | (false, false) => found.indent,
                (true, false) => self.style.unshift(&found.indent),
                (false, true) => self.style.shift(&found.indent),
            },
        )
    }

    // The change that an Enter rule at the end of the text above asks for.
    fn after_enter(&self, row: usize) -> Option<isize> {
        let above = (0..row)
            .rev()
            .find(|&row| !self.line(row).trim().is_empty())?;
        let previous = match above {
            0 => Cow::Borrowed(""),
            row => self.processed(row - 1),
        };
        let action = self
            .rules
            .enter(Strategy::Full, &previous, &self.processed(above), "")?;
        let base = Self::base(self.line(above), usize::MAX, action.remove);
        let prefix = match action.kind {
            Kind::None => format!("{base}{}", action.append),
            Kind::Indent => format!("{base}\t{}", action.append),
            Kind::Split => base.to_owned(),
            Kind::Outdent => self.style.unshift(base) + &action.append,
        };
        // Do not move a line into a comment that it is not a part of.
        if !self.line(row).trim_start().contains(prefix.trim_start()) {
            return None;
        }
        let mut indent = leading(&prefix).to_owned();
        if self.rules.decreases(self.line(row)) {
            indent = self.style.unshift(&indent);
        }
        let old = leading(self.line(row));
        Some(self.style.space_count(&indent) as isize - self.style.space_count(old) as isize)
    }

    /// New indentation for lines that were just moved to these rows.
    pub(super) fn moved(&self, rows: Range<usize>) -> Vec<(usize, String)> {
        if !self.rules.indents() || rows.is_empty() || self.line(rows.start).is_empty() {
            return Vec::new();
        }
        let old = self.style.space_count(leading(self.line(rows.start))) as isize;
        let offset = self.after_enter(rows.start).or_else(|| {
            let indent = self.wanted(rows.start)?;
            Some(self.style.space_count(&indent) as isize - old)
        });
        self.shifted(rows, offset.unwrap_or(0))
    }

    fn shifted(&self, rows: Range<usize>, offset: isize) -> Vec<(usize, String)> {
        if offset == 0 {
            return Vec::new();
        }
        rows.filter_map(|row| {
            let indent = leading(self.line(row));
            let columns = self.style.space_count(indent).saturating_add_signed(offset);
            let next = self.style.fill(columns, self.style.tab);
            (next != indent).then_some((row, next))
        })
        .collect()
    }

    /// The indentation for the first line of pasted text, if nothing is in
    /// front of the text. An error ends it: the line is right and the others
    /// have no rule to follow.
    pub(super) fn first_pasted(&self, at: usize) -> Result<Vec<(usize, String)>, ()> {
        let row = self.row(at);
        let line = self.line(row);
        let start = self.span(row).start;
        let wanted = line[..at - start]
            .trim()
            .is_empty()
            .then(|| self.wanted(row));
        let Some(wanted) = wanted.flatten() else {
            return Ok(Vec::new());
        };
        let old = self.style.space_count(leading(line)) as isize;
        let offset = self.style.space_count(&wanted) as isize - old;
        let line = self.processed(row);
        let has_rule = self.rules.increases(&line)
            || self.rules.decreases(&line)
            || self.rules.indents_next(&line);
        if offset == 0 && !has_rule {
            return Err(());
        }
        Ok(self.shifted(row..row + 1, offset))
    }

    /// The other pasted lines move together with the first of them.
    pub(super) fn rest_pasted(&self, rows: Range<usize>) -> Vec<(usize, String)> {
        let mut others = rows.clone().skip(1);
        let Some(row) = others.find(|&row| !self.line(row).trim().is_empty()) else {
            return Vec::new();
        };
        let Some(wanted) = self.wanted(row) else {
            return Vec::new();
        };
        let old = self.style.space_count(leading(self.line(row))) as isize;
        let offset = self.style.space_count(&wanted) as isize - old;
        self.shifted(row..rows.end, offset)
    }

    /// Indent these rows again from the first one that has rules.
    pub(super) fn reindent(&self, rows: Range<usize>) -> Vec<(usize, String)> {
        let mut edits = Vec::new();
        if !self.rules.indents() {
            return edits;
        }
        let Some(first) = rows
            .clone()
            .find(|&row| !self.rules.ignores(&self.processed(row)))
        else {
            return edits;
        };
        let line = self.processed(first);
        let mut base = leading(self.line(first)).to_owned();
        let mut next = base.clone();
        if self.rules.increases(&line) {
            base = self.style.shift(&base);
            next.clone_from(&base);
        } else if self.rules.indents_next(&line) {
            next = self.style.shift(&next);
        }
        for row in first + 1..rows.end {
            if self.syntax.continues(self.span(row).start) {
                continue;
            }
            let old = leading(self.line(row));
            let line = self.processed(row);
            let line = format!("{next}{}", &line[leading(&line).len()..]);
            if self.rules.decreases(&line) {
                next = self.style.unshift(&next);
                base = self.style.unshift(&base);
            }
            if old != next {
                edits.push((row, self.style.normalize(&next)));
            }
            if self.rules.ignores(&line) {
                continue;
            }
            if self.rules.increases(&line) {
                base = self.style.shift(&base);
                next.clone_from(&base);
            } else if self.rules.indents_next(&line) {
                next = self.style.shift(&next);
            } else {
                next.clone_from(&base);
            }
        }
        edits.retain(|(row, indent)| indent != leading(self.line(*row)));
        edits
    }
}
