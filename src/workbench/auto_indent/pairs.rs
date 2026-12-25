//! Brackets and quotes that close themselves at every cursor. The rules are
//! those of the cursor operations in VS Code.
use super::*;
use crate::pattern::Pattern;
use document::Tracked;
use gpui::{App, EntityId, EntityInputHandler, Global, WeakEntity};
use gpui_kit::component::input::Rope;
use std::collections::HashMap;

const OVERTYPE: &str = "editor.autoClosingOvertype";
const DELETE: &str = "editor.autoClosingDelete";
const ALWAYS: &str = "always";
const NEVER: &str = "never";

/// How much of the text that reaches an editor a person typed. The rest closes
/// a pair. Whoever asks what was typed gets to see only this part.
#[derive(Default)]
struct Typed(Option<usize>);
impl Global for Typed {}

/// What a person typed of a text that reached the editor.
pub(in crate::workbench) fn typed_part<'a>(text: &'a str, cx: &mut App) -> &'a str {
    let typed = cx.default_global::<Typed>().0.take();
    typed.and_then(|length| text.get(..length)).unwrap_or(text)
}

fn is_char(text: &str, c: char) -> bool {
    text.strip_prefix(c) == Some("")
}

/// Closing characters that the editor added at all of its cursors at once.
#[derive(Clone, Debug, PartialEq)]
struct Added {
    closers: Vec<Range<usize>>,
    /// The same with the opening characters.
    pairs: Vec<Range<usize>>,
}

/// The closing characters that count as added by the editor. They leave this
/// list with the last cursor that leaves the pair.
#[derive(Clone, Debug, Default, PartialEq)]
struct Closers(Vec<Added>);

impl Closers {
    /// Characters of these lengths are now before and after each cursor.
    fn add(&mut self, carets: &Ranges, open: usize, close: usize) {
        let from = |before: usize| {
            carets
                .iter()
                .map(|(caret, _)| caret.start - before..caret.start + close)
                .collect()
        };
        self.0.push(Added {
            closers: from(0),
            pairs: from(open),
        });
    }

    fn follow(&mut self, edits: &Tracked) {
        for added in &mut self.0 {
            for range in added.closers.iter_mut().chain(&mut added.pairs) {
                *range = edits.mark(range);
            }
        }
    }

    /// Forget what a cursor has left, and what no longer fits on a line.
    fn check(&mut self, text: &Rope, carets: &Ranges) {
        let mut carets = carets.iter().map(|(range, _)| range).collect::<Vec<_>>();
        carets.sort_by_key(|range| range.start);
        self.0.retain_mut(|added| {
            added.pairs.sort_by_key(|pair| pair.start);
            let one_line = |pair: &Range<usize>| {
                pair.end <= text.len() && !text.slice(pair.clone()).chars().any(|c| c == '\n')
            };
            let holds = |(caret, pair): (&&Range<usize>, &Range<usize>)| {
                pair.start < caret.start && caret.end < pair.end
            };
            carets.len() <= added.pairs.len()
                && added.pairs.iter().all(one_line)
                && carets.iter().zip(&added.pairs).all(holds)
        });
    }

    fn all(&self) -> impl Iterator<Item = &Range<usize>> {
        self.0.iter().flat_map(|added| &added.closers)
    }
}

/// The closing characters in one editor and the text they are in.
struct Open {
    editor: WeakEntity<EditorState>,
    closers: Closers,
    text: Rope,
    /// Texts that the editor still has to report.
    ahead: Vec<Rope>,
}

#[derive(Default)]
struct Memory(HashMap<EntityId, Open>);
impl Global for Memory {}

/// Follow an edit that led to the current text.
pub(in crate::workbench) fn follow(
    editor: &Entity<EditorState>,
    edits: &Tracked,
    is_reported: bool,
    cx: &mut App,
) {
    let text = editor.read(cx).text().clone();
    let all = &mut cx.default_global::<Memory>().0;
    let Some(open) = all.get_mut(&editor.entity_id()) else {
        return;
    };
    if open.text.len().checked_add_signed(edits.growth()) == Some(text.len()) {
        open.closers.follow(edits);
        if !is_reported {
            open.ahead.push(text.clone());
        }
        open.text = text;
    } else {
        // Something else happened in between.
        all.remove(&editor.entity_id());
    }
}

/// Whether an edit has been followed before the editor reported it.
pub(in crate::workbench) fn is_followed(
    editor: &Entity<EditorState>,
    text: &Rope,
    cx: &mut App,
) -> bool {
    let all = &mut cx.default_global::<Memory>().0;
    let ahead = all.get_mut(&editor.entity_id()).and_then(|open| {
        let is_it = |ahead: &Rope| ahead.len() == text.len() && ahead == text;
        let at = open.ahead.iter().position(is_it)?;
        Some(open.ahead.drain(..=at))
    });
    ahead.is_some()
}

/// Nobody knows how the text of an editor changed.
pub(in crate::workbench) fn forget(editor: &Entity<EditorState>, cx: &mut App) {
    cx.default_global::<Memory>().0.remove(&editor.entity_id());
}

/// Call this when the cursors of an editor have moved.
pub(in crate::workbench) fn check(editor: &Entity<EditorState>, cx: &mut App) {
    let id = editor.entity_id();
    if !cx.default_global::<Memory>().0.contains_key(&id) {
        return;
    }
    let state = editor.read(cx);
    let (text, carets) = (state.text().clone(), state.selections());
    let all = &mut cx.default_global::<Memory>().0;
    let is_empty = all.get_mut(&id).is_some_and(|open| {
        // Otherwise the report of an edit is still to come.
        if open.text.len() == text.len() && open.text == text {
            open.closers.check(&text, &carets);
        }
        open.closers.0.is_empty()
    });
    if is_empty {
        all.remove(&id);
    }
}

/// The closing characters around the cursors of an editor.
fn closers(editor: &Entity<EditorState>, cx: &mut App) -> Closers {
    check(editor, cx);
    let text = editor.read(cx).text().clone();
    let open = cx.default_global::<Memory>().0.get(&editor.entity_id());
    open.filter(|open| open.text.len() == text.len() && open.text == text)
        .map(|open| open.closers.clone())
        .unwrap_or_default()
}

/// The last characters that the editor added behind its cursors.
pub(super) fn added_after(
    editor: &Entity<EditorState>,
    carets: &Ranges,
    cx: &mut App,
) -> Option<usize> {
    let closers = closers(editor, cx);
    let added = closers.0.last()?;
    let is_added = |(caret, _): &(Range<usize>, bool)| {
        added
            .closers
            .iter()
            .find(|closer| closer.start == caret.start)
    };
    let lengths = carets.iter().map(|caret| is_added(caret).map(Range::len));
    lengths.reduce(|a, b| a.filter(|_| a == b)).flatten()
}

/// Insert the same text at every cursor, as typing does: what a person typed,
/// and what goes behind the cursors.
fn insert(
    editor: &Entity<EditorState>,
    typed: &str,
    close: &str,
    w: &mut Window,
    cx: &mut App,
) -> Ranges {
    let state = editor.read(cx);
    let before = (state.text().clone(), state.selections());
    let mut order = (0..before.1.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| before.1[i].0.start);
    let length = typed.len() + close.len();
    let edits = order.iter().map(|&i| (before.1[i].0.clone(), length));
    let edits = Tracked::new(edits);
    let mut carets = before.1.clone();
    let mut shift = 0;
    for i in order {
        let old = &before.1[i].0;
        let at = old.start.strict_add_signed(shift) + typed.len();
        carets[i] = (at..at, false);
        shift += length as isize - old.len() as isize;
    }
    if close.is_empty() {
        editor.update(cx, |state, cx| {
            state.replace_text_in_range(None, typed, w, cx);
        });
    } else {
        cx.set_global(Typed(Some(typed.len())));
        editor.update(cx, |state, cx| {
            // A pair is a step of its own to undo.
            state.set_selections(before.1.clone(), cx);
            state.replace_text_in_range(None, &format!("{typed}{close}"), w, cx);
            state.set_selections(carets.clone(), cx);
        });
        cx.set_global(Typed(None));
    }
    let grown = before.0.len().checked_add_signed(edits.growth());
    if grown == Some(editor.read(cx).text().len()) {
        if !close.is_empty() {
            tracked::remember(editor, before, carets.clone(), cx);
        }
        tracked::note(editor, edits, cx);
    }
    carets
}

/// How the pairs of a language behave in one document.
struct Pairing<'a> {
    rules: &'a Rules,
    /// What starts a block comment.
    comment: Option<&'a str>,
    separators: &'a str,
    setting: &'a dyn Fn(&'static str) -> &'a str,
}

impl Rules {
    /// Whether a character can complete the start of a pair, or is its end.
    fn has_half(&self, c: char) -> bool {
        let is_half = |pair: &host::ClosingPair| pair.open.ends_with(c) || is_char(&pair.close, c);
        self.pairs.iter().any(is_half)
    }
}

impl Pairing<'_> {
    /// Whether a character is typed over the same one behind every cursor.
    fn types_over(&self, text: &str, carets: &Ranges, typed: char, closers: &Closers) -> bool {
        let mode = (self.setting)(OVERTYPE);
        let is_closer = |pair: &host::ClosingPair| is_char(&pair.close, typed);
        mode != NEVER
            && self.rules.pairs.iter().any(is_closer)
            && carets.iter().all(|(range, _)| {
                let at = range.start;
                range.is_empty()
                    && text[at..].starts_with(typed)
                    && !(is_quote(typed) && text[..at].ends_with('\\'))
                    && (mode == ALWAYS || closers.all().any(|closer| closer.contains(&at)))
            })
    }

    /// Both characters around every cursor, if they are pairs to delete.
    fn deleted(&self, text: &str, carets: &Ranges, closers: &Closers) -> Option<Vec<Range<usize>>> {
        let mode = (self.setting)(DELETE);
        if mode == NEVER {
            return None;
        }
        let pair_at = |(range, _): &(Range<usize>, bool)| {
            let at = range.start;
            let open = text[..at].chars().next_back()?;
            let close = text[at..].chars().next()?;
            let pairs = &self.rules.pairs;
            let is_pair =
                |pair: &host::ClosingPair| is_char(&pair.open, open) && is_char(&pair.close, close);
            let kind = if is_quote(open) { QUOTES } else { BRACKETS };
            (range.is_empty()
                && pairs.iter().any(is_pair)
                && (self.setting)(kind) != NEVER
                && (mode == ALWAYS || closers.all().any(|closer| closer.start == at)))
            .then(|| at - open.len_utf8()..at + close.len_utf8())
        };
        carets.iter().map(pair_at).collect()
    }

    /// What closes the character that is typed at every cursor: how long the
    /// opening characters are, and the closing ones.
    fn closing(
        &self,
        source: &Source,
        carets: &Ranges,
        typed: char,
        is_unmatched: impl Fn(usize, &str) -> bool,
    ) -> Option<(usize, String)> {
        let (text, pairs) = (source.text, &self.rules.pairs);
        let opens = |pair: &&host::ClosingPair| {
            pair.open.strip_suffix(typed).is_some_and(|head| {
                let is_there = |(range, _): &(Range<usize>, bool)| {
                    range.is_empty() && text[..range.start].ends_with(head)
                };
                !pair.close.is_empty()
                    && carets.iter().all(is_there)
                    && fits_line(pair, text, carets, typed)
            })
        };
        let longest = |pair: &&host::ClosingPair| pair.open.len();
        let pair = pairs.iter().rev().filter(opens).max_by_key(longest)?;
        let kind = pair_setting(pair, self.comment);
        let mode = (self.setting)(kind);
        if mode == NEVER {
            return None;
        }
        // After "(*", the end of "(" is there already.
        let within = |other: &&host::ClosingPair| {
            pair.open.len() > typed.len_utf8()
                && other.open != pair.open
                && pair.open.contains(&other.open)
                && pair.close.ends_with(&other.close)
        };
        let within = pairs.iter().filter(within).max_by_key(longest);
        let within = within.map_or("", |other| other.close.as_str());
        let mut is_within = true;
        for (range, _) in carets {
            let at = range.start;
            let (before, after) = (&text[..at], &text[at..]);
            is_within &= after.starts_with(within);
            if let Some(next) = after.chars().next().filter(|next| *next != '\n') {
                let starts = |part: &str| !part.is_empty() && after.starts_with(part);
                let is_closer = pairs.iter().any(|pair| starts(&pair.close))
                    && !pairs.iter().any(|pair| starts(&pair.open));
                if !is_closer && !self.may_precede(kind, mode, next) {
                    return None;
                }
            }
            if kind == BRACKETS && mode != ALWAYS && is_unmatched(at, &pair.open) {
                return None;
            }
            // Text like "don't" is no reason for another quote.
            if matches!(typed, '\'' | '"') && is_char(&pair.open, typed) && mode != ALWAYS {
                let is_word = |c: char| !c.is_whitespace() && !self.separators.contains(c);
                if before.chars().next_back().is_some_and(is_word) {
                    return None;
                }
            }
            if !pair.not_in.is_empty() {
                let place = source.place(at).map(Literal::name);
                if pair
                    .not_in
                    .split_whitespace()
                    .any(|name| place == Some(name))
                    || is_quote(typed) && source.ends_quote(at, typed)
                {
                    return None;
                }
            }
        }
        let close = pair.close.strip_suffix(within).filter(|_| is_within);
        let close = close.unwrap_or(&pair.close).to_owned();
        Some((pair.open.len(), close))
    }

    /// Whether a new pair may be in front of a character.
    fn may_precede(&self, kind: &str, mode: &str, next: char) -> bool {
        match mode {
            ALWAYS => true,
            "beforeWhitespace" => matches!(next, ' ' | '\t'),
            _ => match &self.rules.before {
                Some(before) => before.contains(next),
                None => {
                    next.is_whitespace()
                        || CLOSE_BEFORE.contains(next)
                        || kind != QUOTES && is_quote(next)
                }
            },
        }
    }
}

/// Whether the lines up to every cursor have what the pair needs there.
fn fits_line(pair: &host::ClosingPair, text: &str, carets: &Ranges, typed: char) -> bool {
    let Some([source, flags]) = &pair.before else {
        return true;
    };
    let Some(pattern) = Pattern::new(source, flags) else {
        return false;
    };
    carets.iter().all(|(range, _)| {
        let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
        pattern.test(&format!("{}{typed}", &text[start..range.start]))
    })
}

impl Workbench {
    fn with_pairing<T>(
        &self,
        target: &Target,
        rules: &Rules,
        run: impl FnOnce(&Pairing) -> T,
    ) -> T {
        let get = |key: &'static str| {
            let value = self
                .settings
                .at(target.path.as_deref(), key, &target.language);
            value.as_str().unwrap_or_default()
        };
        let comments = self.comments_of(&target.language);
        let comment = comments.and_then(|comments| comments.block.as_ref());
        let separators = match get("editor.wordSeparators") {
            "" => cursor_motion::words::DEFAULT_SEPARATORS,
            separators => separators,
        };
        run(&Pairing {
            rules,
            comment: comment.map(|[open, _]| open.as_str()),
            separators,
            setting: &get,
        })
    }

    /// Whether typing this text can add or skip the other half of a pair.
    pub(in crate::workbench) fn is_half_of_pair(
        &self,
        editor: &Entity<EditorState>,
        typed: &str,
    ) -> bool {
        let mut chars = typed.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return false;
        };
        self.typing_target(editor)
            .is_some_and(|target| self.language_rules.get(&target.language).has_half(c))
    }

    /// Type one half of a pair: add the other half at every cursor, or move
    /// over it if it is there. False leaves the character to the editor.
    pub(in crate::workbench) fn type_pair(
        &mut self,
        editor: &Entity<EditorState>,
        typed: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut chars = typed.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return false;
        };
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return false;
        }
        let Some(target) = self.typing_target(editor) else {
            return false;
        };
        let rules = self.language_rules.get(&target.language);
        let carets = state.selections();
        if !rules.has_half(c) || carets.iter().any(|(range, _)| !range.is_empty()) {
            return false;
        }
        let text = state.value();
        let closers = closers(editor, cx);
        let source = Source {
            text: &text,
            language: &target.language,
            comments: self.comments_of(&target.language),
            tree: OnceCell::new(),
        };
        let brackets = self.brackets.of(editor.entity_id()).map(|all| all.read(cx));
        let is_unmatched = |at: usize, open: &str| {
            let mut pairs = rules.brackets.iter();
            let close = pairs.find(|[other, _]| other == open).map(|pair| &pair[1]);
            close
                .zip(brackets)
                .is_some_and(|(close, brackets)| brackets.lacks_opening(&text, at, close))
        };
        let (over, closing) = self.with_pairing(&target, &rules, |pairing| {
            let over = pairing.types_over(&text, &carets, c, &closers);
            let closing = || pairing.closing(&source, &carets, c, is_unmatched);
            (over, (!over).then(closing).flatten())
        });
        if over {
            let next = |(range, _): &(Range<usize>, bool)| {
                let at = range.start + typed.len();
                (at..at, false)
            };
            let carets = carets.iter().map(next).collect();
            editor.update(cx, |state, cx| state.set_selections(carets, cx));
            return true;
        }
        let Some((open, close)) = closing else {
            return false;
        };
        let carets = if open > typed.len() {
            // Undoing once keeps an opening like "/**". One like "begin" can
            // change the indentation of its line.
            let before = document::Before::editor(editor.read(cx));
            editor.update(cx, |state, cx| state.set_selections(carets, cx));
            insert(editor, typed, "", w, cx);
            let opened = editor.read(cx).value();
            self.after_typing(editor, &before, &opened, c, w, cx);
            insert(editor, "", &close, w, cx)
        } else {
            insert(editor, typed, &close, w, cx)
        };
        let text = editor.read(cx).text().clone();
        let first = || Open {
            editor: editor.downgrade(),
            closers: Closers::default(),
            ahead: vec![text.clone()],
            text,
        };
        let all = &mut cx.default_global::<Memory>().0;
        all.retain(|_, open| open.editor.is_upgradable());
        let known = all.entry(editor.entity_id()).or_insert_with(first);
        known.closers.add(&carets, open, close.len());
        true
    }

    /// Type text that is no half of a pair.
    pub(in crate::workbench) fn type_plain(
        &self,
        editor: &Entity<EditorState>,
        typed: &str,
        w: &mut Window,
        cx: &mut App,
    ) {
        insert(editor, typed, "", w, cx);
    }

    /// Both halves of the pairs around the cursors, if deleting the first one
    /// takes the other along.
    pub(in crate::workbench) fn pairs_to_delete(
        &self,
        editor: &Entity<EditorState>,
        carets: &Ranges,
        cx: &mut App,
    ) -> Option<Vec<Range<usize>>> {
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return None;
        }
        let target = self.typing_target(editor)?;
        let rules = self.language_rules.get(&target.language);
        let text = state.value();
        let closers = closers(editor, cx);
        self.with_pairing(&target, &rules, |pairing| {
            pairing.deleted(&text, carets, &closers)
        })
    }
}

#[cfg(test)]
mod tests;
