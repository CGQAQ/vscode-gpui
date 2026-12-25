//! The keys and commands of an editor that work in the texts of a comparison:
//! they move its cursor, select, copy and scroll.
use super::*;
use crate::workbench::cursor_motion::{
    column_select::{self, Step},
    locale_words::Rules,
};
use crate::workbench::{
    Document, clipboard, cursor_motion, editor_commands, finder, menus, multi_cursor, selecting,
};
use gpui::{Focusable, KeyDownEvent, OperatingSystem, Window};
use serde_json::Value;

pub(in crate::workbench) const COPY: &str = "editor.action.clipboardCopyAction";
const SELECT_ALL: &str = "editor.action.selectAll";
const CANCEL: &str = "cancelSelection";
const WHOLE_LINES: &str = "expandLineSelection";
/// Keys that others have only while an editor has the keyboard.
const KEYS: [(&str, &str); 7] = [
    (CANCEL, "escape"),
    (WHOLE_LINES, "cmd-l"),
    ("cursorPageUpSelect", "shift-pageup"),
    ("cursorPageDownSelect", "shift-pagedown"),
    (multi_cursor::NEXT, "cmd-d"),
    (multi_cursor::ALL, "cmd-shift-l"),
    (multi_cursor::ENDS, "alt-shift-i"),
];

/// Keys that editors have without a command.
fn cursor_keys(os: OperatingSystem) -> [(&'static str, &'static str); 2] {
    let (above, below) = match os {
        OperatingSystem::Linux => ("alt-shift-up", "alt-shift-down"),
        _ => ("cmd-alt-up", "cmd-alt-down"),
    };
    [(multi_cursor::ABOVE, above), (multi_cursor::BELOW, below)]
}

/// How far a command scrolls, in lines or in pages.
fn scrolls(id: &str) -> Option<(f32, f32)> {
    Some(match id {
        "scrollLineUp" => (-1., 0.),
        "scrollLineDown" => (1., 0.),
        "scrollPageUp" => (0., -1.),
        "scrollPageDown" => (0., 1.),
        "scrollEditorTop" => (f32::MIN / 4., 0.),
        "scrollEditorBottom" => (f32::MAX / 4., 0.),
        _ => return None,
    })
}

/// Commands that a comparison has like an editor.
fn reads(id: &str) -> bool {
    matches!(id, COPY | SELECT_ALL | CANCEL | WHOLE_LINES)
        || scrolls(id).is_some()
        || cursor_motion::handles(id)
        || multi_cursor::only_selects(id)
        || column_select::handles(id)
}

/// Whole lines from the start of each selection to the line after it.
fn whole_lines(text: &Rope, ranges: &Ranges) -> Ranges {
    let lines = ranges.iter().map(|(range, _)| {
        let row = |at| text.offset_to_point(at).row;
        let start = text.line_start_offset(row(range.start));
        (start..next_line(text, row(range.end)), false)
    });
    lines.collect()
}

impl DiffEditor {
    /// The lines that fit into the view.
    pub(super) fn page(&self) -> usize {
        let height = self.state.select.frame.get().size.height;
        ((f32::from(height) / self.state.tall()) as usize)
            .saturating_sub(1)
            .max(1)
    }

    /// Where a command puts the cursors, if it moves them.
    fn moved(&self, id: &str, args: &Value, words: Rules, cx: &App) -> Option<Ranges> {
        let side = self.state.side.get();
        let state = self.text(side)?.editor.read(cx);
        let mut reader = self.state.select.reader.borrow_mut();
        let mut next = reader.go(state, (id, args), self.page(), words, 4)?;
        // Up and Down go past the lines that are not in the list.
        let down = id.starts_with("cursorDown");
        if down || id.starts_with("cursorUp") {
            let text = state.text();
            for selection in &mut next {
                let (anchor, head) = ends(selection);
                let at = Pos::at(text, head);
                let line = self.state.past_hidden(side, at.line, down);
                if line != at.line {
                    let head = Pos { line, ..at }.byte(text);
                    *selection = joined(&(anchor..anchor), &(head..head));
                }
            }
        }
        Some(next)
    }
}

impl Workbench {
    /// Whether commands for cursors go to a text of the comparison in front. An
    /// editor inside of it has cursors of its own.
    pub(in crate::workbench) fn commands_compare(&self) -> bool {
        let types = self.groups.is_inner(self.active) && self.diff_viewer_focus().is_none();
        self.compares_in_front() && !types
    }

    /// The text there with the cursor, and its address.
    pub(in crate::workbench) fn compared_text(&self) -> Option<(&Document, &str)> {
        let diff = self.front_comparison()?;
        let side = diff.state.side.get();
        let uri = match side {
            Side::Old => &diff.original,
            Side::New => &diff.modified,
        };
        Some((diff.text(side)?, uri))
    }

    /// Run a command in the text of the comparison in front that has or had
    /// the cursor. Returns whether it means something there.
    pub(in crate::workbench) fn read_comparison(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !reads(id) || self.picker.is_some() {
            return false;
        }
        let Some(version) = self.front_comparison().map(|diff| diff.version) else {
            return false;
        };
        self.make_compared_texts(version, w, cx);
        let Some(diff) = self.comparison(version) else {
            return false;
        };
        let side = diff.state.side.get();
        if !diff.text_is_plain(side) {
            return false;
        }
        if let Some((lines, pages)) = scrolls(id) {
            let by = lines + pages * diff.page() as f32;
            self.scroll_comparison(version, by * diff.state.tall());
            cx.notify();
            return true;
        }
        if id == COPY {
            self.copy_compared(version, cx);
            return true;
        }
        let Some(doc) = diff.text(side) else {
            return false;
        };
        if multi_cursor::is_command(id) {
            let editor = doc.editor.clone();
            let scope = (
                doc.key().map(sides::subject),
                doc.language(),
                doc.indent.tab_size,
            );
            let text = editor.read(cx).value();
            if let Some(next) = self.next_cursors(id, &editor, &text, scope, cx) {
                self.put_cursors(&editor, next, cx);
            }
            let diff = self.comparison(version);
            if let Some((side, at)) = diff.and_then(|diff| diff.follow_cursor(cx)) {
                self.bring_cursor(version, side, at);
            }
            cx.notify();
            return true;
        }
        if let Some(step) = Step::parse(id) {
            if let Some(at) = diff.step_columns(side, step, cx) {
                self.bring_cursor(version, side, at);
            }
            cx.notify();
            return true;
        }
        let text = doc.editor.read(cx).text().clone();
        let before = diff.selections(side, cx);
        let next = match id {
            SELECT_ALL => vec![(0..text.len(), false)],
            WHOLE_LINES => whole_lines(&text, &before),
            // First only one of them is left, and then its cursor.
            CANCEL if before.len() > 1 => vec![self.oldest_selection(&doc.editor, cx)],
            CANCEL => {
                let head = before.first().map_or(0, |first| ends(first).1);
                let next = vec![(head..head, false)];
                if next == before {
                    return false;
                }
                next
            }
            _ => {
                let words = Rules {
                    separators: &self.compared_separators(diff),
                    segments: self.word_segments(),
                };
                match diff.moved(id, args, words, cx) {
                    Some(next) => next,
                    None => return false,
                }
            }
        };
        diff.select(side, next, cx);
        if id == SELECT_ALL {
            // The text stays where it is.
            diff.note_cursor(side, cx);
        } else if let Some((side, at)) = diff.follow_cursor(cx) {
            self.bring_cursor(version, side, at);
        }
        cx.notify();
        true
    }

    /// Show the line with the cursor.
    pub(in crate::workbench::diff) fn bring_cursor(&self, version: u64, side: Side, at: Pos) {
        let list = self.active_multi_diff().map(|page| &page.list);
        match list.filter(|list| list.comparison(version).is_some()) {
            Some(list) => list.bring(version),
            None => {
                if let Some(diff) = self.comparison(version) {
                    diff.bring(side, at);
                }
            }
        }
    }

    /// Copy what is selected in the side with the cursor, or its line.
    fn copy_compared(&self, version: u64, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let side = diff.state.side.get();
        let uri = match side {
            Side::Old => &diff.original,
            Side::New => &diff.modified,
        };
        let (path, language) = self.comparison_language(uri);
        let rules = self.clipboard(path.as_deref(), language, 4);
        let Some(doc) = diff.text(side) else { return };
        let text = doc.editor.read(cx).value();
        let ranges = diff.selections(side, cx);
        if let Some((text, origin)) = clipboard::copied(&text, &ranges, rules, false) {
            clipboard::write(&text, &origin, cx);
            let source = clipboard::colored::Source {
                text: doc.editor.read(cx).text().clone(),
                path: path.as_deref(),
                language,
                tab: 4,
            };
            let spans = diff.state.colors[side.index()].borrow().spans();
            self.color_copy(source, &ranges, Some(gpui::Task::ready(Some(spans))), cx);
        }
    }

    /// Whether Shift and the arrows select columns in the text with the cursor.
    fn compares_columns(&self) -> bool {
        self.front_comparison().is_some_and(|diff| {
            let uri = match diff.state.side.get() {
                Side::Old => &diff.original,
                Side::New => &diff.modified,
            };
            let (path, language) = self.comparison_language(uri);
            self.settings.selects_columns(path.as_deref(), language)
        })
    }

    /// Whether the keyboard is in the texts of the comparison in front.
    pub(in crate::workbench) fn reads_comparison(&self, w: &Window) -> bool {
        match self.active_multi_diff() {
            Some(page) => page.focus.is_focused(w) && page.list.in_text(),
            None => self.active_comparison().is_some() && self.focus.is_focused(w),
        }
    }

    /// Whether the keyboard is in the original side, or in the modified one.
    pub(in crate::workbench) fn compared_side(&self, w: &Window, cx: &App) -> Option<bool> {
        let diff = self.front_comparison()?;
        let right = diff.right.as_ref();
        let types = right.is_some_and(|right| right.editor.focus_handle(cx).is_focused(w));
        let is_there = (types || self.reads_comparison(w)) && !diff.state.viewer.is_open();
        is_there.then(|| diff.state.side.get() == Side::Old)
    }

    /// What is selected in the comparison in front, and whether it is in the
    /// original side.
    pub(in crate::workbench) fn compared_selection(&self, cx: &App) -> Option<(bool, bool)> {
        let diff = self.front_comparison()?;
        let side = diff.state.side.get();
        let selected = diff.selections(side, cx);
        let selects = selected.iter().any(|(range, _)| !range.is_empty());
        Some((side == Side::Old, selects))
    }

    /// The keys of an editor in a comparison. What the user or an extension
    /// bound a key to has come before.
    pub(in crate::workbench) fn comparison_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.default_prevented() || !self.reads_comparison(w) {
            return;
        }
        let os = cx.platform_info().os;
        let finds = finder::keys(os).filter(|(id, _)| finder::needs_widget(id));
        let scrolling = editor_commands::keys(os);
        let columns = selecting::COLUMN_KEYS.iter().copied();
        let columns = columns.filter(|_| self.compares_columns());
        let ids = columns
            .chain(finds)
            .chain(KEYS)
            .chain(cursor_keys(os))
            .chain(menus::text_keys(os))
            .chain(scrolling);
        let ids = ids.filter(|(_, keys)| menus::is_key(&event.keystroke, keys, os));
        for id in ids.map(|(id, _)| id).collect::<Vec<_>>() {
            let done = if finder::handles(id) {
                self.find_in_editor(id, &Value::Null, w, cx)
            } else {
                self.read_comparison(id, &Value::Null, w, cx)
            };
            if done {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
    }

    /// A command of the main menu while a comparison has the keyboard.
    pub(in crate::workbench) fn comparison_action(
        &mut self,
        copies: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = if copies { COPY } else { SELECT_ALL };
        if !self.reads_comparison(w) || !self.read_comparison(id, &Value::Null, w, cx) {
            cx.propagate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_knows_the_commands_that_only_read() {
        for id in [
            COPY,
            SELECT_ALL,
            CANCEL,
            "cursorDown",
            "cursorWordEndRightSelect",
            "cursorTop",
            "scrollLineUp",
            "expandLineSelection",
            multi_cursor::NEXT,
            multi_cursor::BELOW,
            "cursorColumnSelectPageDown",
        ] {
            assert!(reads(id), "{id}");
        }
        for id in [
            "undo",
            "deleteLeft",
            "editor.action.changeAll",
            "tab",
            "editor.action.clipboardCutAction",
            "quick",
        ] {
            assert!(!reads(id), "{id}");
        }
    }

    #[test]
    fn whole_lines_grow_downward() {
        let text = Rope::from("one\ntwo\nthree");
        let once = whole_lines(&text, &vec![(1..1, false)]);
        assert_eq!(once, [(0..4, false)]);
        assert_eq!(whole_lines(&text, &once), [(0..8, false)]);
        let last = whole_lines(&text, &vec![(9..10, true)]);
        assert_eq!(last, [(8..13, false)]);
        assert_eq!(whole_lines(&text, &last), last);
        let more = cursor_keys(OperatingSystem::Linux);
        assert!(KEYS.iter().chain(&more).all(|(id, _)| reads(id)));
    }

    #[test]
    fn every_key_of_the_cursor_has_its_command() {
        for (os, key, wanted) in [
            (
                gpui::OperatingSystem::Windows,
                "shift-down",
                "cursorDownSelect",
            ),
            (gpui::OperatingSystem::Windows, "ctrl-c", COPY),
            (gpui::OperatingSystem::Windows, "ctrl-a", SELECT_ALL),
            (gpui::OperatingSystem::Windows, "ctrl-end", "cursorBottom"),
            (gpui::OperatingSystem::Mac, "cmd-c", COPY),
            (gpui::OperatingSystem::Mac, "cmd-down", "cursorBottom"),
            (
                gpui::OperatingSystem::Linux,
                "shift-home",
                "cursorHomeSelect",
            ),
        ] {
            let key = gpui::Keystroke::parse_with_os(key, os).unwrap();
            let keys = menus::text_keys(os).filter(|(_, keys)| menus::is_key(&key, keys, os));
            let ids: Vec<_> = keys.map(|(id, _)| id).filter(|id| reads(id)).collect();
            assert_eq!(ids, [wanted]);
        }
    }
}
