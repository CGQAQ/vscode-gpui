//! VS Code keeps cursors in the order in which they came: Escape goes back to
//! the oldest one, and the search for the same text goes on after the newest.
//! GPUI scrolls to its active selection and sorts the others by their place,
//! so these commands remember where the oldest and the newest one are.
use super::*;
use cursor_motion::words::{DEFAULT_SEPARATORS, Kind, classify};
use gpui::App;
use gpui_kit::component::input::{Rope, RopeExt};
use std::{collections::HashSet, ops::Range, rc::Rc};
use view::selection_layer::Needle;

type Ranges = Vec<(Range<usize>, bool)>;
pub(super) const NEXT: &str = "editor.action.addSelectionToNextFindMatch";
const PREVIOUS: &str = "editor.action.addSelectionToPreviousFindMatch";
pub(super) const ALL: &str = "editor.action.selectHighlights";
pub(super) const ENDS: &str = "editor.action.insertCursorAtEndOfEachLineSelected";
pub(super) const ABOVE: &str = "editor.action.insertCursorAbove";
pub(super) const BELOW: &str = "editor.action.insertCursorBelow";
const SINGLE: &str = "removeSecondaryCursors";
const MOVE_NEXT: &str = "editor.action.moveSelectionToNextFindMatch";
const MOVE_PREVIOUS: &str = "editor.action.moveSelectionToPreviousFindMatch";
const CHANGE_ALL: &str = "editor.action.changeAll";
const BOTTOM: &str = "editor.action.addCursorsToBottom";
const TOP: &str = "editor.action.addCursorsToTop";
const FOCUS_NEXT: &str = "editor.action.focusNextCursor";
const FOCUS_PREVIOUS: &str = "editor.action.focusPreviousCursor";

/// Commands for a text that nobody can change. The others select what
/// somebody wants to type over.
pub(super) fn only_selects(cmd: &str) -> bool {
    is_command(cmd) && cmd != CHANGE_ALL
}

pub(super) fn is_command(cmd: &str) -> bool {
    matches!(
        cmd,
        NEXT | PREVIOUS
            | ALL
            | ENDS
            | ABOVE
            | BELOW
            | SINGLE
            | MOVE_NEXT
            | MOVE_PREVIOUS
            | CHANGE_ALL
            | BOTTOM
            | TOP
            | FOCUS_NEXT
            | FOCUS_PREVIOUS
    )
}

pub(super) fn set(
    editor: &Entity<EditorState>,
    first: (Pos, Pos),
    others: &[(Pos, Pos)],
    cx: &mut Context<Workbench>,
) {
    editor.update(cx, |state, cx| {
        let ranges = std::iter::once(&first)
            .chain(others)
            .map(|&(anchor, active)| {
                let a = anchor.byte(state.text());
                let b = active.byte(state.text());
                (a.min(b)..a.max(b), a > b)
            })
            .collect::<Vec<_>>();
        if state.selections() == ranges {
            return;
        }
        for p in [first.0, first.1] {
            state.unfold_at(
                lsp_types::Position::new(p.line as u32, p.character as u32),
                cx,
            );
        }
        state.set_selections(ranges, cx);
    });
}

pub(super) fn word(text: &str, at: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let start = text[..at].trim_end_matches(is_word).len();
    let end = text.len() - text[at..].trim_start_matches(is_word).len();
    start..end
}

/// The word at a cursor, as the setting for words has it.
fn word_of(text: &str, at: usize, separators: &str) -> Option<Range<usize>> {
    let is_word = |c: char| classify(c, separators) == Kind::Regular;
    let start = text[..at].trim_end_matches(is_word).len();
    let end = text.len() - text[at..].trim_start_matches(is_word).len();
    (start < end).then_some(start..end)
}

/// How commands compare text with the selected one.
#[derive(Clone, Debug)]
struct Rule {
    case: bool,
    /// Only whole words count between these characters.
    whole: Option<Rc<str>>,
    separators: Rc<str>,
    most: usize,
    tab: usize,
}

/// What a command left for the next one.
#[derive(Clone, Debug)]
pub(super) struct Made {
    /// As the editor gave them back.
    selections: Ranges,
    /// The places of these two in the order of the text.
    oldest: usize,
    newest: usize,
    needle: Option<Needle>,
}

impl Made {
    /// What to search for as long as nothing else changes the selections.
    pub fn needle(&self, selections: &[(Range<usize>, bool)]) -> Option<&Needle> {
        let needle = self.needle.as_ref();
        needle.filter(|_| self.selections == selections)
    }

    /// What is left of it with these selections. Another one ends the search.
    pub fn follow(&mut self, selections: &[(Range<usize>, bool)]) -> bool {
        if self.selections != selections {
            self.needle = None;
        }
        self.is_about(selections) && (selections.len() > 1 || self.needle.is_some())
    }

    /// Edits and movements keep the cursors in their order.
    pub fn is_about(&self, selections: &[(Range<usize>, bool)]) -> bool {
        self.selections.len() == selections.len()
    }

    #[cfg(feature = "smoke")]
    pub fn first(selections: Ranges, first: usize, last: usize) -> Self {
        Self {
            selections,
            oldest: first,
            newest: last,
            needle: None,
        }
    }
}

/// The selections in the order of the text.
#[derive(Clone, Debug)]
struct Cursors {
    list: Ranges,
    active: usize,
    oldest: usize,
    newest: usize,
}

impl Cursors {
    fn new(mut list: Ranges, made: Option<&Made>) -> Self {
        let active = list[0].0.start;
        let made = made.filter(|made| made.is_about(&list));
        list.sort_by_key(|(range, _)| range.start);
        let active = list.iter().position(|(range, _)| range.start == active);
        let active = active.unwrap_or(0);
        let (oldest, newest) = made.map_or((active, active), |made| (made.oldest, made.newest));
        Self {
            list,
            active,
            oldest,
            newest,
        }
    }

    /// The oldest one is the first, as when there are too many.
    fn ordered(&self) -> Ranges {
        let mut list = self.list.clone();
        let oldest = list.remove(self.oldest);
        list.insert(0, oldest);
        list
    }
}

/// The selections after a command.
#[derive(Debug)]
pub(super) struct Next {
    /// The oldest one is the first.
    list: Ranges,
    newest: Range<usize>,
    /// The one to scroll to.
    active: Range<usize>,
    needle: Option<Needle>,
}

/// The first of them has nothing selected if the others have the same text.
fn same_text(text: &str, list: &Ranges, case: bool) -> bool {
    let read = |range: &Range<usize>| match case {
        true => text[range.clone()].to_owned(),
        false => text[range.clone()].to_lowercase(),
    };
    let first = read(&list[0].0);
    list.iter()
        .all(|(range, _)| !range.is_empty() && read(range) == first)
}

/// What the oldest cursor searches for. A word is a match of its own.
fn begin(text: &str, cursors: &Cursors, rule: &Rule) -> Option<(Needle, Option<Range<usize>>)> {
    let range = &cursors.list[cursors.oldest].0;
    let word = match range.is_empty() {
        true => Some(word_of(text, range.start, &rule.separators)?),
        false => None,
    };
    // A lone cursor means the whole word whatever the find box says.
    let alone = word.is_some() && cursors.list.len() == 1;
    let needle = Needle {
        text: text[word.clone().unwrap_or(range.clone())].to_owned(),
        case: alone || rule.case,
        whole: match alone {
            true => Some(rule.separators.clone()),
            false => rule.whole.clone(),
        },
    };
    Some((needle, word))
}

/// The next match that isn't selected yet.
fn search(text: &str, cursors: &Cursors, needle: &Needle, forward: bool) -> Option<Range<usize>> {
    let from = &cursors.list[cursors.newest].0;
    let free = |hit: &Range<usize>| {
        let i = (cursors.list).partition_point(|(range, _)| range.end <= hit.start);
        let next = cursors.list.get(i);
        next.is_none_or(|(range, _)| range.start >= hit.end)
    };
    if forward {
        let after = needle.find(text, from.end..text.len());
        return after.chain(needle.find(text, 0..from.start)).find(free);
    }
    let before = needle.find(text, 0..from.start).filter(free).last();
    before.or_else(|| {
        let after = needle.find(text, from.end..text.len());
        after.filter(free).last()
    })
}

/// Add the next match, or put it in the place of the newest selection.
fn add(
    text: &str,
    cursors: &Cursors,
    cmd: &str,
    rule: &Rule,
    old: Option<&Needle>,
) -> Option<Next> {
    let (needle, word) = match old {
        Some(needle) => (needle.clone(), None),
        None => begin(text, cursors, rule)?,
    };
    let forward = matches!(cmd, NEXT | MOVE_NEXT);
    let hit = word.or_else(|| search(text, cursors, &needle, forward));
    let mut list = cursors.ordered();
    let last = &cursors.list[cursors.newest];
    let Some(hit) = hit else {
        // The match is found again, from its start to its end.
        for selection in list.iter_mut().filter(|selection| *selection == last) {
            let mut found = needle.find(text, last.0.clone());
            selection.1 &= found.next().as_ref() != Some(&last.0);
        }
        return Some(Next {
            newest: last.0.clone(),
            active: cursors.list[cursors.active].0.clone(),
            list,
            needle: Some(needle),
        });
    };
    let moves = matches!(cmd, MOVE_NEXT | MOVE_PREVIOUS);
    if moves {
        list.retain(|selection| selection != last);
    }
    // The cursor in a word becomes the word.
    let is_in = |(range, _): &(Range<usize>, bool)| {
        range.is_empty() && hit.start <= range.start && range.end <= hit.end
    };
    let place = list.iter().position(is_in);
    list.retain(|selection| !is_in(selection));
    list.insert(
        place.unwrap_or(list.len()).min(list.len()),
        (hit.clone(), false),
    );
    let is_last = moves || place.is_none() || is_in(last);
    Some(Next {
        list,
        newest: if is_last { hit.clone() } else { last.0.clone() },
        active: hit,
        needle: Some(needle),
    })
}

fn select_all(text: &str, cursors: &Cursors, rule: &Rule, old: Option<&Needle>) -> Option<Next> {
    let needle = match old {
        Some(needle) => needle.clone(),
        None => begin(text, cursors, rule)?.0,
    };
    let range = &cursors.list[cursors.oldest].0;
    // The match with the oldest cursor counts if there are too many.
    let (mut list, mut found) = (vec![], None);
    for hit in needle.find(text, 0..text.len()) {
        let is_here = hit.start <= range.end && range.start <= hit.end;
        if found.is_none() && is_here {
            found = Some(list.len());
        } else if list.len() > rule.most && (found.is_some() || hit.start > range.end) {
            break;
        }
        list.push((hit, false));
    }
    let newest = list.last()?.0.clone();
    if let Some(found) = found {
        list.swap(0, found);
    }
    Some(Next {
        active: list[0].0.clone(),
        list,
        newest,
        needle: Some(needle),
    })
}

/// A cursor or selection one line further up or down, in the same column as it
/// is shown.
fn beside(text: &Rope, (range, reversed): &(Range<usize>, bool), up: bool, tab: usize) -> Ranges {
    let step = |at: usize| {
        let from = Pos::at(text, at);
        let line = match up {
            true => from.line.saturating_sub(1),
            false => (from.line + 1).min(text.lines_len() - 1),
        };
        if line == from.line {
            return at;
        }
        let read = |line| text.slice_line(line).to_string();
        let column = cursor_motion::column_of(&read(from.line), from.character, tab);
        let character = cursor_motion::column_at(&read(line), column, tab);
        Pos { line, character }.byte(text)
    };
    let (a, b) = (step(range.start), step(range.end));
    vec![(a.min(b)..a.max(b), *reversed && a != b)]
}

fn lines(text: &Rope, cursors: &Cursors, cmd: &str, rule: &Rule) -> Next {
    let up = cmd == ABOVE;
    let mut list = vec![];
    for selection in cursors.ordered() {
        let other = beside(text, &selection, up, rule.tab);
        list.push(selection);
        list.extend(other);
    }
    let newest = beside(text, &cursors.list[cursors.newest], up, rule.tab);
    let starts = list.iter().map(|(range, _)| range);
    let edge = match up {
        true => starts.min_by_key(|range| range.start),
        false => starts.max_by_key(|range| range.start),
    };
    Next {
        active: edge.unwrap().clone(),
        newest: newest[0].0.clone(),
        list,
        needle: None,
    }
}

/// The columns of the oldest selection on every line to the edge of the text.
fn to_edge(text: &Rope, cursors: &Cursors, cmd: &str, rule: &Rule) -> Next {
    let (range, _) = &cursors.list[cursors.oldest];
    let (start, end) = (Pos::at(text, range.start), Pos::at(text, range.end));
    let line = |line: usize| {
        let at = |character| Pos { line, character }.byte(text);
        let (a, b) = (at(start.character), at(end.character));
        (a.min(b)..a.max(b), a > b)
    };
    let list: Ranges = if cmd == TOP {
        let lines = (0..=start.line).rev();
        lines.take(rule.most + 1).map(line).collect()
    } else {
        let lines = start.line..text.lines_len();
        lines.take(rule.most + 1).map(line).collect()
    };
    Next {
        active: list[0].0.clone(),
        newest: list[list.len() - 1].0.clone(),
        list,
        needle: None,
    }
}

/// A cursor at the end of each line. The last one stays where the selection
/// ends.
fn ends(text: &Rope, cursors: &Cursors, rule: &Rule) -> Option<Next> {
    let mut list = vec![];
    let mut active = None;
    for selection in cursors.ordered() {
        let (range, reversed) = &selection;
        if range.is_empty() || list.len() > rule.most {
            continue;
        }
        let (first, last) = (Pos::at(text, range.start), Pos::at(text, range.end));
        let from = list.len();
        for line in first.line..last.line {
            let end = text.line_end_offset(line);
            list.push((end..end, false));
        }
        if last.character > 0 {
            list.push((range.end..range.end, false));
        }
        // The text stays where the selection was made.
        if selection == cursors.list[cursors.active] {
            let near = if *reversed {
                list.get(from)
            } else {
                list.last()
            };
            active = near.cloned();
        }
    }
    let newest = list.last()?.0.clone();
    Some(Next {
        active: active.unwrap_or_else(|| list[0].clone()).0,
        list,
        newest,
        needle: None,
    })
}

/// Make the following cursor in the text the first one.
fn focus(cursors: &Cursors, next: bool) -> Next {
    let count = cursors.list.len();
    let to = cursors.oldest + if next { 1 } else { count - 1 };
    let mut list = cursors.list.clone();
    list.rotate_left(to % count);
    Next {
        active: list[0].0.clone(),
        newest: list[count - 1].0.clone(),
        list,
        needle: None,
    }
}

fn single(cursors: &Cursors) -> Next {
    let one = cursors.list[cursors.oldest].clone();
    Next {
        active: one.0.clone(),
        newest: one.0.clone(),
        list: vec![one],
        needle: None,
    }
}

/// None if a command has nothing to do.
fn update(
    rope: &Rope,
    text: &str,
    cursors: &Cursors,
    cmd: &str,
    rule: &Rule,
    needle: Option<&Needle>,
) -> Option<Next> {
    match cmd {
        SINGLE => Some(single(cursors)),
        FOCUS_NEXT | FOCUS_PREVIOUS => Some(focus(cursors, cmd == FOCUS_NEXT)),
        ABOVE | BELOW => Some(lines(rope, cursors, cmd, rule)),
        TOP | BOTTOM => Some(to_edge(rope, cursors, cmd, rule)),
        ENDS => ends(rope, cursors, rule),
        ALL | CHANGE_ALL => select_all(text, cursors, rule, needle),
        // Cursors with different texts select their words first.
        NEXT if needle.is_none()
            && cursors.list.len() > 1
            && !same_text(text, &cursors.list, rule.case) =>
        {
            let mut cursors = cursors.clone();
            for selection in cursors
                .list
                .iter_mut()
                .filter(|(range, _)| range.is_empty())
            {
                if let Some(word) = word_of(text, selection.0.start, &rule.separators) {
                    *selection = (word, false);
                }
            }
            Some(Next {
                newest: cursors.list[cursors.newest].0.clone(),
                active: cursors.list[cursors.active].0.clone(),
                list: cursors.ordered(),
                needle: None,
            })
        }
        _ => add(text, cursors, cmd, rule, needle),
    }
}

/// Where a command has added cursors, for a screen reader.
fn added(text: &Rope, before: &Ranges, after: &Ranges) -> Option<String> {
    const MOST: usize = 10;
    if after.len() <= before.len() {
        return None;
    }
    let before: HashSet<_> = before.iter().collect();
    let new = after.iter().filter(|cursor| !before.contains(cursor));
    let heads: Vec<_> = new
        .map(|(range, reversed)| if *reversed { range.start } else { range.end })
        .collect();
    let places = heads.iter().take(MOST).map(|&head| {
        let at = Pos::at(text, head);
        format!("line {} column {}", at.line + 1, at.character + 1)
    });
    let mut places: Vec<_> = places.collect();
    if heads.len() > MOST {
        places.push(format!("{} more", heads.len() - MOST));
    }
    let list = places.join(", ");
    Some(match heads.len() {
        1 => format!("Cursor added: {list}"),
        _ => format!("Cursors added: {list}"),
    })
}

impl Workbench {
    /// The selection that was there before the others.
    pub(super) fn oldest_selection(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> (Range<usize>, bool) {
        let made = self.echoes.made(editor.entity_id());
        let cursors = Cursors::new(editor.read(cx).selections(), made.as_ref());
        cursors.list[cursors.oldest].clone()
    }

    /// Escape cancels a drag of text, or goes back to the oldest cursor. GPUI
    /// would keep the newest.
    pub(super) fn leave_cursors(
        &mut self,
        editor: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pointer.cancel(cx) {
            return true;
        }
        let tab = self.tabs.get(self.active);
        let is_active = tab.and_then(Tab::text_editor) == Some(editor);
        let selections = editor.read(cx).selections();
        let made = self.echoes.made(editor.entity_id());
        let is_known = made.is_some_and(|made| made.is_about(&selections));
        // Lists and hovers close first.
        let is_open = self.suggest_context(cx).get("suggestWidgetVisible") == Some("true")
            || self.hover_context(window, cx).visible;
        is_active
            && selections.len() > 1
            && is_known
            && !is_open
            && self.multi_cursor(SINGLE, window, cx)
    }

    /// Escape ends a selection where its cursor is.
    pub(super) fn leave_selection(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let tab = self.tabs.get(self.active);
        let is_active = tab.and_then(Tab::text_editor) == Some(editor);
        let selections = editor.read(cx).selections();
        is_active
            && selections.iter().any(|(range, _)| !range.is_empty())
            && self.editor_command("cancelSelection", &Value::Null, false, w, cx)
    }

    /// The cursors that a command puts into an editor, and how many may be there.
    pub(super) fn next_cursors(
        &self,
        cmd: &str,
        editor: &Entity<EditorState>,
        text: &str,
        (path, language, tab): (Option<&Path>, &str, usize),
        cx: &App,
    ) -> Option<(Next, usize)> {
        let state = editor.read(cx);
        let separators = self.settings.at(path, "editor.wordSeparators", language);
        let case = self.settings.matches_case(path, language);
        let rule = Rule {
            // The find box decides about both or about none.
            whole: case.is_none().then(|| finder::whole(editor, cx)).flatten(),
            case: case.unwrap_or_else(|| finder::matches_case(editor, cx)),
            separators: separators.as_str().unwrap_or(DEFAULT_SEPARATORS).into(),
            most: self.settings.most_cursors(path, language),
            tab,
        };
        let old = state.selections();
        let made = self.echoes.made(editor.entity_id());
        let cursors = Cursors::new(old.clone(), made.as_ref());
        let needle = made.as_ref().and_then(|made| made.needle(&old));
        let next = update(state.text(), text, &cursors, cmd, &rule, needle)?;
        Some((next, rule.most))
    }

    pub(super) fn put_cursors(
        &mut self,
        editor: &Entity<EditorState>,
        next: (Next, usize),
        cx: &mut Context<Self>,
    ) {
        let (mut next, most) = next;
        let is_limited = next.list.len() > most;
        next.list.truncate(most);
        let old = editor.read(cx).selections();
        // The newest one may be one too many.
        let find =
            |range: &Range<usize>| next.list.iter().position(|selection| selection.0 == *range);
        let at = find(&next.active).or_else(|| find(&old[0].0));
        let oldest = next.list[0].0.clone();
        let active = next.list.remove(at.unwrap_or(0));
        next.list.insert(0, active);
        editor.update(cx, |state, cx| {
            if state.selections() != next.list {
                state.set_selections(next.list, cx);
            }
        });
        let selections = editor.read(cx).selections();
        if self.reader_optimized()
            && let Some(text) = added(editor.read(cx).text(), &old, &selections)
        {
            self.speak(&text, cx);
        }
        // GPUI joins those that touch each other.
        let mut sorted: Vec<_> = selections.iter().map(|(range, _)| range.clone()).collect();
        sorted.sort_by_key(|range| range.start);
        let place = |range: &Range<usize>| {
            let at = sorted.partition_point(|other| other.end < range.end);
            at.min(sorted.len() - 1)
        };
        let made = Made {
            oldest: place(&oldest),
            newest: place(&next.newest),
            selections,
            needle: next.needle,
        };
        self.echoes.keep(editor.entity_id(), made);
        if is_limited {
            self.message("info", selecting::limited(most), cx);
        }
    }

    pub(super) fn multi_cursor(
        &mut self,
        cmd: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let tab = self.tabs.get(self.active);
        let Some((doc, path)) = tab.and_then(Tab::placed_text) else {
            return false;
        };
        let (editor, text, language) = (&doc.editor, &doc.text, doc.language());
        let state = editor.read(cx);
        if !is_command(cmd) || state.is_composing() || state.value() != *text {
            return false;
        }
        let scope = (path, language, doc.indent.tab_size);
        let Some(next) = self.next_cursors(cmd, editor, text, scope, cx) else {
            return true;
        };
        let editor = editor.clone();
        self.put_cursors(&editor, next, cx);
        window.focus(&editor.focus_handle(cx), cx);
        // A command invoked by an extension may inspect its new selections
        // as soon as the native reply arrives. Publish the changes first.
        match &mut self.tabs[self.active] {
            Tab::Doc(doc) if doc.key().is_some() => {
                if doc.capture_selections(cx)
                    && let Some(host) = &self.host
                {
                    host.send(doc.selection_event("command"));
                }
            }
            Tab::Virtual(_) => self.virtual_selection(self.active, cx),
            Tab::Notebook(_) | Tab::Search(_) => self.send_selection(self.active),
            _ => {}
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_cursors_say_where_they_are() {
        let text = Rope::from("one\ntwo\nthree\n");
        let at = |offset: usize| (offset..offset, false);
        let words = |before: Ranges, after: Ranges| added(&text, &before, &after);
        assert_eq!(
            words(vec![at(0)], vec![at(0), at(4)]).as_deref(),
            Some("Cursor added: line 2 column 1")
        );
        assert_eq!(
            words(vec![at(0)], vec![at(0), at(5), (8..10, true)]).as_deref(),
            Some("Cursors added: line 2 column 2, line 3 column 1")
        );
        assert_eq!(words(vec![at(0), at(4)], vec![at(0)]), None);
        let many = (0..13).map(at).collect();
        let last = words(vec![at(0)], many).unwrap();
        assert!(last.ends_with(", 2 more"), "{last}");
    }

    /// "|" is a cursor, "<" or ">" the other end of its selection. "1" stands
    /// before the oldest one and "2" before the newest.
    fn read(marked: &str) -> (String, Cursors) {
        let (mut text, mut ends) = (String::new(), vec![]);
        let (mut oldest, mut newest, mut open) = (0, 0, None);
        for c in marked.chars() {
            match (c, open) {
                ('1', _) => oldest = ends.len(),
                ('2', _) => newest = ends.len(),
                ('<', _) => open = Some((text.len(), false)),
                ('[', _) => open = Some((text.len(), true)),
                ('|', None) => ends.push((text.len()..text.len(), false)),
                ('|' | ']', Some((start, reversed))) => {
                    ends.push((start..text.len(), reversed));
                    open = None;
                }
                _ => text.push(c),
            }
        }
        let cursors = Cursors {
            list: ends,
            active: newest,
            oldest,
            newest,
        };
        (text, cursors)
    }

    fn run(cmd: &str, marked: &str, rule: &Rule, needle: Option<&str>) -> String {
        let (text, cursors) = read(marked);
        let needle = needle.map(|text| Needle {
            text: text.to_owned(),
            case: rule.case,
            whole: None,
        });
        let next = update(
            &Rope::from(text.as_str()),
            &text,
            &cursors,
            cmd,
            rule,
            needle.as_ref(),
        );
        let Some(next) = next else {
            return "nothing".to_owned();
        };
        let mut list: Vec<_> = next.list.iter().enumerate().collect();
        list.sort_by_key(|(_, (range, _))| std::cmp::Reverse(range.start));
        let mut shown = text;
        for (at, (range, reversed)) in list {
            let (start, end) = match (range.is_empty(), reversed) {
                (true, _) => ("|", ""),
                (_, false) => ("<", "|"),
                (_, true) => ("[", "]"),
            };
            shown.insert_str(range.end, end);
            shown.insert_str(range.start, start);
            let newest = if *range == next.newest { "2" } else { "" };
            let oldest = if at == 0 { "1" } else { "" };
            shown.insert_str(range.start, &format!("{oldest}{newest}"));
        }
        shown
    }

    fn rule() -> Rule {
        Rule {
            case: true,
            whole: None,
            separators: DEFAULT_SEPARATORS.into(),
            most: 100,
            tab: 4,
        }
    }

    #[test]
    fn matches_are_added_after_the_newest_selection() {
        let go = |cmd, marked| run(cmd, marked, &rule(), Some("cat"));
        assert_eq!(go(NEXT, "cat 🙂 <cat| cat"), "cat 🙂 1<cat| 2<cat|");
        assert_eq!(go(NEXT, "cat 🙂 1<cat| 2<cat|"), "2<cat| 🙂 1<cat| <cat|");
        assert_eq!(go(PREVIOUS, "cat <cat| cat"), "2<cat| 1<cat| cat");
        assert_eq!(go(PREVIOUS, "2<cat| 1<cat| cat"), "<cat| 1<cat| 2<cat|");
        // The one that was found is passed over if it is selected already.
        assert_eq!(go(NEXT, "2<cat| 1<cat| cat"), "<cat| 1<cat| 2<cat|");
        let all = "1<cat| <cat| 2<cat|";
        assert_eq!(go(NEXT, all), all);
        assert_eq!(go(MOVE_NEXT, all), all);
        assert_eq!(go(MOVE_NEXT, "12<cat| cat cat"), "cat 12<cat| cat");
        assert_eq!(go(MOVE_PREVIOUS, "12<cat| cat cat"), "cat cat 12<cat|");
        assert_eq!(go(MOVE_NEXT, "1<cat| 2<cat| cat"), "1<cat| cat 2<cat|");
    }

    #[test]
    fn a_cursor_stands_for_its_word() {
        let go = |cmd, marked| run(cmd, marked, &rule(), None);
        assert_eq!(go(NEXT, "a 变|量_x $变量_x"), "a 12<变量_x| $变量_x");
        assert_eq!(
            go(ALL, "old O|ld Old bold Old_"),
            "old 1<Old| 2<Old| bold Old_"
        );
        assert_eq!(go(ALL, "a + | b"), "nothing");
        assert_eq!(go(MOVE_NEXT, "a b|c abc"), "a 12<bc| abc");
        // Cursors with other texts select their words first, all of them.
        assert_eq!(go(NEXT, "1a|b 2a|b ab"), "1<ab| 2<ab| ab");
        assert_eq!(go(NEXT, "1<ab| 2x|y xy"), "1<ab| 2<xy| xy");
        assert_eq!(go(NEXT, "1<ab| 2<AB| ab"), "1<ab| 2<AB| ab");
        let other = Rule {
            case: false,
            ..rule()
        };
        assert_eq!(
            run(NEXT, "1<ab| 2<AB| ab", &other, None),
            "1<ab| <AB| 2<ab|"
        );
        // The find box can ask for whole words.
        let whole = Rule {
            whole: Some(DEFAULT_SEPARATORS.into()),
            ..rule()
        };
        assert_eq!(run(ALL, "<ab| abc ab", &whole, None), "1<ab| abc 2<ab|");
        assert_eq!(go(ALL, "[ab] abc ab"), "1<ab| <ab|c 2<ab|");
    }

    #[test]
    fn a_limit_keeps_the_oldest_and_counts_one_more() {
        let few = Rule { most: 2, ..rule() };
        let (text, cursors) = read("a a a <a| a a");
        let next = select_all(&text, &cursors, &few, None).unwrap();
        assert_eq!(next.list[0], (6..7, false));
        assert!(next.list.len() > 2);
        let next = to_edge(&Rope::from("a\nb\nc\nd"), &read("|a").1, BOTTOM, &few);
        assert_eq!(next.list.len(), 3);
    }

    #[test]
    fn cursors_are_added_in_the_same_column() {
        let go = |cmd, marked| run(cmd, marked, &rule(), None);
        assert_eq!(go(BELOW, "ab|c\nabc\nabc"), "ab1|c\nab2|c\nabc");
        // The editor joins cursors in the same place.
        assert_eq!(go(BELOW, "ab1|c\nab2|c\nabc"), "ab1|c\nab||c\nab2|c");
        assert_eq!(go(ABOVE, "a12|bc\nabc"), "a2|12|bc\nabc");
        // Wide characters and tabs count as they are shown.
        assert_eq!(go(ABOVE, "\tab\n日本語|"), "\tab2|\n日本語1|");
        assert_eq!(go(BELOW, "a<bc|d\nx\nabcd"), "a1<bc|d\nx2|\nabcd");
    }

    #[test]
    fn lines_end_where_the_selection_ends() {
        let go = |cmd, marked| run(cmd, marked, &rule(), None);
        assert_eq!(go(ENDS, "a<bc\nabc\nab|c"), "abc1|\nabc|\nab2|c");
        assert_eq!(go(ENDS, "a<bc\nabc\n|abc"), "abc1|\nabc2|\nabc");
        assert_eq!(go(ENDS, "a|bc"), "nothing");
        assert_eq!(go(TOP, "abcd\nx\na<bc|d"), "a2<bc|d\nx|\na1<bc|d");
        assert_eq!(go(BOTTOM, "a<bc|d\nabcd"), "a1<bc|d\na2<bc|d");
    }

    #[test]
    fn escape_goes_back_to_the_oldest_cursor() {
        let go = |cmd, marked| run(cmd, marked, &rule(), None);
        assert_eq!(go(SINGLE, "<cat| 1<cat| 2<cat|"), "cat 12<cat| cat");
        assert_eq!(go(FOCUS_NEXT, "|a 1|b 2|c"), "|a 2|b 1|c");
        assert_eq!(go(FOCUS_NEXT, "|a |b 12|c"), "1|a |b 2|c");
        assert_eq!(go(FOCUS_PREVIOUS, "1|a |b 2|c"), "|a 2|b 1|c");
    }
}
