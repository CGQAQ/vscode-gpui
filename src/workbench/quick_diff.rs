//! The small comparison below changed lines: what they were, and what they are
//! now. It belongs to a pane and takes rows of its editor, as the quick diff
//! of Code - OSS does.
use super::*;
use document::Tracked;
use gpui::{App, Bounds, Hsla, Pixels, rgba};
use gpui_kit::component::input::{
    LineDecoration, LineDecorationCollection, LineDecorationProvider, TextDecoration,
    TextDecorationCollection,
};
use scm_gutter::Mark;
use std::{cell::Cell, ops::Range, rc::Rc};

mod inline;
pub(super) use inline::{Inline, Side, lines};

pub(super) const NEXT: &str = "editor.action.dirtydiff.next";
pub(super) const PREVIOUS: &str = "editor.action.dirtydiff.previous";
pub(super) const CLOSE: &str = "closeQuickDiff";
pub(super) const FOCUS: &str = "toggleQuickDiffWidgetFocus";
/// These work while there is a comparison.
pub(crate) const KEYS: [(&str, &str); 3] = [
    (CLOSE, "escape"),
    (CLOSE, "shift-escape"),
    (FOCUS, "cmd-k f2"),
];

pub(crate) fn handles(id: &str) -> bool {
    matches!(id, NEXT | PREVIOUS) || needs_view(id)
}

/// Commands that mean nothing without a comparison.
pub(super) fn needs_view(id: &str) -> bool {
    matches!(id, CLOSE | FOCUS)
}

/// The heights of the parts, from the height of a line.
pub(super) struct Heights {
    /// It points at the lines above.
    pub arrow: f32,
    pub title: f32,
}

impl Heights {
    pub fn new(line: f32) -> Self {
        Self {
            arrow: (line / 3.).round(),
            title: (line * 1.2).ceil(),
        }
    }

    /// How many lines of text fit into some rows.
    fn body(&self, rows: usize, line: f32) -> f32 {
        // Without the borders around the title and below the text.
        ((rows as f32 * line - self.arrow - self.title - 3.) / line).max(0.)
    }
}

/// The text of both versions, read-only.
pub(super) struct Body {
    pub editor: Entity<EditorState>,
    pub inline: Rc<Inline>,
    bands: LineDecorationCollection,
    parts: TextDecorationCollection,
}

pub(super) struct QuickDiff {
    /// The pane that makes room.
    tab: String,
    path: PathBuf,
    pub language: String,
    /// Which comparison of the file this shows.
    serial: u64,
    /// The change and its place among all of them.
    pub mark: Mark,
    pub index: usize,
    pub count: usize,
    pub label: SharedString,
    /// The rows that the editor leaves empty.
    pub rows: usize,
    pub body: Body,
    /// Scroll the editor so that all rows can be seen.
    pub reveal: Rc<Cell<bool>>,
    /// Where it was drawn last.
    pub area: Rc<Cell<Bounds<Pixels>>>,
}

impl QuickDiff {
    pub fn title(&self) -> String {
        let changes = if self.count == 1 { "change" } else { "changes" };
        let place = format!("{} of {} {changes}", self.index + 1, self.count);
        if self.label.is_empty() {
            place
        } else {
            format!("{} - {place}", self.label)
        }
    }

    pub fn file(&self) -> &Path {
        &self.path
    }
}

/// The change at a line, or else the next one in a direction.
fn closest(marks: &[Mark], line: usize, previous: bool) -> Option<usize> {
    let last = marks.len().checked_sub(1)?;
    Some(if previous {
        let at = marks.iter().rposition(|mark| mark.first() <= line);
        at.unwrap_or(last)
    } else {
        let at = marks.iter().position(|mark| mark.line >= line);
        at.unwrap_or(0)
    })
}

/// The change that is nearest to one that was shown.
fn nearest(marks: &[Mark], shown: &Mark) -> Option<usize> {
    let distance = |mark: &Mark| {
        let after = mark.first().saturating_sub(shown.line);
        after.max(shown.first().saturating_sub(mark.line))
    };
    (0..marks.len()).min_by_key(|&ix| {
        let mark = &marks[ix];
        (distance(mark), mark.first().abs_diff(shown.first()))
    })
}

fn rotated(index: usize, count: usize, previous: bool) -> usize {
    (index + if previous { count - 1 } else { 1 }) % count
}

/// How many rows a change needs, in an editor that shows some lines.
fn rows(mark: &Mark, visible: f32) -> usize {
    let wanted = mark.new.len() + mark.old.len() + 8;
    wanted.min((visible / 3.) as usize).max(1)
}

/// The first line to show, so that a change is in the middle, or at the top
/// if it is too long.
fn centered(change: &Range<usize>, visible: f32) -> f32 {
    let start = change.start.saturating_sub(1) as f32;
    let height = change.end as f32 + 1. - start;
    (start - ((visible - height) / 2.).max(0.)).max(0.)
}

/// The text after a change has been undone.
fn reverted(before: &str, after: &str, mark: &Mark) -> String {
    let (old, mut new) = (lines(before), lines(after));
    let end = mark.new.end.min(new.len());
    let place = mark.new.start.min(end)..end;
    let original = mark.old.start.min(old.len())..mark.old.end.min(old.len());
    new.splice(place, old[original].iter().copied());
    new.join("\n")
}

/// One translucent color on top of another one.
fn over(above: u32, below: u32) -> Hsla {
    let (a, b) = (rgba(above), rgba(below));
    let rest = b.a * (1. - a.a);
    let mix = |x: f32, y: f32| (x * a.a + y * rest) / (a.a + rest).max(f32::EPSILON);
    gpui::Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: a.a + rest,
    }
    .into()
}

/// The colors of a line and of what has changed in it.
fn colors(side: Side, cx: &App) -> (u32, u32) {
    if side == Side::Removed {
        let red = 0xff000033;
        (
            theme::ink(cx, "diffEditor.removedLineBackground", red, red),
            theme::ink(cx, "diffEditor.removedTextBackground", red, red),
        )
    } else {
        let green = 0x9bb95533;
        (
            theme::ink(cx, "diffEditor.insertedLineBackground", green, green),
            theme::ink(
                cx,
                "diffEditor.insertedTextBackground",
                0x9ccc2c33,
                0x9ccc2c40,
            ),
        )
    }
}

struct Bands {
    inline: Rc<Inline>,
    /// Of changed lines, and of those with no counterpart.
    added: [Hsla; 2],
    removed: [Hsla; 2],
}

impl LineDecorationProvider for Bands {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let last = self.inline.rows.len();
        (rows.start..rows.end.min(last))
            .filter_map(|ix| {
                let row = self.inline.rows[ix];
                let colors = match row.side {
                    Side::Both => return None,
                    Side::Added => self.added,
                    Side::Removed => self.removed,
                };
                Some(LineDecoration::new(ix).with_background(colors[usize::from(row.whole)]))
            })
            .collect()
    }
}

impl Body {
    fn new(doc: &Document, w: &mut Window, cx: &mut App) -> Self {
        let inline = Rc::new(Inline::default());
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(document::highlighter(doc.language()))
                .indent_guides(false)
                .auto_close(false)
                .soft_wrap(false)
                .tab_size(doc.indent.editor());
            state.set_readonly(true, cx);
            state
        });
        let bands = Body::bands(&inline, cx);
        let (bands, parts) = editor.update(cx, |state, cx| {
            (
                state.create_line_decorations_collection(bands, cx),
                state.create_decorations_collection(vec![], cx),
            )
        });
        Self {
            editor,
            inline,
            bands,
            parts,
        }
    }

    fn bands(inline: &Rc<Inline>, cx: &App) -> Rc<Bands> {
        let shades = |side| {
            let (line, part) = colors(side, cx);
            [rgba(line).into(), over(part, line)]
        };
        Rc::new(Bands {
            inline: inline.clone(),
            added: shades(Side::Added),
            removed: shades(Side::Removed),
        })
    }

    fn paint(&mut self, cx: &mut App) {
        let bands = Self::bands(&self.inline, cx);
        self.bands.set_provider(bands, cx);
        let parts = self.inline.parts.iter().map(|(range, side)| {
            let style = gpui::HighlightStyle {
                background_color: Some(rgba(colors(*side, cx).1).into()),
                ..Default::default()
            };
            TextDecoration::new(range.clone(), style)
        });
        let parts = parts.collect::<Vec<_>>();
        self.parts.set(parts, cx);
    }

    /// Show a change in the middle of some lines.
    fn show(
        &mut self,
        inline: Inline,
        change: usize,
        visible: f32,
        line: f32,
        w: &mut Window,
        cx: &mut App,
    ) {
        if inline.text != self.inline.text {
            self.editor.update(cx, |state, cx| {
                state.set_value(inline.text.clone(), w, cx);
            });
        }
        self.inline = Rc::new(inline);
        self.paint(cx);
        let Some((rows, removed)) = self.inline.changes.get(change).cloned() else {
            return;
        };
        let at = Pos {
            line: (rows.start + removed).min(rows.end.saturating_sub(1)),
            character: 0,
        };
        let top = centered(&rows, visible) * line;
        self.editor.update(cx, |state, cx| {
            let at = at.byte(state.text());
            state.set_selections(vec![(at..at, false)], cx);
            state.set_scroll_y_f64(-f64::from(top), cx);
        });
    }
}

impl Workbench {
    fn quick_pane(&self) -> Option<usize> {
        let quick = self.quick_diff.as_ref()?;
        self.tabs.iter().position(|tab| tab.tab_id() == quick.tab)
    }

    /// The editor that makes room for the comparison.
    pub(super) fn quick_diff_host(&self) -> Option<&Entity<EditorState>> {
        self.tabs.get(self.quick_pane()?)?.editor()
    }

    /// The line above the comparison in an editor, and how many rows it takes.
    pub(super) fn quick_diff_rows(&self, editor: &Entity<EditorState>) -> Option<(usize, usize)> {
        let quick = self.quick_diff.as_ref()?;
        (self.quick_diff_host()? == editor).then_some((quick.mark.line, quick.rows))
    }

    /// The numbers of the lines in the text of a comparison.
    pub(super) fn compared_lines(&self, editor: &Entity<EditorState>) -> Option<Rc<Inline>> {
        let body = &self.quick_diff.as_ref()?.body;
        (body.editor == *editor).then(|| body.inline.clone())
    }

    /// Clicks on the comparison are not for the text and the margin under it.
    pub(super) fn is_on_quick_diff(&self, at: gpui::Point<Pixels>) -> bool {
        let quick = self.quick_diff.as_ref();
        quick.is_some_and(|quick| quick.area.get().contains(&at))
    }

    pub(super) fn is_in_quick_diff(&self, w: &Window, cx: &App) -> bool {
        self.quick_diff
            .as_ref()
            .is_some_and(|quick| quick.body.editor.focus_handle(cx).is_focused(w))
    }

    /// Commands for the text around the comparison must not change it from
    /// inside, where the cursor is somewhere else.
    pub(super) fn quick_diff_refuses(&self, id: &str, w: &Window, cx: &App) -> bool {
        self.is_in_quick_diff(w, cx)
            && (line_commands::is_command(id)
                || editor_commands::handles(id)
                || multi_cursor::is_command(id)
                || indentation::handles(id)
                || folding::is_command(id)
                || matches!(
                    id,
                    "hover"
                        | "definition"
                        | "declaration"
                        | "typeDefinition"
                        | "implementation"
                        | "references"
                        | "renameSymbol"
                        | "codeAction"
                        | "complete"
                        | "signature"
                        | "inline.trigger"
                        | "format"
                        | "formatSelection"
                        | "formatChanges"
                        | "expandSelection"
                        | "shrinkSelection"
                ))
    }

    pub(super) fn quick_diff_context(&self) -> impl Iterator<Item = (&'static str, bool)> {
        [("dirtyDiffVisible", self.quick_diff.is_some())].into_iter()
    }

    /// How many changes the current editor marks.
    pub(super) fn marked_changes(&self) -> usize {
        let path = self.tabs.get(self.active).and_then(|tab| match tab {
            Tab::Doc(_) | Tab::Linked(_) => tab.path(),
            _ => None,
        });
        path.and_then(|path| self.gutters.of(path))
            .map_or(0, |session| session.marks.len())
    }

    pub(super) fn quick_diff_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            CLOSE => self.close_quick_diff(w, cx),
            FOCUS => {
                let inside = self.is_in_quick_diff(w, cx);
                let Some(quick) = &self.quick_diff else {
                    return;
                };
                if inside {
                    self.focus_quick_host(w, cx);
                } else {
                    w.focus(&quick.body.editor.focus_handle(cx), cx);
                }
                cx.notify();
            }
            _ => self.step_quick_diff(id == PREVIOUS, w, cx),
        }
    }

    /// Show the change at the cursor, or the one after or before the change
    /// that is shown.
    pub(super) fn step_quick_diff(
        &mut self,
        previous: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.quick_pane().zip(self.quick_diff.as_ref());
        if let Some((pane, quick)) = shown.filter(|(pane, _)| *pane == self.active) {
            let count = self.quick_marks(pane).map_or(0, |marks| marks.len());
            // Nothing else to go to.
            if count > 1 {
                let index = rotated(quick.index.min(count - 1), count, previous);
                self.show_mark(pane, index, w, cx);
            }
            return;
        }
        let ix = self.active;
        let (Some(marks), Some(editor)) = (
            self.quick_marks(ix),
            self.tabs.get(ix).and_then(Tab::editor),
        ) else {
            return;
        };
        let state = editor.read(cx);
        let line = Pos::at(state.text(), state.cursor()).line;
        if let Some(index) = closest(&marks, line, previous) {
            self.show_mark(ix, index, w, cx);
        }
    }

    /// A click beside the text opens the change of that line, or closes it.
    pub(super) fn click_change(
        &mut self,
        editor: &Entity<EditorState>,
        line: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self
            .tabs
            .iter()
            .position(|tab| tab.editor() == Some(editor))
        else {
            return;
        };
        let Some(marks) = self.quick_marks(ix) else {
            return;
        };
        let Some(index) = marks.iter().position(|mark| mark.covers(line)) else {
            return;
        };
        let shown = self.quick_diff.as_ref();
        if self.quick_pane() == Some(ix) && shown.is_some_and(|quick| quick.index == index) {
            self.close_quick_diff(w, cx);
        } else {
            self.show_mark(ix, index, w, cx);
        }
    }

    /// The marks of a pane, if its file has a version to compare with.
    fn quick_marks(&self, ix: usize) -> Option<Rc<[Mark]>> {
        let tab = self.tabs.get(ix)?;
        if !matches!(tab, Tab::Doc(_) | Tab::Linked(_)) {
            return None;
        }
        let session = self.gutters.of(tab.path()?)?;
        session.original.as_ref()?;
        Some(session.marks.clone())
    }

    /// Open a change and go to its last line.
    fn show_mark(&mut self, ix: usize, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        if !self.show_change(ix, index, w, cx) {
            return;
        }
        let quick = self.quick_diff.as_ref().unwrap();
        quick.reveal.set(true);
        let at = Pos {
            line: quick.mark.line,
            character: 0,
        };
        let signal = signals::Signal::of_change(&quick.mark.old, &quick.mark.new);
        self.set_selection(ix, at, at, cx);
        self.focus_quick_host(w, cx);
        self.signal(signal, cx);
    }

    /// Fill the comparison. It stays where it is while the text around it is
    /// edited.
    fn show_change(
        &mut self,
        ix: usize,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(ix) else {
            return false;
        };
        let (Some(path), Some(editor), Some(doc)) = (
            tab.path().map(Path::to_owned),
            tab.editor(),
            self.model_index(ix).and_then(|ix| self.tabs[ix].doc()),
        ) else {
            return false;
        };
        let Some(session) = self.gutters.of(&path) else {
            return false;
        };
        let (Some(original), Some(mark)) =
            (session.original.clone(), session.marks.get(index).cloned())
        else {
            return false;
        };
        let changes: Vec<_> = session
            .marks
            .iter()
            .map(|mark| (mark.old.clone(), mark.new.clone()))
            .collect();
        let inline = Inline::new(&original, session.text(), &changes);
        let line = self.metrics(Some(&path), doc.language()).height;
        let height = f32::from(editor.read(cx).input_bounds().size.height);
        let rows = rows(&mark, height / line);
        let language = doc.language().to_owned();
        let (serial, label) = (session.serial, session.label.clone());
        let id = tab.tab_id();
        let old = self.quick_diff.take().filter(|quick| quick.tab == id);
        let (mut body, reveal, area) = match old {
            Some(old) => (old.body, old.reveal, old.area),
            None => (Body::new(doc, w, cx), Rc::default(), Rc::default()),
        };
        body.show(
            inline,
            index,
            Heights::new(line).body(rows, line),
            line,
            w,
            cx,
        );
        self.close_peek(w, cx);
        self.close_test_peek_in(ix, w, cx);
        self.quick_diff = Some(QuickDiff {
            tab: id,
            path,
            language,
            serial,
            mark,
            index,
            count: changes.len(),
            label,
            rows,
            body,
            reveal,
            area,
        });
        cx.notify();
        true
    }

    fn focus_quick_host(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.quick_diff_host() {
            w.focus(&editor.focus_handle(cx), cx);
        }
    }

    /// Close the comparison and go on in the text around it.
    pub(super) fn close_quick_diff(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_quick_diff(w, cx) {
            self.focus_quick_host(w, cx);
        }
        if self.quick_diff.take().is_some() {
            cx.notify();
        }
    }

    /// The comparison follows edits, and ends with the last change or when its
    /// editor shows something else.
    pub(super) fn sync_quick_diff(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(quick) = &self.quick_diff else {
            return;
        };
        let pane = self.quick_pane().filter(|&ix| {
            let group = self.groups.group_of(ix);
            self.tabs[ix].path() == Some(&quick.path)
                && group.is_some_and(|group| self.groups.selected(group) == Some(ix))
                && !self.detached_tab(ix)
        });
        let marks = pane.and_then(|ix| self.quick_marks(ix));
        let session = self.gutters.of(&quick.path);
        let (Some(ix), Some(marks), Some(session)) = (pane, marks, session) else {
            self.close_quick_diff(w, cx);
            return;
        };
        if session.stale {
            let moved = marks.iter().find(|mark| mark.old == quick.mark.old);
            if let Some(mark) = moved.cloned() {
                self.quick_diff.as_mut().unwrap().mark = mark;
            }
            return;
        }
        if session.serial == quick.serial {
            return;
        }
        let Some(index) = nearest(&marks, &quick.mark) else {
            self.close_quick_diff(w, cx);
            return;
        };
        self.show_change(ix, index, w, cx);
    }

    /// The colors of the theme have changed.
    pub(super) fn repaint_quick_diff(&mut self, cx: &mut Context<Self>) {
        if let Some(quick) = &mut self.quick_diff {
            quick.body.paint(cx);
        }
    }

    /// Whether the change can be undone in the text.
    pub(super) fn can_revert_change(&self) -> bool {
        let doc = self.quick_pane().and_then(|ix| self.model_index(ix));
        let doc = doc.and_then(|ix| self.tabs[ix].doc());
        doc.is_some_and(|doc| doc.readonly.is_none())
    }

    /// Replace the lines of the change by the original ones, and save the file.
    pub(super) fn revert_change(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_revert_change() {
            return;
        }
        let ix = self.quick_pane().and_then(|ix| self.model_index(ix));
        let (Some(ix), Some(quick)) = (ix, &self.quick_diff) else {
            return;
        };
        let doc = self.tabs[ix].doc().unwrap();
        let session = self.gutters.of(&quick.path);
        let Some(session) = session.filter(|s| !s.stale && *s.text() == doc.text) else {
            return;
        };
        let Some(original) = &session.original else {
            return;
        };
        let new = reverted(original, &doc.text, &quick.mark);
        let edits = Tracked::between(&doc.text, &new);
        let editor = doc.editor.clone();
        let ranges = edits.follow(&editor.read(cx).selections());
        self.close_quick_diff(w, cx);
        self.edit_text(&editor, &edits, &new, ranges, tracked::Keep::Offset, w, cx);
        self.changed(ix, w, cx);
        if let Err(error) = self.save(ix, None, w, cx) {
            self.message("error", format!("Could not save the file. {error:#}"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> Vec<Mark> {
        // Lines 4 and 5 are new, line 9 has changed, and lines after 12 are gone.
        [[4, 4, 4, 6], [7, 8, 9, 10], [11, 13, 13, 13]]
            .into_iter()
            .map(|lines| Mark::from_lines(lines, &"\n".repeat(20).as_str().into()).unwrap())
            .collect()
    }

    #[test]
    fn the_closest_change_includes_the_one_at_the_cursor() {
        let marks = marks();
        assert_eq!(
            marks
                .iter()
                .map(|m| (m.first(), m.line))
                .collect::<Vec<_>>(),
            [(3, 4), (8, 8), (11, 11)]
        );
        for (line, next, previous) in [(0, 0, 2), (4, 0, 0), (5, 1, 0), (8, 1, 1), (15, 0, 2)] {
            assert_eq!(closest(&marks, line, false), Some(next), "{line}");
            assert_eq!(closest(&marks, line, true), Some(previous), "{line}");
        }
        assert_eq!(closest(&[], 3, false), None);
        assert_eq!((rotated(2, 3, false), rotated(0, 3, true)), (0, 2));
    }

    #[test]
    fn a_change_stays_shown_after_edits() {
        let all = marks();
        assert_eq!(nearest(&all, &all[1]), Some(1));
        assert_eq!(nearest(&all[..1], &all[1]), Some(0));
        assert_eq!(nearest(&[], &all[1]), None);
    }

    #[test]
    fn the_size_depends_on_the_change_and_the_editor() {
        let marks = marks();
        assert_eq!(rows(&marks[0], 60.), 10);
        assert_eq!(rows(&marks[1], 60.5), 10);
        assert_eq!(rows(&marks[0], 20.), 6);
        assert_eq!(rows(&marks[0], 0.), 1);
        assert_eq!(centered(&(10..12), 10.), 6.);
        assert_eq!(centered(&(0..2), 10.), 0.);
        assert_eq!(centered(&(10..40), 10.), 9.);
    }

    #[test]
    fn reverting_brings_back_the_original_lines() {
        let mark = |lines, after: &str| Mark::from_lines(lines, &after.into()).unwrap();
        for (before, after, lines) in [
            ("a\r\nb\r\nc\r\n", "a\nX\nY\nc\n", [2, 3, 2, 4]),
            ("a\nb\n", "a\nb\nc\n", [3, 3, 3, 4]),
            ("a\nb\n", "b\n", [1, 2, 1, 1]),
            ("a\n", "a", [2, 3, 2, 2]),
            ("a", "a\n", [2, 2, 2, 3]),
        ] {
            let mark = mark(lines, after);
            assert_eq!(reverted(before, after, &mark), before.replace('\r', ""));
        }
    }
}
