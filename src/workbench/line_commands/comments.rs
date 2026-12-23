//! Comment operations keep the native text and selection transaction shared
//! with other line commands. All ranges are UTF-8 boundaries in one LF snapshot.
use super::*;
use crate::document::indentation::leading;
use host::CommentSyntax;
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
        let syntax = app
            .comment_syntax
            .get(language)
            .or_else(|| BUILTINS.get(language))?;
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
        self.transform(text, selections, syntax, opts)
    }

    fn transform(
        self,
        text: &str,
        selections: &Ranges,
        syntax: &CommentSyntax,
        opts: Options,
    ) -> Option<(String, Ranges)> {
        if selections.is_empty()
            || selections
                .iter()
                .any(|(r, _)| text.get(r.clone()).is_none())
        {
            return None;
        }
        let lines = Lines::new(text);
        let mut output = Output::new(text, selections);
        if self == Self::Block {
            let pair = syntax.block.as_ref()?;
            let mut previous = None;
            for group in groups(selections.iter().map(|(range, _)| range.clone()), false) {
                let span = group.span;
                let remove = surrounding(&lines, span.clone(), pair);
                // Multiple cursors inside the same block remove it only once.
                if let Some(outer) = remove {
                    if previous.as_ref() != Some(&outer) {
                        output.unwrap(outer.clone(), pair, opts.space)?;
                        previous = Some(outer);
                    }
                } else {
                    output.wrap(span, pair, opts.space)?;
                }
            }
        } else {
            // Decide each distinct selection independently. Shared rows get one
            // prefix. A selection ending in column one excludes its final row.
            let spans = selections.iter().map(|(r, _)| {
                let start = lines.row(r.start);
                let last = lines.row(r.end);
                start..last + usize::from(start == last || lines.starts[last] != r.end)
            });
            for group in groups(spans, false) {
                if let Some(token) = &syntax.line {
                    self.prefix(
                        &lines,
                        group.span,
                        token,
                        syntax.no_indent,
                        &opts,
                        &mut output,
                    )?;
                } else {
                    let pair = syntax.block.as_ref()?;
                    let start = group.span.start;
                    let range = lines.starts[start] + leading(lines.line(start)).len()
                        ..lines.end(group.span.end - 1);
                    match surrounding(&lines, range.clone(), pair) {
                        Some(outer) if self != Self::Add => {
                            output.unwrap(outer, pair, opts.space)?
                        }
                        _ if self != Self::Remove => output.wrap(range, pair, opts.space)?,
                        _ => {}
                    }
                }
            }
        }
        output.finish()
    }

    fn prefix(
        self,
        lines: &Lines<'_>,
        rows: Range<usize>,
        token: &str,
        no_indent: bool,
        opts: &Options,
        output: &mut Output<'_>,
    ) -> Option<()> {
        let offset = |line: &str| if no_indent { 0 } else { leading(line).len() };
        let marked = |line: &str| {
            line.get(offset(line)..offset(line) + token.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(token))
        };
        let blank = |line: &str| leading(line).len() == line.len();
        let all_blank = rows.clone().all(|row| blank(lines.line(row)));
        let remove = match self {
            Self::Toggle => {
                !all_blank
                    && rows.clone().all(|row| {
                        let line = lines.line(row);
                        blank(line) || marked(line)
                    })
            }
            Self::Add => false,
            Self::Remove => true,
            Self::Block => unreachable!(),
        };
        if remove {
            for row in rows {
                let line = lines.line(row);
                if marked(line) {
                    let at = lines.starts[row] + offset(line);
                    let end = at + token.len();
                    let space = opts.space && lines.text[end..].starts_with(' ');
                    output.replace(at..end + usize::from(space), "", "")?;
                }
            }
            return Some(());
        }
        let skip_blank = opts.ignore_empty && !(self == Self::Toggle && all_blank);
        let targets = rows
            .map(|row| (lines.starts[row], lines.line(row)))
            .filter(|(_, line)| !skip_blank || !blank(line));
        // Align to the shallowest full indentation level, including mixed
        // tabs and spaces. Each prefix must start at a real byte boundary.
        let step = opts.step;
        let next = |column: usize, byte: u8| {
            if byte == b'\t' {
                column + step - column % step
            } else {
                column + 1
            }
        };
        let minimum = targets
            .clone()
            .map(|(_, line)| line[..offset(line)].bytes().fold(0, next))
            .min()
            .unwrap_or(0);
        let column = minimum - minimum % step;
        let prefix = format!("{token}{}", if opts.space { " " } else { "" });
        for (start, line) in targets {
            let mut current = 0;
            let mut at = start;
            for byte in line[..offset(line)].bytes() {
                current = next(current, byte);
                if current > column {
                    break;
                }
                at += 1;
            }
            output.replace(at..at, &prefix, "")?;
        }
        Some(())
    }
}

// Only search the boundary lines for delimiters. Never join two separate
// comments just because the selection starts in one and ends in another.
fn surrounding(
    lines: &Lines<'_>,
    span: Range<usize>,
    [open, close]: &[String; 2],
) -> Option<Range<usize>> {
    let text = lines.text;
    let start = lines.starts[lines.row(span.start)];
    let last = lines.row(span.end);
    let end = lines.end(last);
    let left = text.floor_char_boundary((span.start + open.len()).min(end));
    let right = lines.starts[last].max(span.end.saturating_sub(close.len()));
    let a = start + text[start..left].rfind(open)?;
    let body = a + open.len();
    if let Some(offset) = text[body..end].find(close) {
        let b = body + offset;
        return (b >= right).then_some(a..b + close.len());
    }
    // Symmetric delimiters (Python triple quotes) may put the cursor
    // directly at the start of the closing delimiter.
    if open == close && a >= right {
        let opening = start + text[start..a].rfind(open)?;
        return Some(opening..body);
    }
    None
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
        if cursor + after.len() > 16 * 1024 * 1024 {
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

    fn wrap(&mut self, span: Range<usize>, [open, close]: &[String; 2], space: bool) -> Option<()> {
        // VS Code leaves a typing position between two spaces on an empty span.
        let pad = if space || span.is_empty() { " " } else { "" };
        let prefix = format!("{open}{pad}");
        let suffix = format!("{pad}{close}");
        if span.is_empty() {
            self.replace(span, &prefix, &suffix)
        } else {
            self.replace(span.start..span.start, &prefix, "")?;
            self.replace(span.end..span.end, "", &suffix)
        }
    }

    fn unwrap(
        &mut self,
        span: Range<usize>,
        [open, close]: &[String; 2],
        space: bool,
    ) -> Option<()> {
        let mut start = span.start + open.len();
        let mut end = span.end - close.len();
        let body = self.source.get(start..end)?;
        if space || body == "  " {
            start += usize::from(body.starts_with(' '));
            end = end
                .saturating_sub(usize::from(body.ends_with(' ')))
                .max(start);
        }
        self.replace(span.start..start, "", "")?;
        self.replace(end..span.end, "", "")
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
