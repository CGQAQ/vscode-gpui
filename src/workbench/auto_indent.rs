//! Indentation and brackets while typing. Enter, a typed closing bracket, a
//! moved line and the reindent commands all follow the document's language
//! rules, the way Code OSS's "editor.autoIndent" strategies do.
pub(super) mod blank;
mod follow;
mod left;
mod model;
pub(super) mod pairs;
mod rules;
mod shift;

use super::{
    editor_commands::{Change, apply, edits},
    line_commands::brackets::{self, Literal},
    *,
};
use crate::document::indentation::{Indent, leading};
use gpui::App;
use model::{Break, Model, Syntax};
use std::{cell::OnceCell, ops::Range};

pub(super) use follow::Follower;
pub(super) use rules::{Languages, Rules, brackets as builtin_brackets, pattern};
pub(super) use shift::Shift;

type Ranges = Vec<(Range<usize>, bool)>;

const SYNTAX: &str = "editor.autoIndent";
const BRACKETS: &str = "editor.autoClosingBrackets";
const QUOTES: &str = "editor.autoClosingQuotes";
const COMMENTS: &str = "editor.autoClosingComments";
/// What may follow a new pair when a language does not say.
const CLOSE_BEFORE: &str = ";:.,=}])>";

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Strategy {
    None,
    Keep,
    Brackets,
    Advanced,
    Full,
}

impl Strategy {
    fn parse(value: &Value) -> Self {
        match value.as_str() {
            Some("none") => Self::None,
            Some("keep") => Self::Keep,
            Some("brackets") => Self::Brackets,
            Some("advanced") => Self::Advanced,
            _ => Self::Full,
        }
    }
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

/// Text with the syntax tree that tells code from strings and comments. The
/// tree is only built once a bracket is found that could be in either.
struct Source<'a> {
    text: &'a str,
    language: &'a str,
    comments: Option<&'a host::CommentSyntax>,
    tree: OnceCell<Option<tree_sitter::Tree>>,
}

impl Source<'_> {
    fn tree(&self) -> Option<&tree_sitter::Tree> {
        self.tree
            .get_or_init(|| brackets::parse(self.language, self.text))
            .as_ref()
    }

    // Without a grammar, quotes and comment marks on the line have to do.
    fn scan(&self, at: usize) -> Option<Literal> {
        if self.language == "plaintext" {
            return None;
        }
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let line = self.comments.and_then(|c| c.line.as_deref());
        let block = self.comments.and_then(|c| c.block.as_ref());
        let mut rest = &self.text[start..at];
        while let Some(c) = rest.chars().next() {
            if line.is_some_and(|mark| rest.starts_with(mark)) {
                return Some(Literal::Comment);
            }
            if let Some([open, close]) = block
                && let Some(inside) = rest.strip_prefix(open.as_str())
            {
                let Some(end) = inside.find(close.as_str()) else {
                    return Some(Literal::Comment);
                };
                rest = &inside[end + close.len()..];
                continue;
            }
            rest = &rest[c.len_utf8()..];
            if !is_quote(c) {
                continue;
            }
            let mut escaped = false;
            let Some(end) = rest.find(|next| {
                let ends = next == c && !escaped;
                escaped = next == '\\' && !escaped;
                ends
            }) else {
                return Some(Literal::String);
            };
            rest = &rest[end + 1..];
        }
        None
    }

    /// What the text in front of a place is. On an empty line and at the
    /// start of one, this is what comes after the place.
    fn place(&self, at: usize) -> Option<Literal> {
        let before = self.text[..at].chars().next_back();
        let start = match before {
            Some(c) if c != '\n' => at - c.len_utf8(),
            _ => at,
        };
        match self.tree() {
            Some(tree) => brackets::literal(tree, &(start..at)),
            None => self.scan(at),
        }
    }

    /// Whether a quote at this place ends a string that has no end yet. The
    /// grammar cannot tell before the quote is there.
    fn ends_quote(&self, at: usize, quote: char) -> bool {
        let is_broken = |tree: &tree_sitter::Tree| tree.root_node().has_error();
        if !self.tree().is_some_and(is_broken) {
            return false;
        }
        let line = &self.text[line_start(self.text, at)..at];
        let mut escaped = false;
        let quotes = line.chars().filter(|&c| {
            let counts = c == quote && !escaped;
            escaped = c == '\\' && !escaped;
            counts
        });
        quotes.count() % 2 == 1
    }
}

impl Source<'_> {
    fn is_string(&self, at: usize) -> bool {
        match self.tree() {
            Some(_) => self.continues(at),
            None => self.scan(at).is_some(),
        }
    }
}

impl Syntax for Source<'_> {
    fn literal(&self, span: Range<usize>) -> bool {
        match self.tree() {
            Some(tree) => brackets::in_literal(tree, &span, false),
            None => self.scan(span.start).is_some(),
        }
    }

    fn continues(&self, line_start: usize) -> bool {
        let Some(tree) = self.tree() else {
            return false;
        };
        let mut node = tree
            .root_node()
            .descendant_for_byte_range(line_start, line_start);
        while let Some(current) = node {
            if matches!(
                current.kind(),
                "interpolation" | "template_substitution" | "substitution"
            ) {
                return false;
            }
            if current.is_named() && current.kind().contains("string") {
                return current.start_byte() < line_start && line_start < current.end_byte();
            }
            node = current.parent();
        }
        false
    }
}

/// Line breaks at several places as one edit.
fn join(mut breaks: Vec<Break>, keep_caret: bool) -> Change {
    let mut order = (0..breaks.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| breaks[i].range.start);
    for pair in order.windows(2) {
        let next = breaks[pair[1]].range.start;
        let end = &mut breaks[pair[0]].range.end;
        *end = next.min(*end);
    }
    let mut change = Change {
        ranges: vec![(0..0, false); breaks.len()],
        ..Default::default()
    };
    let mut shift = 0;
    for i in order {
        let item = std::mem::replace(
            &mut breaks[i],
            Break {
                range: 0..0,
                text: String::new(),
                caret: 0,
            },
        );
        let start = item.range.start.strict_add_signed(shift);
        let caret = start + if keep_caret { 0 } else { item.caret };
        change.ranges[i] = (caret..caret, false);
        shift += item.text.len() as isize - item.range.len() as isize;
        change.edits.push((item.range, item.text));
    }
    change
}

/// A new line above or below the line of each cursor.
fn insert_lines(model: &Model, strategy: Strategy, ranges: &Ranges, below: bool) -> Change {
    let breaks = ranges.iter().map(|(range, reversed)| {
        let row = model.row(if *reversed { range.start } else { range.end });
        if below || row > 0 {
            let end = model.span(if below { row } else { row - 1 }).end;
            model.enter(strategy, end..end)
        } else {
            Break {
                range: 0..0,
                text: "\n".into(),
                caret: 0,
            }
        }
    });
    join(breaks.collect(), false)
}

/// Where a cursor goes that is in an indentation which changes.
#[derive(Clone, Copy, PartialEq)]
enum Pull {
    /// It keeps its column, or stays right in front of the text.
    Text,
    /// Also in a blank line it keeps its column.
    Column,
    /// In front of the text.
    Behind,
}

/// Replace the indentation of some rows and keep the selections on their text.
fn indent_rows(model: &Model, edits: Rows, ranges: &Ranges, pull: Pull) -> Change {
    let ends = |at: usize| model.span(model.row(at)).end == at;
    let edits = edits
        .into_iter()
        .map(|(row, indent)| {
            let start = model.span(row).start;
            (start..start + leading(model.line(row)).len(), indent)
        })
        .collect::<Vec<_>>();
    let map = |at: usize| {
        let mut shift = 0;
        for (range, text) in &edits {
            if at < range.start {
                break;
            }
            let is_blank = pull == Pull::Column && at == range.end && ends(at);
            if pull != Pull::Behind && at < range.end || is_blank {
                return (range.start as isize + shift) as usize
                    + (at - range.start).min(text.len());
            }
            if at < range.end {
                return (range.start as isize + shift) as usize + text.len();
            }
            shift += text.len() as isize - range.len() as isize;
        }
        at.strict_add_signed(shift)
    };
    Change {
        ranges: ranges
            .iter()
            .map(|(range, reversed)| (map(range.start)..map(range.end), *reversed))
            .collect(),
        edits,
    }
}

/// A selection that ends in an indentation that goes away gets the first
/// letter behind it. Else it would no longer have that line, and the next move
/// would leave the line behind.
fn keep_last_lines(change: &mut Change, ranges: &Ranges, text: &str) {
    for (indent, _) in change.edits.iter().filter(|(_, new)| new.is_empty()) {
        let letter = text[indent.end..].chars().next();
        let letter = letter.filter(|c| *c != '\n').map_or(0, char::len_utf8);
        for ((range, _), (old, _)) in change.ranges.iter_mut().zip(ranges) {
            let ends = indent.start < old.end && old.end <= indent.end;
            if ends && old.start < indent.start {
                range.end += letter;
            }
        }
    }
}

type Rows = Vec<(usize, String)>;
type Run<'a> = &'a dyn Fn(&Model, &Source) -> Option<Rows>;

/// Indent pasted lines: the first one after the lines above it, then the
/// others after the first.
fn pasted_rows(
    text: &str,
    span: &Range<usize>,
    strings: bool,
    with: impl Fn(&str, Run) -> Option<Rows>,
) -> Option<Rows> {
    let mut rows = with(text, &|model, source| {
        let inside = |at| source.is_string(at);
        if !strings && (inside(span.start) || inside(span.end)) {
            return None;
        }
        model.first_pasted(span.start).ok()
    })?;
    let mut next = text.to_owned();
    let mut start = span.start;
    if let Some((_, indent)) = rows.first() {
        let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let old = leading(&text[line..]).len();
        next.replace_range(line..line + old, indent);
        start = line;
    }
    let end = span.end + next.len() - text.len();
    rows.extend(with(&next, &|model, _| {
        // Also the line in which the text ends: what follows the cursor moves
        // along with it.
        Some(model.rest_pasted(model.row(start)..model.row(end) + 1))
    })?);
    Some(rows)
}

fn lines_of(model: &Model, range: &Range<usize>) -> Range<usize> {
    let (first, last) = (model.row(range.start), model.row(range.end));
    // A selection up to the start of a line leaves that line out.
    let whole = first < last && model.span(last).start == range.end;
    first..last + usize::from(!whole)
}

/// The document an editor shows, as far as typing depends on it.
pub(super) struct Target {
    pub(super) path: Option<PathBuf>,
    pub(super) language: String,
    pub(super) indent: Indent,
}

impl Workbench {
    /// None if nobody can type there.
    pub(super) fn typing_target(&self, editor: &Entity<EditorState>) -> Option<Target> {
        let is_fixed =
            |tab: &Tab| matches!(tab, Tab::Virtual(d) if d.editor == *editor && !d.writable);
        if self.tabs.iter().any(is_fixed) {
            return None;
        }
        self.shown_target(editor)
    }

    pub(super) fn shown_target(&self, editor: &Entity<EditorState>) -> Option<Target> {
        let doc = |doc: &Document| Target {
            path: doc.path.clone(),
            language: doc.language().to_owned(),
            indent: doc.indent,
        };
        self.tabs
            .iter()
            .find_map(|tab| match tab {
                Tab::Doc(d) if d.editor == *editor => Some(doc(d)),
                Tab::Virtual(d) if d.editor == *editor => Some(doc(d)),
                Tab::Notebook(book) | Tab::Twin(book) => {
                    let doc = book.texts().find(|doc| doc.editor == *editor)?;
                    Some(Target {
                        path: book.path.clone(),
                        indent: doc.indent,
                        language: doc.language().to_owned(),
                    })
                }
                _ => None,
            })
            .or_else(|| {
                let source = self.detached.source_of(editor)?;
                let ix = self.editor_index(source)?;
                self.tabs[ix].doc().map(doc)
            })
    }

    fn with_model<T>(
        &self,
        target: &Target,
        text: &str,
        run: impl FnOnce(&Model, Strategy, &Source) -> T,
    ) -> T {
        let rules = self.language_rules.get(&target.language);
        let source = Source {
            text,
            language: &target.language,
            comments: self.comments_of(&target.language),
            tree: OnceCell::new(),
        };
        let strategy = Strategy::parse(self.settings.at(
            target.path.as_deref(),
            SYNTAX,
            &target.language,
        ));
        run(
            &Model::new(text, &rules, target.indent, &source),
            strategy,
            &source,
        )
    }

    /// Line breaks for "lineBreakInsert", and for a line above or below.
    pub(super) fn line_break_change(
        &self,
        editor: &Entity<EditorState>,
        text: &str,
        spans: impl Iterator<Item = Range<usize>>,
        keep_caret: bool,
    ) -> Option<Change> {
        let target = self.typing_target(editor)?;
        Some(self.with_model(&target, text, |model, strategy, _| {
            join(
                spans.map(|span| model.enter(strategy, span)).collect(),
                keep_caret,
            )
        }))
    }

    /// A new line above or below each cursor's line.
    pub(super) fn insert_line_change(
        &self,
        editor: &Entity<EditorState>,
        text: &str,
        ranges: &Ranges,
        below: bool,
    ) -> Option<Change> {
        let target = self.typing_target(editor)?;
        Some(self.with_model(&target, text, |model, strategy, _| {
            insert_lines(model, strategy, ranges, below)
        }))
    }

    /// Break the line at every cursor. False leaves Enter to the editor.
    pub(super) fn enter(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return false;
        }
        let text = state.value();
        let spans = state.selections().into_iter().map(|(range, _)| range);
        let Some(change) = self.line_break_change(editor, &text, spans, false) else {
            return false;
        };
        let change = blank::join(editor, change, cx);
        self.line_break = Some((editor.entity_id(), change.ranges[0].0.end));
        self.indent(editor, change, w, cx);
        true
    }

    /// Enter as a key. It belongs to the editor only while that has the focus.
    pub(super) fn enter_key(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        editor.focus_handle(cx).is_focused(w) && self.enter(editor, w, cx)
    }

    /// Backspace between two brackets, in the indentation of lines and behind
    /// letters with several parts. False leaves it to the editor.
    pub(super) fn backspace(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        blank::clear(editor, blank::Reach::Before, w, cx);
        let carets = editor.read(cx).selections();
        if let Some(pairs) = self.pairs_to_delete(editor, &carets, cx) {
            apply(editor, edits::delete(pairs), w, cx);
            return true;
        }
        if let Some(change) = self.back_to_stops(editor, cx) {
            apply(editor, change, w, cx);
            return true;
        }
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return false;
        }
        let Some(parts) = left::parts(&state.value(), &carets) else {
            return false;
        };
        apply(editor, edits::delete(parts), w, cx);
        true
    }

    /// Backspace, if a cursor is in the indentation of its line.
    fn back_to_stops(&self, editor: &Entity<EditorState>, cx: &App) -> Option<Change> {
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return None;
        }
        let ranges = state.selections();
        ranges.iter().find(|(range, _)| range.is_empty())?;
        let target = self.typing_target(editor)?;
        let path = target.path.as_deref();
        if self
            .settings
            .at(path, "editor.useTabStops", &target.language)
            == false
        {
            return None;
        }
        let text = state.value();
        self.with_model(&target, &text, |model, _, _| back(model, &text, &ranges))
    }

    /// Delete at the end of a line, if the next one gives up its indentation
    /// then. False leaves it to the editor.
    pub(super) fn delete(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        blank::clear(editor, blank::Reach::After, w, cx);
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return false;
        }
        let trims = self.typing_target(editor).is_some_and(|target| {
            let path = target.path.as_deref();
            let key = "editor.trimWhitespaceOnDelete";
            self.settings.at(path, key, &target.language) == true
        });
        if !trims {
            return false;
        }
        let (text, carets) = (state.value(), state.selections());
        let joined = carets.iter().map(|(range, _)| joined_line(&text, range));
        let joined = joined.collect::<Vec<_>>();
        if joined.iter().all(Option::is_none) {
            return false;
        }
        let deleted = carets.iter().zip(joined).map(|((range, _), joined)| {
            let one = || blank::Reach::After.around(&text, range.start);
            joined.unwrap_or_else(|| {
                if range.is_empty() {
                    one()
                } else {
                    range.clone()
                }
            })
        });
        apply(editor, edits::delete(deleted.collect()), w, cx);
        true
    }

    /// The caret after a line break that this editor has not reported yet.
    pub(super) fn take_line_break(&mut self, editor: &Entity<EditorState>) -> Option<usize> {
        self.line_break
            .take_if(|(id, _)| *id == editor.entity_id())
            .map(|(_, caret)| caret)
    }

    /// Adjust the text around a character the editor just inserted: surround
    /// what was selected, or indent the line of a closing bracket. This runs
    /// for every key, so it looks at the current line before anything else.
    pub(super) fn after_typing(
        &mut self,
        editor: &Entity<EditorState>,
        old: &document::Before,
        new: &str,
        typed: char,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Lines can have been emptied right before this character.
        let cleared = blank::before_typing(editor, cx).filter(|before| {
            let carets = editor.read(cx).selections();
            let added = pairs::added_after(editor, &carets, cx).unwrap_or(0);
            let ranges = before.ranges();
            let fits = |added| replaced(&before.text, &ranges, typed, new, &carets, added);
            fits(0) || fits(added)
        });
        let old = cleared.as_ref().unwrap_or(old);
        let state = editor.read(cx);
        let carets = state.selections();
        if !state.is_editable()
            || state.is_composing()
            || carets.iter().any(|(range, _)| !range.is_empty())
        {
            return false;
        }
        let Some(target) = self.typing_target(editor) else {
            return false;
        };
        let rules = self.language_rules.get(&target.language);
        let selected = old.selected();
        let surrounds = selected && rules.closing_for(typed).is_some();
        let indents = may_indent(&rules, new, &carets, typed);
        let bracket = closing_bracket(&rules, new, &carets);
        if !surrounds && !indents && bracket.is_none() {
            return false;
        }
        let ranges = old.ranges();
        let old = &old.text;
        let is_typed = |added| replaced(old, &ranges, typed, new, &carets, added);
        if !is_typed(0) && !pairs::added_after(editor, &carets, cx).is_some_and(is_typed) {
            return false;
        }
        let change = surrounds
            .then(|| self.surround(&target, old, &ranges, typed, &carets))
            .flatten()
            .or_else(|| {
                indents
                    .then(|| {
                        self.with_model(&target, old, |model, strategy, _| {
                            typed_edits(model, strategy, &ranges, typed)
                        })
                    })
                    .flatten()
                    .map(|indents| {
                        self.with_model(&target, new, |model, _, _| {
                            typed_rows(model, indents, &carets)
                        })
                    })
            })
            .or_else(|| {
                let close = bracket.filter(|_| !selected)?;
                self.with_model(&target, new, |model, strategy, source| {
                    bracket_row(model, strategy, source, &rules, close, &carets)
                })
            });
        let Some(change) = change else {
            return false;
        };
        apply(editor, change, w, cx);
        true
    }

    fn surround(
        &self,
        target: &Target,
        old: &str,
        ranges: &Ranges,
        typed: char,
        carets: &Ranges,
    ) -> Option<Change> {
        let quote = is_quote(typed);
        let mode = self.settings.at(
            target.path.as_deref(),
            "editor.autoSurround",
            &target.language,
        );
        let allowed = match mode.as_str() {
            Some("never") => false,
            Some("quotes") => quote,
            Some("brackets") => !quote,
            _ => true,
        };
        let rules = self.language_rules.get(&target.language);
        let close = rules.closing_for(typed)?;
        if !allowed
            || ranges.iter().any(|(range, _)| {
                let text = &old[range.clone()];
                text.trim_matches([' ', '\t', '\n']).is_empty()
                    || quote && text.len() == 1 && text.starts_with(is_quote)
            })
        {
            return None;
        }
        let mut order = (0..ranges.len()).collect::<Vec<_>>();
        order.sort_by_key(|&i| carets[i].0.start);
        let mut change = Change {
            ranges: carets.clone(),
            ..Default::default()
        };
        let mut shift = 0;
        for i in order {
            let at = carets[i].0.start;
            let inside = &old[ranges[i].0.clone()];
            change.ranges[i] = (at + shift..at + shift + inside.len(), false);
            shift += inside.len() + close.len();
            change.edits.push((at..at, format!("{inside}{close}")));
        }
        Some(change)
    }

    /// Lines that moved take the indentation of the block they are now in.
    pub(super) fn moved_change(
        &self,
        editor: &Entity<EditorState>,
        text: String,
        mut ranges: Ranges,
        down: bool,
    ) -> Option<(String, Ranges)> {
        let target = self.typing_target(editor)?;
        let mut text = text;
        let mut blocks = Vec::<Range<usize>>::new();
        self.with_model(&target, &text, |model, _, _| {
            for (range, _) in &ranges {
                blocks.push(lines_of(model, range));
            }
        });
        blocks.sort_by_key(|rows| rows.start);
        blocks.dedup_by(|next, last| {
            let joined = next.start <= last.end;
            if joined {
                last.end = last.end.max(next.end);
            }
            joined
        });
        for rows in blocks {
            let is_empty = self.with_model(&target, &text, |model, _, _| {
                rows.len() == 1 && model.line(rows.start).is_empty()
            });
            if is_empty {
                continue;
            }
            // The line that the block passed is indented first, since the
            // block may now depend on it.
            let passed = rows.start.checked_sub(1).filter(|_| down);
            for rows in passed.map(|row| row..row + 1).into_iter().chain([rows]) {
                let change = self.with_model(&target, &text, |model, strategy, _| {
                    let edits = if strategy == Strategy::Full {
                        model.moved(rows)
                    } else {
                        Vec::new()
                    };
                    let mut change = indent_rows(model, edits, &ranges, Pull::Column);
                    keep_last_lines(&mut change, &ranges, &text);
                    change
                });
                for (range, indent) in change.edits.iter().rev() {
                    text.replace_range(range.clone(), indent);
                }
                ranges = change.ranges;
            }
        }
        Some((text, ranges))
    }

    /// New indentation for text that was just pasted, if the settings ask
    /// for it.
    pub(super) fn indent_pasted(
        &self,
        editor: &Entity<EditorState>,
        text: &str,
        span: &Range<usize>,
        ranges: &Ranges,
    ) -> Option<Change> {
        let target = self.typing_target(editor)?;
        let get = |key| {
            self.settings
                .at(target.path.as_deref(), key, &target.language)
        };
        if get("editor.autoIndentOnPaste") != true || text[span.clone()].trim().is_empty() {
            return None;
        }
        let strings = get("editor.autoIndentOnPasteWithinString") != false;
        let change = pasted_rows(text, span, strings, |text, run| {
            self.with_model(&target, text, |model, strategy, source| {
                run((strategy == Strategy::Full).then_some(model)?, source)
            })
        })?;
        let change = self.with_model(&target, text, |model, _, _| {
            let pull = match change.len() {
                1 => Pull::Text,
                _ => Pull::Column,
            };
            indent_rows(model, change, ranges, pull)
        });
        (!change.edits.is_empty()).then_some(change)
    }

    /// "Reindent Lines", for the whole text or for the selected lines.
    pub(super) fn reindent_change(
        &self,
        editor: &Entity<EditorState>,
        text: &str,
        ranges: &Ranges,
        selected: bool,
    ) -> Option<Change> {
        let target = self.typing_target(editor)?;
        Some(self.with_model(&target, text, |model, _, _| {
            let edits = if selected {
                let mut edits = ranges
                    .iter()
                    .flat_map(|(range, _)| {
                        let rows = lines_of(model, range);
                        // Start from the line above, which decides about this one.
                        model.reindent(rows.start.saturating_sub(1)..rows.end)
                    })
                    .collect::<Vec<_>>();
                edits.sort();
                edits.dedup_by_key(|(row, _)| *row);
                edits
            } else {
                model.reindent(0..model.row(text.len()) + 1)
            };
            indent_rows(model, edits, ranges, Pull::Behind)
        }))
    }

    pub(super) fn comments_of(&self, language: &str) -> Option<&host::CommentSyntax> {
        self.comment_syntax
            .get(language)
            .or_else(|| line_commands::comment_syntax(language))
    }
}

/// Backspace at cursors of which some are in the indentation of their line.
/// Each of the others deletes what it always does.
fn back(model: &Model, text: &str, ranges: &Ranges) -> Option<Change> {
    let stops = ranges.iter().map(|(range, _)| {
        let stop = range.is_empty().then(|| model.backspace(range.start));
        stop.flatten()
    });
    let stops: Vec<_> = stops.collect();
    stops.iter().find(|stop| stop.is_some())?;
    let parts = ranges.iter().zip(stops);
    let parts = parts.map(|((range, _), stop)| stop.unwrap_or_else(|| left::part(text, range)));
    Some(edits::delete(parts.collect()))
}

/// What Delete removes at the end of a line: the line break and the indentation
/// of the next line, if there is text on both lines.
fn joined_line(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let at = range.start;
    let next = text[at..].strip_prefix('\n').filter(|_| range.is_empty())?;
    let next = next.split('\n').next()?;
    let has_text = |line: &str| leading(line).len() < line.len();
    (has_text(&text[line_start(text, at)..at]) && has_text(next))
        .then(|| at..at + 1 + leading(next).len())
}

/// The indentation every caret's line should have, if all of them change.
fn typed_edits(
    model: &Model,
    strategy: Strategy,
    ranges: &Ranges,
    typed: char,
) -> Option<Vec<String>> {
    ranges
        .iter()
        .map(|(range, _)| model.typed(strategy, range.clone(), typed))
        .collect()
}

fn typed_rows(model: &Model, indents: Vec<String>, carets: &Ranges) -> Change {
    let mut edits = carets
        .iter()
        .zip(indents)
        .map(|((caret, _), indent)| (model.row(caret.start), indent))
        .collect::<Vec<_>>();
    edits.sort();
    edits.dedup_by_key(|(row, _)| *row);
    indent_rows(model, edits, carets, Pull::Text)
}

/// A closing bracket on its own takes the indentation of the line that
/// opened it, whatever the language says about lines.
fn bracket_row(
    model: &Model,
    strategy: Strategy,
    source: &Source,
    rules: &Rules,
    close: usize,
    carets: &Ranges,
) -> Option<Change> {
    if strategy < Strategy::Brackets {
        return None;
    }
    let open = brackets::opening(
        source.text,
        source.language,
        &rules.brackets,
        source.comments,
        source.tree(),
        close,
    )?;
    let (from, to) = (model.row(open), model.row(close));
    let indent = model.style.normalize(leading(model.line(from)));
    (from < to && indent != leading(model.line(to)))
        .then(|| indent_rows(model, vec![(to, indent)], carets, Pull::Text))
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

// Code OSS stops tokenizing longer lines too, and nobody indents them by hand.
const LONGEST_LINE: usize = 20_000;

/// Most characters cannot change the indentation. Find out from the line
/// alone, before looking at the rest of a large document.
fn may_indent(rules: &Rules, new: &str, carets: &Ranges, typed: char) -> bool {
    carets.iter().all(|(caret, _)| {
        let from = line_start(new, caret.start);
        let end = new[caret.start..]
            .find('\n')
            .map_or(new.len(), |i| caret.start + i);
        if end - from > LONGEST_LINE {
            return false;
        }
        rules.decreases(&new[from..end])
            || new[from..caret.start].trim_start().len() == typed.len_utf8()
                && from
                    .checked_sub(1)
                    .is_some_and(|end| rules.indents_next(&new[line_start(new, end)..end]))
    })
}

/// Where a closing bracket starts that is alone in front of the only caret.
fn closing_bracket(rules: &Rules, new: &str, carets: &Ranges) -> Option<usize> {
    let [(caret, _)] = carets.as_slice() else {
        return None;
    };
    let head = new[line_start(new, caret.start)..caret.start].trim_start_matches([' ', '\t']);
    let folded = head.to_lowercase();
    (!head.is_empty()
        && rules
            .brackets
            .iter()
            .any(|[_, close]| close.to_lowercase() == folded))
    .then(|| caret.start - head.len())
}

/// Whether typing one character over the old selections gives the new text, with
/// so much added after it. Undo, paste and edits by others also report changes.
fn replaced(
    old: &str,
    ranges: &Ranges,
    typed: char,
    new: &str,
    carets: &Ranges,
    added: usize,
) -> bool {
    if ranges.len() != carets.len() {
        return false;
    }
    let mut spans = ranges.iter().map(|(range, _)| range).collect::<Vec<_>>();
    spans.sort_by_key(|range| range.start);
    let mut ends = carets
        .iter()
        .map(|(range, _)| range.start)
        .collect::<Vec<_>>();
    ends.sort_unstable();
    let (mut from, mut at) = (0, 0);
    for (span, end) in spans.iter().zip(ends) {
        let Some(kept) = old.get(from..span.start) else {
            return false;
        };
        let start = at + kept.len();
        if end != start + typed.len_utf8()
            || new.get(at..start) != Some(kept)
            || !new[start..].starts_with(typed)
        {
            return false;
        }
        (from, at) = (span.end, end + added);
    }
    old.get(from..)
        .is_some_and(|rest| new.get(at..) == Some(rest))
}

fn pair_setting(pair: &host::ClosingPair, comment: Option<&str>) -> &'static str {
    if pair.open.ends_with(is_quote) {
        QUOTES
    } else if comment.is_some_and(|open| pair.open.contains(open)) {
        COMMENTS
    } else {
        BRACKETS
    }
}

#[cfg(test)]
mod tests;
