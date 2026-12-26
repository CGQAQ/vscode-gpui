//! Copying, cutting and pasting in editors. The clipboard keeps more than the
//! text: whether it is a whole line, what each cursor had, and if the parts
//! are columns.
use super::*;
use cursor_motion::columns;
use editor_commands::{Change, Ranges, apply, edits};
use gpui::{App, ClipboardItem, Div, WeakEntity};
use gpui_kit::component::input::{Copy, Cut, Paste};
use std::ops::Range;
use view::pointer::Pointer;

pub(super) mod colored;
pub(super) mod files;
mod html;
pub(super) mod selected;
mod web;
pub(crate) use html::put_html;

const MARK: &str = "code-gpui-copy:";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rules {
    /// Without a selection, copy and cut whole lines.
    lines: bool,
    /// Lines go to as many cursors, and columns stay columns.
    spread: bool,
    /// Pasted text replaces what follows the cursor.
    over: bool,
    tab_size: usize,
}

impl Workbench {
    pub(super) fn clipboard(&self, path: Option<&Path>, language: &str, tab_size: usize) -> Rules {
        let get = |key| self.settings.at(path, key, language);
        Rules {
            lines: get("editor.emptySelectionClipboard") != false,
            spread: get("editor.multiCursorPaste") != "full",
            over: self.typing.overtype && get("editor.overtypeOnPaste") != false,
            tab_size,
        }
    }
}

/// Linux programs get plain text only, and no other system has a clipboard for
/// what is selected.
pub(super) fn hides(id: &str, cx: &App) -> bool {
    (id == colored::COPY && html::stamp(cx).is_none())
        || (id == selected::PASTE && !selected::exists(cx))
}

impl Rules {
    pub(super) fn copies_lines(self) -> bool {
        self.lines
    }
}

/// Where the text on the clipboard comes from.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Origin {
    /// The name of data that extensions added to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// How many bytes each cursor had.
    parts: Vec<usize>,
    line: bool,
    block: bool,
}

/// Text to paste.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Text {
    pub text: String,
    /// What each cursor had.
    pub each: Vec<String>,
    /// The line of one cursor without a selection.
    pub line: bool,
    /// Parts of lines that were below each other.
    pub block: bool,
}

impl Text {
    pub(super) fn arguments(&self) -> Value {
        json!({"text": self.text, "pasteOnNewLine": self.line, "mode": null, "isBlock": self.block,
            "multicursorText": (!self.each.is_empty()).then_some(&self.each)})
    }
}

/// The selected text, and the lines of cursors without a selection.
pub(super) fn copied(
    text: &str,
    ranges: &Ranges,
    rules: Rules,
    block: bool,
) -> Option<(String, Origin)> {
    let mut sorted = ranges.iter().map(|(range, _)| range).collect::<Vec<_>>();
    sorted.sort_unstable_by_key(|range| (range.start, range.end));
    let mut parts = Vec::new();
    let mut last = None;
    for range in sorted {
        let line = edits::line(text, range.start);
        if !range.is_empty() {
            parts.push(text[range.clone()].to_owned());
        } else if rules.lines && last != Some(line.start) {
            parts.push(format!("{}\n", &text[line.clone()]));
        }
        last = Some(line.start);
    }
    if parts.is_empty() {
        return None;
    }
    let origin = Origin {
        id: None,
        line: matches!(ranges.as_slice(), [(range, _)] if range.is_empty()),
        block: block && parts.len() > 1,
        parts: match parts.as_slice() {
            [_] => vec![],
            parts => parts.iter().map(String::len).collect(),
        },
    };
    Some((parts.join("\n"), origin))
}

/// Without the selected text, or without the lines that were copied.
pub(super) fn cut(text: &str, ranges: &Ranges, rules: Rules) -> Change {
    if rules.lines {
        edits::cut(text, ranges)
    } else {
        edits::delete(ranges.iter().map(|(range, _)| range.clone()).collect())
    }
}

/// Insert text at every cursor. Text copied from as many places goes back one
/// piece per cursor, and a copied whole line goes above the caret's line.
pub(super) fn pasted(text: &str, ranges: &Ranges, new: &Text, rules: Rules) -> Change {
    let count = ranges.len();
    let lines = new.text.strip_suffix('\n').unwrap_or(&new.text);
    let lines = lines.split('\n').collect::<Vec<_>>();
    if let ([(range, _)], true, true) = (ranges.as_slice(), new.block, rules.spread) {
        let lines = new.text.split('\n').collect::<Vec<_>>();
        return block(text, range, &lines, rules);
    }
    let is_own = count > 1 && new.each.len() == count;
    let is_line =
        !is_own && new.line && new.text.find('\n') == Some(new.text.len().wrapping_sub(1));
    let is_spread = count > 1 && !is_line && rules.spread && lines.len() == count;
    let mut order = (0..count).collect::<Vec<_>>();
    order.sort_by_key(|&i| ranges[i].0.start);
    let mut spans = vec![(0..0, String::new()); count];
    let mut inside = vec![0; count];
    for (place, i) in order.into_iter().enumerate() {
        let mut range = ranges[i].0.clone();
        let piece = if is_own {
            new.each[place].as_str()
        } else if is_spread {
            lines[place]
        } else {
            &new.text
        };
        if is_line && range.is_empty() {
            let start = edits::line(text, range.start).start;
            inside[i] = range.start - start;
            range = start..start;
        }
        spans[i] = (range, piece.to_owned());
    }
    if rules.over && !is_line {
        edits::overtype(text, &mut spans);
    }
    let mut change = edits::insert(spans, true);
    for ((range, _), inside) in change.ranges.iter_mut().zip(inside) {
        *range = range.start + inside..range.end + inside;
    }
    change
}

/// The first line goes to the selection and the others below it. All of them
/// become as wide as the widest, so that text behind them stays in line.
fn block(text: &str, range: &Range<usize>, lines: &[&str], rules: Rules) -> Change {
    let tab = rules.tab_size;
    let first = edits::line(text, range.start).start;
    let column = columns::visible(&text[first..range.start], tab);
    let margin = " ".repeat(column);
    let width = |line: &str| columns::visible(&format!("{margin}{line}"), tab);
    let widest = lines.iter().map(|line| width(line)).max().unwrap_or(column);
    let fill = |line: &str| format!("{line}{}", " ".repeat(widest - width(line)));
    let mut spans: Vec<(Range<usize>, String)> = vec![(range.clone(), fill(lines[0]))];
    let mut row = edits::line(text, range.end);
    for (i, line) in lines.iter().enumerate().skip(1) {
        if row.end == text.len() {
            // Below the last line of the file.
            let rest = lines[i..]
                .iter()
                .map(|line| format!("\n{margin}{}", fill(line)));
            let rest = rest.collect::<String>();
            match spans.last_mut() {
                Some((last, text)) if last.end == row.end => text.push_str(&rest),
                _ => spans.push((row.end..row.end, rest)),
            }
            break;
        }
        row = edits::line(text, row.end + 1);
        let (at, reached) = columns::offset(&text[row.clone()], column, tab);
        let at = row.start + at;
        let gap = match at == row.end {
            true => column.saturating_sub(reached),
            false => 0,
        };
        spans.push((at..at, " ".repeat(gap) + &fill(line)));
    }
    if rules.over {
        edits::overtype(text, &mut spans);
    }
    let mut change = edits::insert(spans, true);
    change.ranges = change.ranges.pop().into_iter().collect();
    change
}

/// What desktop checks use in place of the clipboard of the user.
#[cfg(feature = "smoke")]
#[derive(Default)]
struct Fake {
    item: Option<ClipboardItem>,
    copies: u64,
    /// The text with its looks.
    page: Option<String>,
    /// What a page of the web would find.
    data: Option<Vec<u8>>,
}

#[cfg(feature = "smoke")]
impl gpui::Global for Fake {}

pub(crate) fn put(item: ClipboardItem, cx: &mut App) {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        let fake = cx.default_global::<Fake>();
        fake.item = Some(item);
        fake.copies += 1;
        fake.page = None;
        fake.data = None;
        return;
    }
    cx.write_to_clipboard(item);
}

pub(crate) fn get(cx: &App) -> Option<ClipboardItem> {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return cx.try_global::<Fake>()?.item.clone();
    }
    cx.read_from_clipboard()
}

/// The text component goes to the clipboard of the user for everything that
/// nobody here took. Desktop checks must never do that.
pub(super) fn end_check(editor: &Entity<EditorState>, w: &Window, cx: &mut App) {
    if services::smoke_test() && editor.focus_handle(cx).is_focused(w) {
        cx.stop_propagation();
    }
}

/// What a program gets that can show colors.
#[cfg(feature = "smoke")]
pub(super) fn page(cx: &App) -> Option<String> {
    cx.try_global::<Fake>()?.page.clone()
}

/// Keep only what another program would put there.
#[cfg(feature = "smoke")]
pub(super) fn from_elsewhere(cx: &mut App) {
    let fake = cx.default_global::<Fake>();
    let text = fake.item.take().and_then(|item| item.text());
    fake.item = text.map(ClipboardItem::new_string);
}

pub(super) fn write(text: &str, origin: &Origin, cx: &mut App) {
    let note = web::Note::new(text, origin);
    // Other programs on Windows expect these line breaks.
    let text = match cfg!(windows) {
        true => text.replace('\n', "\r\n"),
        false => text.to_owned(),
    };
    let origin = serde_json::to_string(origin).unwrap_or_default();
    put(
        ClipboardItem::new_string_with_metadata(text, format!("{MARK}{origin}")),
        cx,
    );
    if let Some(note) = note {
        web::add(&note, cx);
    }
}

pub(super) fn origin_of(item: &ClipboardItem) -> Origin {
    let stored = item.metadata().and_then(|text| text.strip_prefix(MARK));
    let mut origin = stored
        .and_then(|text| serde_json::from_str::<Origin>(text).ok())
        .unwrap_or_default();
    let is_name = |id: &String| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    origin.id = origin.id.filter(is_name);
    origin
}

/// The text on the clipboard for an editor with these settings.
pub(super) fn read(rules: Rules, cx: &App) -> Option<Text> {
    let item = get(cx)?;
    let mut new = text_of(&item)?;
    let is_own = item.metadata().is_some_and(|text| text.starts_with(MARK));
    if let Some(note) = (!is_own).then(|| web::read(cx)).flatten() {
        note.tell(&mut new);
    }
    new.line &= rules.lines;
    Some(new)
}

/// The text of an item with line breaks like an editor has.
pub(super) fn text_of(item: &ClipboardItem) -> Option<Text> {
    let text = item.text().filter(|text| !text.is_empty())?;
    let text = text.replace("\r\n", "\n");
    let origin = origin_of(item);
    Some(Text {
        each: split(&text, &origin.parts),
        line: origin.line,
        block: origin.block,
        text,
    })
}

/// The parts of a joined text, or none if their lengths do not fit.
fn split(text: &str, parts: &[usize]) -> Vec<String> {
    let mut found = Vec::new();
    let mut from = 0usize;
    for &length in parts {
        let end = from.saturating_add(length);
        let Some(part) = text.get(from..end) else {
            return vec![];
        };
        found.push(part.to_owned());
        let is_last = found.len() == parts.len();
        if if is_last {
            end != text.len()
        } else {
            text.as_bytes().get(end) != Some(&b'\n')
        } {
            return vec![];
        }
        from = end + 1;
    }
    found
}

/// Copying and pasting in an editor that is not a tab: a cell or a window.
pub(super) fn actions(
    parent: Div,
    owner: WeakEntity<Workbench>,
    editor: &Entity<EditorState>,
    pointer: &Pointer,
    rules: Rules,
) -> Div {
    let this = owner.clone();
    let copy = {
        let (editor, pointer) = (editor.clone(), pointer.clone());
        move |cuts: bool, w: &mut Window, cx: &mut App| {
            // A view inside of this text has its own.
            if !editor.focus_handle(cx).is_focused(w) {
                return;
            }
            // An extension can remove the text itself, or add something to
            // what is copied from a cell.
            let target = editor.entity_id();
            if cuts {
                let taken = owner.update(cx, |app, cx| app.extension_cut(target, w, cx));
                if taken.is_ok_and(|taken| taken) {
                    return cx.stop_propagation();
                }
            }
            let done = owner.update(cx, |app, cx| app.copy_from_editor(target, cuts, w, cx));
            if done.is_ok_and(|done| done) {
                return;
            }
            let state = editor.read(cx);
            let (text, ranges) = (state.value(), state.selections());
            let block = pointer.made_columns(&editor, cx);
            let Some((new, origin)) = copied(&text, &ranges, rules, block) else {
                return end_check(&editor, w, cx);
            };
            write(&new, &origin, cx);
            let _ = owner.update(cx, |app, cx| app.color_copied(&editor, &ranges, cx));
            if cuts && is_open(&editor, cx) {
                apply(&editor, cut(&text, &ranges, rules), w, cx);
                reveal(&editor, cx);
            }
            cx.stop_propagation();
        }
    };
    let (cut, editor) = (copy.clone(), editor.clone());
    parent
        .capture_action(move |_: &Copy, w, cx| copy(false, w, cx))
        .capture_action(move |_: &Cut, w, cx| cut(true, w, cx))
        .capture_action(move |_: &Paste, w, cx| {
            if !editor.focus_handle(cx).is_focused(w) {
                return;
            }
            let target = editor.entity_id();
            let sent = this.update(cx, |app, cx| app.automatic_paste(target, w, cx));
            if sent.is_ok_and(|sent| sent) {
                return cx.stop_propagation();
            }
            if let Some(new) = read(rules, cx).filter(|_| is_open(&editor, cx)) {
                let done = this.update(cx, |app, cx| app.paste_into(&editor, &new, w, cx));
                if done.is_ok_and(|done| done) {
                    return cx.stop_propagation();
                }
                let state = editor.read(cx);
                let (text, ranges) = (state.value(), state.selections());
                apply(&editor, pasted(&text, &ranges, &new, rules), w, cx);
                reveal(&editor, cx);
                cx.stop_propagation();
            }
            end_check(&editor, w, cx);
        })
}

fn is_open(editor: &Entity<EditorState>, cx: &App) -> bool {
    let state = editor.read(cx);
    state.is_editable() && !state.is_composing()
}

fn reveal(editor: &Entity<EditorState>, cx: &mut App) {
    let state = editor.read(cx);
    let at = Pos::at(state.text(), state.cursor());
    Workbench::reveal_editor(editor, at, at, 0, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Not a tab: its width differs from what most tests use.
    const RULES: Rules = Rules {
        lines: true,
        spread: true,
        over: false,
        tab_size: 4,
    };

    fn parse(marked: &str) -> (String, Ranges) {
        let (mut text, mut ranges, mut start) = (String::new(), vec![], None);
        for c in marked.chars() {
            match c {
                '|' => ranges.push((text.len()..text.len(), false)),
                '[' => start = Some(text.len()),
                ']' => ranges.push((start.take().unwrap()..text.len(), false)),
                c => text.push(c),
            }
        }
        (text, ranges)
    }

    fn show(text: &str, change: Change) -> String {
        let (mut text, ranges) = change.apply(text);
        for (range, _) in ranges.iter().rev() {
            assert!(range.is_empty());
            text.insert(range.start, '|');
        }
        text
    }

    #[test]
    fn copies_selections_and_lines_and_knows_the_parts_again() {
        let copy = |marked: &str, rules| {
            let (text, ranges) = parse(marked);
            let (text, origin) = copied(&text, &ranges, rules, false)?;
            let mark = format!("{MARK}{}", serde_json::to_string(&origin).unwrap());
            let item = ClipboardItem::new_string_with_metadata(text.replace('\n', "\r\n"), mark);
            let text = text_of(&item).unwrap();
            Some((text.text, text.each.join("/"), text.line))
        };
        let same = |text: &str, each: &str, line| Some((text.into(), each.into(), line));
        assert_eq!(copy("a[bc]d", RULES), same("bc", "", false));
        assert_eq!(copy("ab|c\nd", RULES), same("abc\n", "", true));
        assert_eq!(copy("a\nb|", RULES), same("b\n", "", true));
        assert_eq!(
            copy("[a]b\n[c\nd]", RULES),
            same("a\nc\nd", "a/c\nd", false)
        );
        assert_eq!(copy("|a|b\n[c]", RULES), same("ab\n\nc", "ab\n/c", false));
        assert_eq!(copy("a|b|", RULES), same("ab\n", "", false));
        let none = Rules {
            lines: false,
            ..RULES
        };
        assert_eq!(copy("a|b", none), None);
        assert_eq!(copy("a|b\n[c]", none), same("c", "", false));
        assert_eq!(split("a\nb", &[1, 2]), [""; 0]);
        assert_eq!(split("a-b", &[1, 1]), [""; 0]);
        assert_eq!(split("é", &[1]), [""; 0]);
        assert_eq!(
            origin_of(&ClipboardItem::new_string("a".into())),
            Origin::default()
        );
    }

    #[test]
    fn cuts_lines_only_if_the_setting_allows() {
        let run = |marked: &str, rules| {
            let (text, ranges) = parse(marked);
            show(&text, cut(&text, &ranges, rules))
        };
        assert_eq!(run("a\nb|c\nd", RULES), "a\n|d");
        assert_eq!(run("a\nb|c", RULES), "a|");
        let none = Rules {
            lines: false,
            ..RULES
        };
        assert_eq!(run("a|b\n[c]d", none), "a|b\n|d");
    }

    #[test]
    fn pastes_spread_over_cursors_and_whole_lines_go_above() {
        let run = |marked: &str, new: &str, each: &[&str], line, rules| {
            let (text, ranges) = parse(marked);
            let new = Text {
                text: new.into(),
                each: each.iter().map(|part| part.to_string()).collect(),
                line,
                block: false,
            };
            show(&text, pasted(&text, &ranges, &new, rules))
        };
        assert_eq!(run("a|b", "x\ny", &[], false, RULES), "ax\ny|b");
        assert_eq!(run("a|b|", "x\ny\n", &[], false, RULES), "ax|by|");
        assert_eq!(run("a|b|", "x\ny", &["1", "2"], false, RULES), "a1|b2|");
        assert_eq!(run("a|b|", "xy", &[], false, RULES), "axy|bxy|");
        assert_eq!(run("a\nb|c", "x\n", &[], true, RULES), "a\nx\nb|c");
        assert_eq!(run("a[b]c", "x\n", &[], true, RULES), "ax\n|c");
        assert_eq!(run("a|", "x\ny\n", &[], true, RULES), "ax\ny\n|");
        let full = Rules {
            spread: false,
            ..RULES
        };
        assert_eq!(run("a|b|", "x\ny", &[], false, full), "ax\ny|bx\ny|");
        assert_eq!(run("a|b|", "x\ny", &["x", "y"], false, full), "ax|by|");
    }

    #[test]
    fn columns_go_below_each_other() {
        let run = |marked: &str, new: &str, rules| {
            let (text, ranges) = parse(marked);
            let new = Text {
                text: new.into(),
                block: true,
                ..Default::default()
            };
            show(&text, pasted(&text, &ranges, &new, rules))
        };
        assert_eq!(run("a|b\ncd\ne", "1\n23\n4", RULES), "a1 b\nc23d\ne4 |");
        // Short lines and the end of the file.
        assert_eq!(run("abc|\n\nd", "1\n2", RULES), "abc1\n   2|\nd");
        assert_eq!(run("ab|", "1\n2\n3", RULES), "ab1\n  2\n  3|");
        assert_eq!(run("ab|\nc", "1\n2\n3", RULES), "ab1\nc 2\n  3|");
        // A tab is as wide as it looks.
        assert_eq!(run("\ta|b\n    cd", "1\n2", RULES), "\ta1b\n    c2|d");
        assert_eq!(run("a[b]c\nde", "1\n2", RULES), "a1c\nd2|e");
        let over = Rules {
            over: true,
            ..RULES
        };
        assert_eq!(run("a|bc\nde", "1\n2", over), "a1c\nd2|");
        let full = Rules {
            spread: false,
            ..RULES
        };
        assert_eq!(run("a|b", "1\n2", full), "a1\n2|b");
    }
}
