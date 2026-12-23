//! Indentation and brackets while typing. Enter, a typed closing bracket, a
//! moved line and the reindent commands all follow the document's language
//! rules, the way Code OSS's "editor.autoIndent" strategies do.
mod model;
mod rules;

use super::{
    editor_commands::{Change, apply},
    line_commands::brackets,
    *,
};
use crate::document::indentation::{Indent, leading};
use gpui::App;
use gpui_kit::component::input::{
    AutoClosingPair, BracketPair, SyntaxContext, language_config::LanguageConfig,
    set_language_config,
};
use model::{Break, Model, Syntax};
use std::{cell::OnceCell, ops::Range};

pub(super) use rules::{Languages, Rules, brackets as builtin_brackets};

type Ranges = Vec<(Range<usize>, bool)>;

const SYNTAX: &str = "editor.autoIndent";
const BRACKETS: &str = "editor.autoClosingBrackets";
const QUOTES: &str = "editor.autoClosingQuotes";
const COMMENTS: &str = "editor.autoClosingComments";
const DEFINED: &str = "languageDefined";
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
    fn scan(&self, at: usize) -> bool {
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let line = self.comments.and_then(|c| c.line.as_deref());
        let block = self.comments.and_then(|c| c.block.as_ref());
        let mut rest = &self.text[start..at];
        while let Some(c) = rest.chars().next() {
            if line.is_some_and(|mark| rest.starts_with(mark)) {
                return true;
            }
            if let Some([open, close]) = block
                && let Some(inside) = rest.strip_prefix(open.as_str())
            {
                let Some(end) = inside.find(close.as_str()) else {
                    return true;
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
                return true;
            };
            rest = &rest[end + 1..];
        }
        false
    }
}

impl Source<'_> {
    fn is_string(&self, at: usize) -> bool {
        match self.tree() {
            Some(_) => self.continues(at),
            None => self.language != "plaintext" && self.scan(at),
        }
    }
}

impl Syntax for Source<'_> {
    fn literal(&self, span: Range<usize>) -> bool {
        match self.tree() {
            Some(tree) => brackets::in_literal(tree, &span, false),
            None => self.language != "plaintext" && self.scan(span.start),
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

/// A new line above or below each cursor's line, once for every line.
fn insert_lines(model: &Model, strategy: Strategy, ranges: &Ranges, below: bool) -> Change {
    let mut rows = Vec::new();
    let mut breaks = Vec::new();
    for (range, reversed) in ranges {
        let row = model.row(if *reversed { range.start } else { range.end });
        if rows.contains(&row) {
            continue;
        }
        rows.push(row);
        breaks.push(if below || row > 0 {
            let end = model.span(if below { row } else { row - 1 }).end;
            model.enter(strategy, end..end)
        } else {
            Break {
                range: 0..0,
                text: "\n".into(),
                caret: 0,
            }
        });
    }
    join(breaks, false)
}

/// Replace the indentation of some rows and keep the selections on their text.
fn indent_rows(model: &Model, edits: Vec<(usize, String)>, ranges: &Ranges) -> Change {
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
            if at < range.end {
                return (range.start as isize + shift) as usize
                    + (at - range.start).min(text.len());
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
    indent: Indent,
}

impl Workbench {
    pub(super) fn typing_target(&self, editor: &Entity<EditorState>) -> Option<Target> {
        let doc = |doc: &Document| Target {
            path: doc.path.clone(),
            language: doc.language().to_owned(),
            indent: doc.indent,
        };
        self.tabs
            .iter()
            .find_map(|tab| match tab {
                Tab::Doc(d) if d.editor == *editor => Some(doc(d)),
                Tab::Virtual(d) if d.editor == *editor && d.writable => Some(Target {
                    path: None,
                    indent: self.settings.indentation(None, &d.language).style,
                    language: d.language.clone(),
                }),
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
        self.line_break = Some((editor.entity_id(), change.ranges[0].0.end));
        apply(editor, change, w, cx);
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

    /// Tab on blank lines. False leaves it to the editor.
    pub(super) fn tab(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.at_carets(editor, w, cx, |_, _| true, blank_tab)
    }

    /// Backspace in the indentation of lines. False leaves it to the editor.
    pub(super) fn backspace(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let enabled = |app: &Self, target: &Target| {
            app.settings.at(
                target.path.as_deref(),
                "editor.useTabStops",
                &target.language,
            ) != false
        };
        self.at_carets(editor, w, cx, enabled, |model, _, ranges| {
            outdent(model, ranges)
        })
    }

    fn at_carets(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
        enabled: impl FnOnce(&Self, &Target) -> bool,
        change: impl FnOnce(&Model, Strategy, &Ranges) -> Option<Change>,
    ) -> bool {
        let state = editor.read(cx);
        let ranges = state.selections();
        if !state.is_editable()
            || state.is_composing()
            || ranges.iter().any(|(range, _)| !range.is_empty())
        {
            return false;
        }
        let Some(target) = self
            .typing_target(editor)
            .filter(|target| enabled(self, target))
        else {
            return false;
        };
        let text = state.value();
        let Some(change) = self.with_model(&target, &text, |model, strategy, _| {
            change(model, strategy, &ranges)
        }) else {
            return false;
        };
        apply(editor, change, w, cx);
        true
    }

    /// Let the workbench take a key before the focused editor does.
    pub(super) fn editor_key_handler<A: 'static>(
        &self,
        editor: &Entity<EditorState>,
        take: fn(&mut Self, &Entity<EditorState>, &mut Window, &mut Context<Self>) -> bool,
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static + use<A> {
        let (editor, owner) = (editor.clone(), cx.weak_entity());
        let sent = self.sends_key.clone();
        move |_, w, cx| {
            // The workbench cannot be asked while it sends the key itself.
            let taken = !sent.get()
                && editor.focus_handle(cx).is_focused(w)
                && owner
                    .update(cx, |app, cx| take(app, &editor, w, cx))
                    .unwrap_or(false);
            if taken {
                cx.stop_propagation();
            } else {
                cx.propagate();
            }
        }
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
        let unneeded = (!selected)
            .then(|| self.unneeded_closing(editor, &target, &rules, (&old.text, new), typed, cx))
            .flatten();
        if !surrounds && !indents && bracket.is_none() && unneeded.is_none() {
            return false;
        }
        let ranges = old.ranges();
        let old = &old.text;
        if !replaced(old, &ranges, typed, new, &carets) {
            return false;
        }
        if let Some(change) = unneeded {
            apply(editor, change, w, cx);
            return true;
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

    /// The closing bracket that the editor added, if a later one belongs to
    /// the typed bracket. "always" keeps both.
    fn unneeded_closing(
        &self,
        editor: &Entity<EditorState>,
        target: &Target,
        rules: &Rules,
        (old, new): (&str, &str),
        typed: char,
        cx: &App,
    ) -> Option<Change> {
        let [(caret, _)] = editor.read(cx).selections().try_into().ok()?;
        let mut pairs = rules.brackets.iter();
        let [_, close] = pairs.find(|[open, _]| open.strip_prefix(typed) == Some(""))?;
        let end = caret.end + close.len();
        if new.len() != old.len() + typed.len_utf8() + close.len()
            || new.get(caret.end..end) != Some(close)
            || self
                .settings
                .at(target.path.as_deref(), BRACKETS, &target.language)
                == "always"
        {
            return None;
        }
        let brackets = self.brackets.of(editor.entity_id())?.read(cx);
        brackets
            .lacks_opening(old, new, end, close)
            .then(|| Change {
                edits: vec![(caret.end..end, String::new())],
                ranges: vec![(caret, false)],
            })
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
            change.ranges[i] = (at + shift..at + shift + inside.len(), ranges[i].1);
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
                    indent_rows(model, edits, &ranges)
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
            indent_rows(model, change, ranges)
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
            indent_rows(model, edits, ranges)
        }))
    }

    pub(super) fn comments_of(&self, language: &str) -> Option<&host::CommentSyntax> {
        self.comment_syntax
            .get(language)
            .or_else(|| line_commands::comment_syntax(language))
    }

    /// Whether the editor adds the other half of a pair at every caret.
    pub(super) fn closes_pair(
        &self,
        target: &Target,
        text: &str,
        ranges: &Ranges,
        typed: &str,
    ) -> bool {
        let (_, pairs, before) = self.language_rules.pairs(&target.language);
        let comment = self
            .comments_of(&target.language)
            .and_then(|c| c.block.as_ref())
            .map(|[open, _]| open.as_str());
        let allowed = before.as_deref().unwrap_or(CLOSE_BEFORE);
        pairs.iter().any(|pair| {
            let Some(head) = pair.open.strip_suffix(typed).filter(|_| !typed.is_empty()) else {
                return false;
            };
            let mode = self
                .settings
                .at(
                    target.path.as_deref(),
                    pair_setting(pair, comment),
                    &target.language,
                )
                .as_str()
                .unwrap_or(DEFINED);
            mode != "never"
                && ranges.iter().all(|(range, _)| {
                    text[..range.start].ends_with(head)
                        && text[range.end..].chars().next().is_none_or(|next| {
                            next.is_whitespace()
                                || mode == "always"
                                || mode != "beforeWhitespace" && allowed.contains(next)
                        })
                })
        })
    }

    /// Give the editor each language's pairs, as the settings allow them.
    pub(super) fn refresh_closing_pairs(&self, cx: &mut App) {
        self.brackets.forget_rules();
        let mut languages = self
            .language_rules
            .names()
            .chain(self.modes.iter().map(String::as_str))
            .collect::<Vec<_>>();
        // Languages with the same grammar share one configuration. The last
        // one wins: an extension's, then the one the grammar is named after.
        languages.sort_by_key(|language| {
            (
                self.language_rules.is_custom(language),
                document::grammar(language) == *language,
                *language,
            )
        });
        languages.dedup();
        for language in languages {
            let comment = self
                .comments_of(language)
                .and_then(|c| c.block.as_ref())
                .map(|[open, _]| open.as_str());
            let config = closing_pairs(&self.language_rules, language, comment, |key| {
                self.settings
                    .at(None, key, language)
                    .as_str()
                    .unwrap_or(DEFINED)
                    .to_owned()
            });
            set_language_config(document::grammar(language), config, cx);
        }
    }
}

/// Backspace at carets that are all in the indentation of their line.
fn outdent(model: &Model, ranges: &Ranges) -> Option<Change> {
    let breaks = ranges
        .iter()
        .map(|(range, _)| {
            Some(Break {
                range: model.backspace(range.start)?,
                text: String::new(),
                caret: 0,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(join(breaks, false))
}

/// Tab at carets that are all on blank lines without the indentation of
/// their block. None leaves it to the editor's next tab stop.
fn blank_tab(model: &Model, strategy: Strategy, ranges: &Ranges) -> Option<Change> {
    let mut edits = Vec::new();
    for (range, _) in ranges {
        if !range.is_empty() {
            return None;
        }
        let row = model.row(range.start);
        if !edits.iter().any(|&(other, _)| other == row) {
            edits.push((row, model.blank(strategy, row)?));
        }
    }
    let breaks = edits
        .into_iter()
        .map(|(row, indent)| Break {
            range: model.span(row),
            caret: indent.len(),
            text: indent,
        })
        .collect();
    Some(join(breaks, false))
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
    indent_rows(model, edits, carets)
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
        .then(|| indent_rows(model, vec![(to, indent)], carets))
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

/// Whether typing one character over the old selections gives the new text.
/// Undo, paste and edits by others also report changes.
fn replaced(old: &str, ranges: &Ranges, typed: char, new: &str, carets: &Ranges) -> bool {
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
        (from, at) = (span.end, end);
    }
    // A closing bracket may have followed the character.
    old.get(from..).is_some_and(|rest| {
        let tail = &new[at..];
        tail == rest || ranges.len() == 1 && tail.ends_with(rest)
    })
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

fn closing_pairs(
    languages: &Languages,
    language: &str,
    comment: Option<&str>,
    setting: impl Fn(&str) -> String,
) -> LanguageConfig {
    let (brackets, pairs, before) = languages.pairs(language);
    let mut strictest = None;
    let mut closing = Vec::new();
    for pair in &pairs {
        // The editor would add the end of "(*" after that of "(".
        if pairs.iter().any(|other| {
            other.open.len() < pair.open.len()
                && pair.open.starts_with(&other.open)
                && pair.close.ends_with(&other.close)
        }) {
            continue;
        }
        let mode = setting(pair_setting(pair, comment));
        let rank = match mode.as_str() {
            "never" => continue,
            "beforeWhitespace" => 0,
            "always" => 2,
            _ => 1,
        };
        strictest = Some(strictest.map_or(rank, |other: i32| other.min(rank)));
        closing.push(
            AutoClosingPair::new(pair.open.clone(), pair.close.clone()).not_in(
                pair.not_in
                    .split_whitespace()
                    .filter_map(|name| match name {
                        "string" => Some(SyntaxContext::String),
                        "comment" => Some(SyntaxContext::Comment),
                        _ => None,
                    }),
            ),
        );
    }
    let config = LanguageConfig::default()
        .brackets(
            brackets
                .into_iter()
                .map(|[open, close]| BracketPair::new(open, close)),
        )
        .auto_closing_pairs(closing);
    match strictest {
        Some(0) => config.auto_close_before(""),
        Some(2) => config.auto_close_before((' '..='~').collect::<String>()),
        _ => config.auto_close_before(before.unwrap_or_else(|| CLOSE_BEFORE.into())),
    }
}

#[cfg(test)]
mod tests;
