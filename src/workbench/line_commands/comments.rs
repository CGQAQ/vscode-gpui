//! Comment operations keep the native text and selection transaction shared
//! with other line commands. All ranges are UTF-8 boundaries in one LF snapshot.
use super::edits::{self, *};
use super::*;
use crate::document::indentation::leading;
use crate::workbench::brackets::text_kinds;
use host::CommentSyntax;
use std::collections::HashSet;
use std::sync::LazyLock;

// Also used for the extension host's LINE_COMMENT and BLOCK_COMMENT_* variables.
pub(super) static BUILTINS: LazyLock<BTreeMap<String, CommentSyntax>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../host/src/comment-syntax.json"))
        .expect("valid built-in comment definitions")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Toggle,
    Add,
    Remove,
    Block,
}

/// The comments between the tags of JavaScript.
static TAGS: LazyLock<CommentSyntax> = LazyLock::new(|| CommentSyntax {
    block: Some(["{/*".into(), "*/}".into()]),
    ..Default::default()
});

pub(super) fn valid(text: &str, selections: &Ranges) -> bool {
    !selections.is_empty()
        && selections
            .iter()
            .all(|(range, _)| text.get(range.clone()).is_some())
}

struct Options {
    space: bool,
    ignore_empty: bool,
    step: usize,
}

impl Action {
    pub(super) fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "editor.action.commentLine" => Self::Toggle,
            "editor.action.addCommentLine" => Self::Add,
            "editor.action.removeCommentLine" => Self::Remove,
            "editor.action.blockComment" => Self::Block,
            _ => return None,
        })
    }

    pub(super) fn apply(
        self,
        app: &Workbench,
        text: &str,
        selections: &Ranges,
    ) -> Option<(String, Ranges)> {
        let (doc, path) = app.tabs[app.active].placed_text()?;
        let about = (doc.language(), path, doc.indent.step());
        self.apply_in(app, about, text, selections)
    }

    /// The same in a text with a language, a file and an indentation.
    pub(super) fn apply_in(
        self,
        app: &Workbench,
        (language, path, step): (&str, Option<&Path>, usize),
        text: &str,
        selections: &Ranges,
    ) -> Option<(String, Ranges)> {
        if !valid(text, selections) {
            return None;
        }
        let model = Model::new(text);
        // Line comments go by the start of the line.
        let places = selections.iter().map(|(range, _)| match self {
            Self::Block => range.start,
            _ => model.byte(at(model.place(range.start).line, 0)),
        });
        let places: Vec<_> = places.collect();
        let names = text_kinds::languages_at(language, text, &places);
        let syntaxes = places.iter().enumerate().map(|(ix, _)| {
            let name = names.as_ref().and_then(|names| names[ix].as_deref());
            match name.unwrap_or(language) {
                text_kinds::TAGS => Some(&*TAGS),
                name => app.comments_of(name),
            }
        });
        let syntaxes: Vec<_> = syntaxes.collect();
        let opts = Options {
            space: app
                .settings
                .at(path, "editor.comments.insertSpace", language)
                != false,
            ignore_empty: app
                .settings
                .at(path, "editor.comments.ignoreEmptyLines", language)
                != false,
            step: step.max(1),
        };
        self.transform(text, selections, &syntaxes, opts)
    }

    fn transform(
        self,
        text: &str,
        selections: &Ranges,
        // One for each selection.
        syntaxes: &[Option<&CommentSyntax>],
        opts: Options,
    ) -> Option<(String, Ranges)> {
        let block_only = self == Self::Block;
        let known = |syntax: &&CommentSyntax| {
            syntax.block.is_some() || !block_only && syntax.line.is_some()
        };
        if !syntaxes.iter().flatten().any(known) || !valid(text, selections) {
            return None;
        }
        let model = Model::new(text);
        let all = model.selections(selections);
        let commands = all.iter().zip(shared_rows(&model, &all)).zip(syntaxes);
        let commands = commands.map(|((selection, again), syntax)| match self {
            Self::Block => Some(block(&model, selection, (*syntax)?.block.as_ref()?, &opts)),
            _ => self.lines(&model, selection, again, (*syntax)?, &opts),
        });
        let changed = edits::run(&model, &all, commands.collect());
        Some(changed.unwrap_or_else(|| (text.to_owned(), selections.clone())))
    }

    /// Line comments for the lines of one selection, or a block comment
    /// around them if the language has nothing else.
    fn lines(
        self,
        model: &Model,
        whole: &Selection,
        again: bool,
        syntax: &CommentSyntax,
        opts: &Options,
    ) -> Option<Command> {
        let selection = whole.without_empty_end(model);
        if again && selection.one_line() {
            return None;
        }
        // Columns that the cursor of an empty line goes to the right.
        let mut delta = 0;
        let edits = if let Some(token) = &syntax.line {
            let rows = selection.start().line..selection.end().line + 1;
            let edits = self.prefix(model, rows, again, token, syntax.no_indent, opts);
            let place = selection.cursor;
            if place == model.end(place.line) {
                let here = edits
                    .iter()
                    .filter(|edit| edit.from == edit.to && edit.from == place);
                delta = here.map(|edit| units(&edit.text)).sum();
            }
            edits
        } else {
            let pair = syntax.block.as_ref()?;
            // VS Code also takes a comment away for "add", and puts one there
            // for "remove".
            match unwrap_lines(model, &selection, pair) {
                Some(edits) if self != Self::Add => edits,
                Some(_) => return None,
                None if self == Self::Remove => return None,
                None => {
                    let row = selection.start().line;
                    let indent = leading(model.line(row)).len();
                    let from = match selection.is_empty() || indent < model.line(row).len() {
                        true => at(row, indent),
                        false => at(row, 0),
                    };
                    let edits = wrap(from, model.end(selection.end().line), pair, opts.space);
                    if edits.len() == 1 {
                        delta = units(&pair[0]) + 1;
                    }
                    edits
                }
            }
        };
        let mut command = Command::new(edits, Cursor::Follows(selection));
        let shortened = selection != *whole;
        if shortened || delta > 0 {
            command.then = Some(Box::new(move |result| {
                let mut result = result;
                if shortened {
                    result = result.until(at(result.end().line + 1, 0));
                }
                result.anchor.column += delta;
                result.cursor.column += delta;
                result
            }));
        }
        Some(command)
    }

    fn prefix(
        self,
        model: &Model,
        rows: Range<usize>,
        skip_first: bool,
        token: &str,
        no_indent: bool,
        opts: &Options,
    ) -> Vec<Edit> {
        let offset = |line: &str| if no_indent { 0 } else { leading(line).len() };
        let marked = |line: &str| {
            line.get(offset(line)..offset(line) + token.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(token))
        };
        let blank = |line: &str| leading(line).len() == line.len();
        let rows = rows.skip(usize::from(skip_first));
        let lines: Vec<_> = rows.map(|row| (row, model.line(row))).collect();
        let all_blank = lines.iter().all(|(_, line)| blank(line));
        let remove = match self {
            Self::Toggle => !all_blank && lines.iter().all(|(_, line)| blank(line) || marked(line)),
            Self::Add => false,
            Self::Remove => true,
            Self::Block => unreachable!(),
        };
        if remove {
            let lines = lines.into_iter().filter(|(_, line)| marked(line));
            let edits = lines.map(|(row, line)| {
                let start = offset(line);
                let end = start + token.len();
                let end = end + usize::from(opts.space && line[end..].starts_with(' '));
                let places = [start, end].map(|byte| at(row, units(&line[..byte])));
                Edit::new(places[0], places[1], "")
            });
            return edits.collect();
        }
        let skip_blank = opts.ignore_empty && !(self == Self::Toggle && all_blank);
        let targets = lines.iter().filter(|(_, line)| !skip_blank || !blank(line));
        // Align to the shallowest full indentation level, including mixed
        // tabs and spaces.
        let step = opts.step;
        let next = |column: usize, byte: u8| match byte {
            b'\t' => column + step - column % step,
            _ => column + 1,
        };
        let width = |line: &str| line[..offset(line)].bytes().fold(0, next);
        let minimum = targets
            .clone()
            .map(|(_, line)| width(line))
            .min()
            .unwrap_or(0);
        let column = minimum - minimum % step;
        let prefix = format!("{token}{}", if opts.space { " " } else { "" });
        let edits = targets.map(|(row, line)| {
            let mut current = 0;
            let bytes = line[..offset(line)].bytes().take_while(|byte| {
                current = next(current, *byte);
                current <= column
            });
            let place = at(*row, bytes.count());
            Edit::new(place, place, prefix.as_str())
        });
        edits.collect()
    }
}

/// Selections whose first line belongs to another one. Selections of more
/// lines come first, so that their comments stay in one column.
fn shared_rows(model: &Model, all: &[Selection]) -> Vec<bool> {
    let rows = all.iter().map(|whole| {
        let selection = whole.without_empty_end(model);
        (selection.start().line, selection.end().line)
    });
    let rows: Vec<_> = rows.collect();
    let long = (0..rows.len()).filter(|&ix| rows[ix].0 < rows[ix].1);
    let mut long: Vec<_> = long.collect();
    long.sort_by_key(|&ix| all[ix].start());
    let mut again = vec![false; all.len()];
    // The first lines, and the last line of all so far.
    let mut spans: Vec<(usize, usize)> = vec![];
    for ix in long {
        let (first, last) = rows[ix];
        let before = spans.last().map(|span| span.1);
        again[ix] = before >= Some(first);
        spans.push((first, before.unwrap_or(0).max(last)));
    }
    let mut seen = HashSet::new();
    for (&(first, last), again) in rows.iter().zip(&mut again) {
        if first == last {
            let ix = spans.partition_point(|span| span.0 <= first);
            let covered = ix > 0 && spans[ix - 1].1 >= first;
            *again = covered || !seen.insert(first);
        }
    }
    again
}

/// The last place of a token that is not behind a column.
fn find_before(line: &str, token: &str, column: usize) -> Option<usize> {
    let end = (byte_at(line, column) + token.len()).min(line.len());
    let end = line.floor_char_boundary(end);
    line[..end].rfind(token).map(|byte| units(&line[..byte]))
}

/// The first place of a token that is not in front of a column.
fn find_after(line: &str, token: &str, column: usize) -> Option<usize> {
    let start = byte_at(line, column);
    let byte = start + line[start..].find(token)?;
    Some(units(&line[..byte]))
}

fn has_at(line: &str, column: usize, what: char) -> bool {
    line[byte_at(line, column)..].starts_with(what)
}

/// Takes both tokens away. The places are those of the text between them.
fn unwrap(from: At, to: At, open: usize, close: usize) -> Vec<Edit> {
    let (from, to) = (from.min(to), from.max(to));
    let start = at(from.line, from.column.saturating_sub(open));
    let end = at(to.line, to.column + close);
    if from == to {
        return vec![Edit::new(start, end, "")];
    }
    vec![Edit::new(start, from, ""), Edit::new(to, end, "")]
}

fn wrap(from: At, to: At, [open, close]: &[String; 2], space: bool) -> Vec<Edit> {
    if from == to {
        return vec![Edit::new(from, to, format!("{open}  {close}"))];
    }
    let gap = if space { " " } else { "" };
    vec![
        Edit::new(from, from, format!("{open}{gap}")),
        Edit::new(to, to, format!("{gap}{close}")),
    ]
}

fn unwrap_lines(
    model: &Model,
    selection: &Selection,
    [open, close]: &[String; 2],
) -> Option<Vec<Edit>> {
    let (start, end) = (selection.start(), selection.end());
    let (mut first, mut last) = (start.line, end.line);
    let line = model.line(first);
    let indent = leading(line).len();
    let limit = match indent < line.len() {
        true => units(close) + indent.max(start.column),
        false => units(close) + start.column,
    };
    let mut from = find_before(line, open, limit);
    let mut to = find_after(
        model.line(last),
        close,
        end.column.saturating_sub(units(open)),
    );
    match (from, to) {
        (Some(from), None) => {
            to = find_after(line, close, from + units(open));
            last = first;
        }
        (None, Some(to)) => {
            from = find_before(model.line(last), open, to);
            first = last;
        }
        _ => {}
    }
    if selection.is_empty() && (from.is_none() || to.is_none()) {
        from = find_after(line, open, 0);
        to = from.and_then(|from| find_after(line, close, from + units(open)));
    }
    let (from, mut to) = (from?, to?);
    let (mut opened, mut closed) = (units(open), units(close));
    if has_at(model.line(first), from + opened, ' ') {
        opened += 1;
    }
    if to > 0 && has_at(model.line(last), to - 1, ' ') {
        closed += 1;
        to -= 1;
    }
    Some(unwrap(
        at(first, from + opened),
        at(last, to),
        opened,
        closed,
    ))
}

/// A block comment around a selection, or without the one that it is in.
fn block(model: &Model, selection: &Selection, pair: &[String; 2], opts: &Options) -> Command {
    let [open, close] = pair;
    let (start, end) = (selection.start(), selection.end());
    let (first, last) = (model.line(start.line), model.line(end.line));
    let mut from = find_before(first, open, start.column + units(open));
    let to = find_after(last, close, end.column.saturating_sub(units(close)));
    // Python has the same token at both ends, and a cursor next to the last one
    // finds it twice. VS Code adds a comment then.
    if selection.one_line() && from == to {
        from = from.and_then(|from| first[..byte_at(first, from)].rfind(open));
        from = from.map(|byte| units(&first[..byte]));
    }
    let around = from.zip(to).filter(|&(from, to)| {
        // Two comments, one at each end, stay.
        let body = byte_at(first, from + units(open));
        let to = byte_at(last, to);
        match selection.one_line() {
            true => !first[body.min(to)..body.max(to)].contains(close.as_str()),
            false => ![&first[body..], &last[..to]]
                .iter()
                .any(|part| part.contains(close.as_str())),
        }
    });
    let Some((from, mut to)) = around else {
        let edits = wrap(start, end, pair, opts.space);
        let one = edits.len() == 1;
        let mut command = Command::new(edits, Cursor::Between);
        if one {
            let back = units(close) + 1;
            command.then = Some(Box::new(move |result| {
                let column = result.cursor.column.saturating_sub(back);
                Selection::caret(at(result.cursor.line, column))
            }));
        }
        return command;
    };
    let (mut opened, mut closed) = (units(open), units(close));
    if opts.space && has_at(first, from + opened, ' ') {
        opened += 1;
    }
    if opts.space && to > 0 && has_at(last, to - 1, ' ') {
        closed += 1;
        to -= 1;
    }
    let edits = unwrap(
        at(start.line, from + opened),
        at(end.line, to),
        opened,
        closed,
    );
    Command::new(edits, Cursor::Between)
}

// At a shared boundary, close the first selection before opening the next.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Edge {
    End,
    Caret,
    Start,
}

// Walk edits and cursor endpoints together. This uses space proportional to
// the selection count, without building a second edit list for every line.
pub(super) struct Output<'a> {
    source: &'a str,
    text: String,
    consumed: usize,
    points: std::iter::Peekable<std::vec::IntoIter<(usize, Edge, usize)>>,
    selections: Ranges,
}

impl<'a> Output<'a> {
    pub(super) fn new(source: &'a str, selections: &Ranges) -> Self {
        let mut points = Vec::with_capacity(2 * selections.len());
        for (index, (r, _)) in selections.iter().enumerate() {
            if r.is_empty() {
                points.push((r.start, Edge::Caret, index));
            } else {
                points.push((r.start, Edge::Start, index));
                points.push((r.end, Edge::End, index));
            }
        }
        points.sort_unstable();
        Self {
            source,
            text: String::with_capacity(source.len()),
            consumed: 0,
            points: points.into_iter().peekable(),
            selections: selections.clone(),
        }
    }

    // Text to the left of a caret belongs in 'before'. A closing delimiter
    // goes in 'after', so selections still cover the original content.
    pub(super) fn replace(&mut self, range: Range<usize>, before: &str, after: &str) -> Option<()> {
        let unchanged = self.source.get(self.consumed..range.start)?;
        let cursor = self.text.len() + unchanged.len() + before.len();
        if cursor + after.len() > document::MOST {
            return None;
        }
        let closing = before.is_empty() && !after.is_empty();
        while let Some((at, edge, i)) = self.points.next_if(|&(at, edge, _)| {
            at < range.end || (at == range.end && (!closing || edge == Edge::End))
        }) {
            let starts_excluded_line =
                edge == Edge::End && at == range.start && self.source[..at].ends_with('\n');
            let mapped = if at < range.start || starts_excluded_line {
                self.text.len() + (at - self.consumed)
            } else {
                cursor
            };
            let target = &mut self.selections[i].0;
            match edge {
                Edge::Start => target.start = mapped,
                Edge::End => target.end = mapped,
                Edge::Caret => *target = mapped..mapped,
            }
        }
        self.text.push_str(unchanged);
        self.text.push_str(before);
        self.text.push_str(after);
        self.consumed = range.end;
        Some(())
    }

    pub(super) fn finish(mut self) -> Option<(String, Ranges)> {
        let end = self.source.len();
        self.replace(end..end, "", "")?;
        for (r, reversed) in &mut self.selections {
            *reversed &= r.start < r.end;
        }
        Some((self.text, self.selections))
    }
}

#[cfg(test)]
mod tests;
