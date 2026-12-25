//! The text of the results: what a search writes into it, what a person
//! changes and how to walk through the matches.
use super::*;
use document::Tracked;

pub(in crate::workbench) const REMOVE: &str = "search.searchEditor.action.deleteFileResults";
pub(in crate::workbench) const ALL: &str = "selectAllSearchEditorMatches";
/// Only for tests of extensions: nothing is left to save.
pub(in crate::workbench) const CLEAN: &str = "cleanSearchEditorState";

/// The next match after a place, or the last one before it, around the ends.
fn step(marks: &[Range<usize>], from: usize, back: bool) -> Option<&Range<usize>> {
    if back {
        let count = marks.partition_point(|mark| mark.start < from);
        return marks[..count].last().or(marks.last());
    }
    let after = marks.partition_point(|mark| mark.start <= from);
    marks.get(after).or(marks.first())
}

/// The lines from the name of a file to the next one, around a selection.
fn block(text: &str, selection: &Range<usize>) -> Range<usize> {
    let line = |at: usize| text[..at].rfind('\n').map_or(0, |at| at + 1);
    let next = |at: usize| text[at..].find('\n').map_or(text.len(), |len| at + len + 1);
    let is_name = |at: usize| !text[at..].starts_with([' ', '\n']) && at < text.len();
    let mut start = line(selection.start);
    let mut end = next(start);
    while end < text.len() && !is_name(end) {
        end = next(end);
    }
    while start > 0 && !is_name(start) {
        start = line(start - 1);
    }
    start..end.max(next(selection.end))
}

/// The blocks around several selections, without a part that is there twice.
fn blocks(text: &str, selections: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut found: Vec<_> = selections.map(|range| block(text, &range)).collect();
    found.sort_by_key(|range| range.start);
    let mut blocks: Vec<Range<usize>> = vec![];
    for range in found {
        match blocks.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => blocks.push(range),
        }
    }
    blocks
}

/// The editor scrolls sideways to the start of a match. Show all of it.
fn show_whole(editor: &Entity<EditorState>, mark: Range<usize>, w: &Window) {
    const GAP: gpui::Pixels = gpui::px(30.);
    let editor = editor.clone();
    let shift = move |cx: &mut gpui::App| {
        editor.update(cx, |state, cx| {
            let area = state.input_bounds();
            let Some(found) = state.range_to_bounds(&mark) else {
                return;
            };
            let beyond = found.right() + GAP - area.right();
            let beyond = beyond.min(found.left() - area.left() - GAP * 2.);
            if beyond > gpui::px(0.) {
                let mut offset = state.scroll_offset();
                offset.x -= beyond;
                state.set_scroll_offset(offset, cx);
            }
        });
    };
    // The first frame draws the line, which may have been out of sight.
    w.on_next_frame(|w, _| w.on_next_frame(move |_, cx| shift(cx)));
}

impl Workbench {
    /// Write what a search has found, as one step for Undo.
    pub(super) fn show_results(
        &mut self,
        id: u64,
        text: String,
        marks: Vec<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.search_editor_index(id) else {
            return;
        };
        if self.peek.is_some() && self.active == ix {
            self.close_peek(w, cx);
        }
        let Tab::Search(page) = &mut self.tabs[ix] else {
            return;
        };
        let focus = std::mem::take(&mut page.to_results) && !marks.is_empty();
        let resets = std::mem::take(&mut page.resets);
        if page.doc.text != text {
            page.filling = true;
            self.edit_for_extension(ix, &text, &[], Some(tracked::Keep::Offset), w, cx);
            self.changed(ix, w, cx);
        }
        let Tab::Search(page) = &mut self.tabs[ix] else {
            return;
        };
        page.filling = false;
        page.marks = Rc::new(marks);
        page.dirty = page.path().is_some();
        if resets {
            page.doc.editor.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.set_scroll_y_f64(0., cx);
            });
        }
        if page.dirty {
            self.keep_preview(ix, cx);
            self.auto_save(ix, saving::Reason::Delay, w, cx);
        }
        if focus {
            self.focus_found(id, w, cx);
        }
        self.title(w);
        cx.notify();
    }

    /// The text changed. Marks stay with their matches, and what a person
    /// types can be saved.
    pub(in crate::workbench) fn results_edited(&mut self, ix: usize, edits: &Tracked) {
        let Some(Tab::Search(page)) = self.tabs.get_mut(ix) else {
            return;
        };
        // Extensions learn from the tab whether something is not saved.
        page.doc.saved.text = page.doc.text.clone();
        page.doc.saved.crlf = page.doc.crlf;
        if page.filling {
            return;
        }
        page.dirty = true;
        Rc::make_mut(&mut page.marks).retain_mut(|mark| {
            let was_empty = mark.start == mark.end;
            *mark = edits.mark(mark);
            was_empty || mark.start < mark.end
        });
    }

    /// Go to the next match if a Search Editor is in front.
    pub(in crate::workbench) fn step_search_editor(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Search(page)) = self.tabs.get(self.active) else {
            return false;
        };
        let editor = page.doc.editor.clone();
        let from = editor.read(cx).selected_range().start;
        let Some(mark) = step(&page.marks, from, back).cloned() else {
            return true;
        };
        let text = page.doc.text.clone();
        editor.update(cx, |state, cx| state.set_selected_range(mark.clone(), cx));
        finder::reveal(&editor, &mark, cx);
        if !text[mark.clone()].contains('\n') {
            show_whole(&editor, mark.clone(), w);
        }
        w.focus(&editor.focus_handle(cx), cx);
        let lines = text[..mark.start].rsplit('\n');
        let line = &text[mark.start - lines.clone().next().map_or(0, str::len)..];
        let line = line.split('\n').next().unwrap_or_default();
        let file = lines
            .skip(1)
            .find(|line| !line.starts_with(' ') && !line.is_empty());
        let file = file.unwrap_or_default().trim_end_matches(':');
        let found = &text[mark];
        self.announce(format!("Matched {found} at {line} in file {file}"), cx);
        true
    }

    pub(super) fn select_all_matches(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Search(page)) = self.tabs.get(self.active) else {
            return;
        };
        let limit = self.settings.most_cursors(page.path(), LANGUAGE);
        // One more than allowed shows the message about the limit.
        let marks = page.marks.iter().take(limit + 1);
        let marks: Vec<_> = marks.map(|mark| (mark.clone(), false)).collect();
        let editor = &page.doc.editor;
        editor.update(cx, |state, cx| state.set_selections(marks, cx));
        w.focus(&editor.focus_handle(cx), cx);
    }

    /// Take the results of the files with a cursor out of the text.
    pub(super) fn delete_file_results(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            return;
        };
        let (editor, text) = (page.doc.editor.clone(), page.doc.text.clone());
        let selections = editor.read(cx).selections().into_iter();
        let blocks = blocks(&text, selections.map(|(range, _)| range));
        let mut next = String::with_capacity(text.len());
        let mut from = 0;
        let mut cursors = vec![];
        for block in &blocks {
            next.push_str(&text[from..block.start]);
            cursors.push((next.len()..next.len(), false));
            from = block.end;
        }
        next.push_str(&text[from..]);
        if next.len() < text.len() {
            let edits = Tracked::new(blocks.into_iter().map(|block| (block, 0)));
            self.edit_text(
                &editor,
                &edits,
                &next,
                cursors,
                tracked::Keep::Reveal,
                w,
                cx,
            );
            self.changed(ix, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_around_the_ends() {
        let marks = [2..4, 8..9, 20..25];
        let at = |from, back| step(&marks, from, back).unwrap().start;
        assert_eq!([at(0, false), at(2, false), at(20, false)], [2, 8, 2]);
        assert_eq!([at(0, true), at(2, true), at(21, true)], [20, 20, 20]);
        assert_eq!(at(20, true), 8);
        assert_eq!(step(&[], 0, false), None);
    }

    #[test]
    fn a_block_reaches_to_the_next_file() {
        let text = "2 results - 2 files\n\na.txt:\n  1: x\n\n  9: x\n\nb.txt:\n  2: x\n";
        let find = |part| text.find(part).unwrap();
        let (a, b) = (find("a.txt"), find("b.txt"));
        let at = |at| block(text, &(at..at));
        assert_eq!([at(a), at(find("9")), at(b - 1)], [a..b, a..b, a..b]);
        assert_eq!(at(0), 0..a);
        assert_eq!([at(b), at(text.len())], [b..text.len(), b..text.len()]);
        assert_eq!(block(text, &(find("1: x")..b + 1)), a..find("  2: x"));

        let several = |places: &[usize]| blocks(text, places.iter().map(|at| *at..*at));
        assert_eq!(several(&[b, 0]), [0..a, b..text.len()]);
        let whole = a..text.len();
        assert_eq!(several(&[b, a + 2, b + 8]), [whole]);
        let nothing = 0..0;
        assert_eq!(blocks("", std::iter::once(0..0)), [nothing]);
    }
}
