//! A view between the lines of an editor that shows places in other files,
//! with a list of them next to it. The commands and keys are those of VS
//! Code's reference search.
use super::*;
use goto::places::{self, Places};
use gpui::{App, Bounds, HighlightStyle, Keystroke, OperatingSystem, Pixels, ScrollStrategy, rgba};
use gpui_kit::component::input::{
    RangeDecoration, RangeDecorationCollection, Rope, TextDecoration, TextDecorationCollection,
};
use language::Target;
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    ops::Range,
    rc::Rc,
};
use tree_find::{Names, Query, fold};

mod keys;
mod layout;
pub(super) use keys::{handles, keys, view_only};
pub(super) use layout::{Drag, Layout};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    /// The place of a file in the list of files.
    File(usize),
    Place(usize),
}

pub(super) struct Preview {
    pub path: PathBuf,
    pub language: String,
    pub editor: Entity<EditorState>,
    pub text: SharedString,
    /// The places in this file.
    marks: TextDecorationCollection,
}

pub(super) struct Peek {
    /// The editor that makes room for the view.
    pub tab: String,
    /// The cell in it, if it is a notebook, and the rows that this cell had
    /// before.
    pub cell: Option<(u64, usize)>,
    /// Somebody chose another height with the mouse. Then the size of the
    /// editor doesn't matter.
    sized: bool,
    path: Option<PathBuf>,
    language: String,
    /// It follows the text above, except at the end of a file, where there is
    /// nothing to follow.
    anchor: RangeDecorationCollection,
    at: Pos,
    pub title: &'static str,
    pub places: Rc<Places>,
    /// Enter goes to a place and takes the view along.
    stays: bool,
    pub selected: Row,
    open: BTreeSet<usize>,
    /// The place in the preview.
    pub shown: usize,
    pub preview: Option<Preview>,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    texts: HashMap<PathBuf, SharedString>,
    /// What rows need to have, while a search hides the others.
    pub wanted: Option<Query>,
    /// Scroll the editor so that all of the view can be seen.
    pub reveal: Rc<Cell<bool>>,
    /// Where the view was drawn last.
    pub area: Rc<Cell<Bounds<Pixels>>>,
}

impl Peek {
    pub(super) fn rows(&self) -> Vec<Row> {
        let Some(query) = &self.wanted else {
            return rows(&self.places, &self.open);
        };
        // A search looks into closed files, as far as their texts are known.
        let files = self.places.files();
        let known = files.iter().enumerate().filter(|(ix, file)| {
            self.is_open(*ix) || self.texts.contains_key(&self.places.list[file.start].path)
        });
        let known = known.map(|(ix, _)| ix).collect();
        let depth = |row: &Row| usize::from(matches!(row, Row::Place(_)) && files.len() > 1);
        let rows = rows(&self.places, &known);
        let rows = query.sift(rows, depth, |row| self.names(*row, &files));
        let closed = |row: &Row| matches!(row, Row::File(file) if !self.is_open(*file));
        fold(rows, depth, closed)
    }

    /// The rows with their depth and whether they are open, and the selected
    /// one.
    pub(super) fn lines(&self) -> (Vec<(usize, Option<bool>)>, Option<usize>) {
        let rows = self.rows();
        let several = rows.iter().any(|row| matches!(row, Row::File(_)));
        let lines = rows.iter().map(|row| match row {
            Row::File(file) => (0, Some(self.is_open(*file))),
            Row::Place(_) => (usize::from(several), None),
        });
        let at = rows.iter().position(|row| *row == self.selected);
        (lines.collect(), at)
    }

    pub(super) fn go_to(&mut self, row: usize) {
        if let Some(row) = self.rows().get(row) {
            self.selected = *row;
        }
    }

    pub(super) fn close(&mut self, row: usize) {
        if let Some(Row::File(file)) = self.rows().get(row) {
            self.open.remove(file);
        }
    }

    pub(super) fn all_names(&self) -> Vec<Names> {
        let files = self.places.files();
        let rows = self.rows();
        rows.iter().map(|row| self.names(*row, &files)).collect()
    }

    /// The texts of a row that a search looks at.
    fn names(&self, row: Row, files: &[Range<usize>]) -> Names {
        vec![
            match row {
                Row::File(file) => {
                    let place = files.get(file).map(|file| file.start);
                    place.map(|ix| name(&self.places.list[ix].path))
                }
                Row::Place(ix) => self.line(ix).map(|(text, _)| text).or_else(|| {
                    let place = self.places.list.get(ix)?;
                    Some(name(&place.path))
                }),
            }
            .unwrap_or_default(),
        ]
    }

    pub(super) fn is_open(&self, file: usize) -> bool {
        self.open.contains(&file)
    }

    /// The line of a place, and which part of it to highlight.
    pub(super) fn line(&self, place: usize) -> Option<(String, Range<usize>)> {
        let place = self.places.list.get(place)?;
        Some(places::preview(self.texts.get(&place.path)?, place))
    }
}

fn rows(places: &Places, open: &BTreeSet<usize>) -> Vec<Row> {
    let files = places.files();
    if let [file] = &files[..] {
        return file.clone().map(Row::Place).collect();
    }
    let mut rows = vec![];
    for (ix, file) in files.into_iter().enumerate() {
        rows.push(Row::File(ix));
        if open.contains(&ix) {
            rows.extend(file.map(Row::Place));
        }
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Select(Row),
    Toggle(usize),
}

/// The row that a key of the list leads to, or the file that it opens or
/// closes.
fn step(
    rows: &[Row],
    places: &Places,
    open: &BTreeSet<usize>,
    selected: Row,
    key: &str,
    page: usize,
) -> Option<Step> {
    let last = rows.len().checked_sub(1)?;
    let to = |ix: usize| Some(Step::Select(rows[ix.min(last)]));
    let Some(at) = rows.iter().position(|row| *row == selected) else {
        return to(0);
    };
    match (key, selected) {
        ("up", _) => to(at.saturating_sub(1)),
        ("down", _) => to(at + 1),
        ("home", _) => to(0),
        ("end", _) => to(last),
        ("pageup", _) => to(at.saturating_sub(page)),
        ("pagedown", _) => to(at + page),
        ("left", Row::Place(place)) => {
            let file = Row::File(places.file_of(place));
            rows.contains(&file).then_some(Step::Select(file))
        }
        ("left", Row::File(file)) if open.contains(&file) => Some(Step::Toggle(file)),
        ("right", Row::File(file)) if open.contains(&file) => to(at + 1),
        ("right" | "space" | "enter", Row::File(file)) => Some(Step::Toggle(file)),
        _ => None,
    }
}

/// Which part of a view has the focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// The text around it.
    Host,
    List,
    Preview,
}

impl Workbench {
    pub(super) fn peek_editor(&self) -> Option<&Entity<EditorState>> {
        let peek = self.peek.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.tab_id() == peek.tab)?;
        match peek.cell {
            Some((cell, _)) => Some(&tab.book()?.text_in_cell(cell)?.editor),
            None => tab.editor(),
        }
    }

    /// The text for a view in the active tab: its own one, or that of the cell
    /// with the cursor. The box of an interactive window is too small for it.
    fn peek_home(&self) -> Option<(&Document, Option<u64>)> {
        let tab = self.tabs.get(self.active)?;
        let doc = tab.open_text()?;
        match tab.book() {
            Some(book) => Some((doc, Some(book.entered_cell()?))),
            None => tab.editor().map(|_| (doc, None)),
        }
    }

    /// How many rows the view takes in its editor.
    fn peek_height(&self, peek: &Peek, state: &EditorState) -> usize {
        let line = state.line_height().map_or(20., f32::from).max(1.);
        let visible = match peek.cell {
            _ if peek.sized => 0.,
            // The cell grows with the view.
            Some((_, rows)) => rows as f32,
            None => f32::from(state.input_bounds().size.height) / line,
        };
        self.peek_layout.rows(visible)
    }

    /// Where the view is in the text.
    pub(super) fn peek_anchor(&self, cx: &App) -> Option<Pos> {
        let peek = self.peek.as_ref()?;
        let text = self.peek_editor()?.read(cx).text();
        Some(followed(&peek.anchor, peek.at, text, cx))
    }

    /// Clicks on the view are not for the text and the margin under it.
    pub(super) fn is_on_peek(&self, point: gpui::Point<Pixels>) -> bool {
        self.peek
            .as_ref()
            .is_some_and(|peek| peek.area.get().contains(&point))
    }

    /// The line above the view in an editor, and how many rows it takes.
    pub(super) fn peek_rows(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<(usize, usize)> {
        if self.peek_editor()? != editor {
            return None;
        }
        let rows = self.peek_height(self.peek.as_ref()?, editor.read(cx));
        Some((self.peek_anchor(cx)?.line, rows))
    }

    pub(super) fn peek_part(&self, w: &Window, cx: &App) -> Option<Part> {
        let peek = self.peek.as_ref()?;
        if peek.focus.is_focused(w) {
            return Some(Part::List);
        }
        let in_preview = |preview: &Preview| preview.editor.focus_handle(cx).is_focused(w);
        if peek.preview.as_ref().is_some_and(in_preview) {
            return Some(Part::Preview);
        }
        let host = self.peek_editor()?;
        host.focus_handle(cx).is_focused(w).then_some(Part::Host)
    }

    /// Show places at the cursor. Asked again at the same place, the view
    /// closes instead.
    pub(super) fn toggle_peek(
        &mut self,
        title: &'static str,
        places: Rc<Places>,
        stays: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((doc, cell)) = self.peek_home() else {
            if !places.list.is_empty() {
                self.pick_place(title, &places, w, cx);
            }
            return;
        };
        let (anchor, cursor) = doc.current_selection(cx);
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        let tab = self.tabs[self.active].tab_id();
        let is_here = |peek: &Peek| peek.tab == tab && peek.cell.map(|(cell, _)| cell) == cell;
        let same = self.peek.as_ref().is_some_and(is_here)
            && self
                .peek_anchor(cx)
                .is_some_and(|at| start <= at && at <= end);
        self.close_peek(w, cx);
        if !same {
            self.open_peek(title, places, start, stays, w, cx);
        }
    }

    fn open_peek(
        &mut self,
        title: &'static str,
        places: Rc<Places>,
        at: Pos,
        stays: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // They would open below a line of the same text.
        self.close_quick_diff(w, cx);
        self.close_test_peek_in(self.active, w, cx);
        let Some((doc, cell)) = self.peek_home() else {
            return;
        };
        let rows = doc.editor.read(cx).display_map().display_row_count();
        let rows = rows.saturating_sub(self.spacer_rows(&doc.editor));
        let nearest = doc
            .key()
            .and_then(|path| places.nearest(path, at))
            .unwrap_or(0);
        let focus = cx.focus_handle();
        self.peek = Some(Peek {
            tab: self.tabs[self.active].tab_id(),
            cell: cell.map(|cell| (cell, rows)),
            sized: false,
            path: doc.key().map(Path::to_owned),
            language: doc.language().to_owned(),
            anchor: follow(&doc.editor, at, cx),
            at,
            title,
            places,
            stays,
            selected: Row::Place(nearest),
            open: BTreeSet::new(),
            shown: nearest,
            preview: None,
            focus: focus.clone(),
            scroll: UniformListScrollHandle::new(),
            texts: HashMap::new(),
            wanted: None,
            reveal: Rc::new(Cell::new(true)),
            area: Default::default(),
        });
        self.forget_search(list_commands::List::References);
        self.select_reference(nearest, w, cx);
        self.show_peek_on_page(cx);
        let key = "editor.peekWidgetDefaultFocus";
        let doc = self.tabs[self.active].text().unwrap();
        let in_text = self.settings.at(doc.place(), key, doc.language()) == "editor";
        match self.peek.as_ref().and_then(|peek| peek.preview.as_ref()) {
            Some(preview) if in_text => w.focus(&preview.editor.focus_handle(cx), cx),
            _ => w.focus(&focus, cx),
        }
        cx.notify();
    }

    /// The page of a notebook scrolls to the view in one of its cells.
    fn show_peek_on_page(&mut self, cx: &App) {
        let Some((cell, _)) = self.peek.as_ref().and_then(|peek| peek.cell) else {
            return;
        };
        let place = self.peek_editor().and_then(|editor| {
            let (line, rows) = self.peek_rows(editor, cx)?;
            let at = self.peek_anchor(cx)?.byte(editor.read(cx).text());
            Some((at, self.rows_below(editor, line, cx) + rows + 1))
        });
        let book = self.tabs[self.active].book_mut();
        if let Some(((at, below), book)) = place.zip(book) {
            book.show_rows(cell, at, below);
        }
    }

    /// Close the view and go on in the text around it.
    pub(super) fn close_peek(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let inside = matches!(self.peek_part(w, cx), Some(Part::List | Part::Preview));
        let Some(peek) = self.peek.take() else {
            return;
        };
        peek.anchor.dispose(cx);
        if inside {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    /// The view ends when its editor shows something else, and its preview
    /// follows edits of the same file.
    pub(super) fn sync_peek(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = &self.peek else {
            return;
        };
        let ix = self.tabs.iter().position(|tab| tab.tab_id() == peek.tab);
        let shown = ix.is_some_and(|ix| {
            let doc = match (peek.cell, self.tabs[ix].book()) {
                (Some((cell, _)), Some(book)) => {
                    let doc = book.text_in_cell(cell);
                    doc.filter(|_| book.has_text_of(cell))
                }
                _ => self.text_of(ix),
            };
            doc.is_some_and(|doc| {
                doc.key() == peek.path.as_deref() && doc.language() == peek.language
            }) && self.groups.visible(ix)
        });
        if !shown {
            self.close_peek(w, cx);
            return;
        }
        let Some(preview) = &peek.preview else {
            return;
        };
        let doc = self.text_at(&preview.path);
        let Some(text) = doc
            .map(|doc| doc.text.clone())
            .filter(|text| *text != preview.text)
        else {
            return;
        };
        let editor = preview.editor.clone();
        let edits = document::Tracked::between(&preview.text, &text);
        let ranges = edits.follow(&editor.read(cx).selections());
        let version = doc.map_or(0, |doc| doc.version);
        self.edit_text(&editor, &edits, &text, ranges, tracked::Keep::Top, w, cx);
        self.decorations.follow(&editor, &edits, version, cx);
        let peek = self.peek.as_mut().unwrap();
        let preview = peek.preview.as_mut().unwrap();
        preview.text = text.clone();
        let state = editor.read(cx);
        let moved: Vec<_> = preview
            .marks
            .get_ranges(cx)
            .into_iter()
            .map(|range| {
                (
                    Pos::at(state.text(), range.start),
                    Pos::at(state.text(), range.end),
                )
            })
            .collect();
        let path = preview.path.clone();
        let same = |place: &&mut Target| place.path == path;
        let places = Rc::make_mut(&mut peek.places);
        if places.list.iter_mut().filter(same).count() == moved.len() {
            for (place, (start, end)) in places.list.iter_mut().filter(same).zip(moved) {
                (place.start, place.end) = (start, end);
            }
        }
        peek.texts.insert(path, text);
    }

    /// The text of a file as an editor has it, or else as the disk has it.
    fn peek_text(&self, path: &Path) -> Option<SharedString> {
        if let Some(doc) = self.text_at(path) {
            return Some(doc.text.clone());
        }
        if document::scheme(path).is_some() {
            return self.peek.as_ref()?.places.texts.get(path).cloned();
        }
        let fallback = self.settings.default_encoding(Some(path)).encoding;
        let file = document::read_as(path, None, fallback).ok()?;
        Some(file.text)
    }

    fn open_peek_file(&mut self, file: usize) {
        let Some(peek) = &self.peek else {
            return;
        };
        let Some(range) = peek.places.files().get(file).cloned() else {
            return;
        };
        let path = peek.places.list[range.start].path.clone();
        let text = match peek.texts.get(&path) {
            Some(text) => Some(text.clone()),
            None => self.peek_text(&path),
        };
        let peek = self.peek.as_mut().unwrap();
        peek.open.insert(file);
        if let Some(text) = text {
            peek.texts.insert(path, text);
        }
    }

    pub(super) fn toggle_peek_file(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(peek) = &mut self.peek else {
            return;
        };
        peek.selected = Row::File(file);
        if !peek.open.remove(&file) {
            self.open_peek_file(file);
        }
        cx.notify();
    }

    /// Select a place in the list and show it in the preview.
    pub(super) fn select_reference(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = &self.peek else {
            return;
        };
        if ix >= peek.places.list.len() {
            return;
        }
        self.open_peek_file(peek.places.file_of(ix));
        self.preview_reference(ix, w, cx);
        self.select_peek_row(Row::Place(ix), cx);
    }

    fn select_peek_row(&mut self, row: Row, cx: &mut Context<Self>) {
        let Some(peek) = &mut self.peek else {
            return;
        };
        peek.selected = row;
        if let Some(at) = peek.rows().iter().position(|other| *other == row) {
            peek.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn preview_reference(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let peek = self.peek.as_mut().unwrap();
        peek.shown = ix;
        let place = peek.places.list[ix].clone();
        if peek
            .preview
            .as_ref()
            .is_none_or(|preview| preview.path != place.path)
        {
            peek.preview = None;
            let Some(text) = peek.texts.get(&place.path).cloned() else {
                return;
            };
            let own = (peek.places.list.iter()).filter(|other| other.path == place.path);
            let own: Vec<_> = own.map(|place| (place.start, place.end)).collect();
            let preview = self.new_preview(place.path.clone(), text, own, w, cx);
            self.peek.as_mut().unwrap().preview = Some(preview);
        }
        let peek = self.peek.as_ref().unwrap();
        let (Some(preview), Some(host)) = (&peek.preview, self.peek_editor()) else {
            return;
        };
        let host = host.read(cx);
        let line = host.line_height().map_or(20., f32::from).max(1.);
        let own = self.metrics(Some(&place.path), &preview.language);
        // The rows of the view without its title.
        let height = (self.peek_height(peek, host) as f32 - 2.) * line;
        preview.editor.update(cx, |state, cx| {
            let start = place.start.byte(state.text());
            let at =
                lsp_types::Position::new(place.start.line as u32, place.start.character as u32);
            state.unfold_at(at, cx);
            state.set_selected_range(start..start, cx);
            let row = scrolling::row(state, start) as f32;
            let top = (row * own.height - (height - own.height) / 2.).max(0.);
            state.set_scroll_y_f64(-f64::from(top), cx);
        });
    }

    fn new_preview(
        &self,
        path: PathBuf,
        text: SharedString,
        places: Vec<(Pos, Pos)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Preview {
        let language = self.key_language(&path).to_owned();
        let indent = self.settings.tab_size(Some(&path), &language);
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(document::highlighter(&language))
                .indent_guides(false)
                .auto_close(false)
                .tab_size(indent)
                .default_value(text.clone());
            state.set_readonly(true, cx);
            state
        });
        bound::born(&editor, w, cx);
        let color = theme::mark(cx, "peekViewEditor.matchHighlightBackground", 0x66);
        let style = HighlightStyle {
            background_color: Some(rgba(color).into()),
            ..Default::default()
        };
        let marks = editor.update(cx, |state, cx| {
            let marks = places.into_iter().map(|(start, end)| {
                TextDecoration::new(start.byte(state.text())..end.byte(state.text()), style)
            });
            state.create_decorations_collection(marks.collect(), cx)
        });
        self.attach_hints(&editor, cx);
        Preview {
            path,
            language,
            editor,
            text,
            marks,
        }
    }

    /// Go to a place. The view comes along.
    fn go_to_reference(&mut self, ix: usize, pinned: bool, w: &mut Window, cx: &mut Context<Self>) {
        let part = self.peek_part(w, cx);
        let Some(peek) = &self.peek else {
            return;
        };
        let Some(place) = peek.places.list.get(ix).cloned() else {
            return;
        };
        let (later, opened) = (place.clone(), peek.places.clone());
        if self.goes_later(&place.path, w, cx, move |app, w, cx| {
            // The view can be another one meanwhile.
            let same = |peek: &Peek| Rc::ptr_eq(&peek.places, &opened);
            if app.peek.as_ref().is_some_and(same) && opened.list.get(ix) == Some(&later) {
                app.go_to_reference(ix, pinned, w, cx);
            }
        }) {
            return;
        }
        let Some(peek) = &self.peek else {
            return;
        };
        let (title, places, stays) = (peek.title, peek.places.clone(), peek.stays);
        let texts = peek.texts.clone();
        self.close_peek(w, cx);
        if !self.open_place(&place, (place.start, place.start), false, w, cx) {
            return;
        }
        if pinned {
            self.keep_preview(self.active, cx);
        }
        self.open_peek(title, places, place.start, stays, w, cx);
        let Some(peek) = &mut self.peek else {
            return;
        };
        for (path, text) in texts {
            peek.texts.entry(path).or_insert(text);
        }
        match part {
            Some(Part::Host) => self.focus_editor(w, cx),
            Some(Part::Preview) => {
                if let Some(preview) = &peek.preview {
                    w.focus(&preview.editor.focus_handle(cx), cx);
                }
            }
            _ => w.focus(&peek.focus.clone(), cx),
        }
    }

    /// Open a place and close the view, unless it opens to the side.
    fn open_reference(
        &mut self,
        ix: usize,
        side: bool,
        pinned: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self
            .peek
            .as_ref()
            .and_then(|peek| peek.places.list.get(ix))
            .cloned()
        else {
            return;
        };
        self.open_peeked(&place, side, pinned, w, cx);
    }

    fn open_peeked(
        &mut self,
        place: &Target,
        side: bool,
        pinned: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let later = place.clone();
        if self.goes_later(&place.path, w, cx, move |app, w, cx| {
            app.open_peeked(&later, side, pinned, w, cx);
        }) {
            return;
        }
        if !side {
            self.close_peek(w, cx);
        }
        if self.open_place(place, (place.start, place.end), side, w, cx) && pinned {
            self.keep_preview(self.active, cx);
        }
    }

    /// What Enter and a double click on a place do.
    pub(super) fn reveal_reference(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.peek.as_ref().is_some_and(|peek| peek.stays) {
            self.go_to_reference(ix, true, w, cx);
        } else {
            self.open_reference(ix, false, true, w, cx);
        }
    }

    /// The title opens the place that is shown.
    pub(super) fn open_shown_reference(
        &mut self,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(peek) = &self.peek {
            self.open_reference(peek.shown, side, false, w, cx);
        }
    }

    /// Whether the list stays open while files open from it. The editor that
    /// it is in decides.
    pub(super) fn peek_is_stable(&self) -> bool {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let language = doc.map_or("", |doc| doc.language());
        let path = doc.and_then(Document::place);
        self.settings.at(path, "editor.stablePeek", language) == true
    }

    /// A double click in the preview opens the file there.
    pub(super) fn open_peek_preview(&mut self, side: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = self.peek.as_ref().and_then(|peek| peek.preview.as_ref()) else {
            return;
        };
        if !side && self.peek_is_stable() {
            return;
        }
        let state = preview.editor.read(cx);
        let range = state.selected_range();
        let place = Target {
            path: preview.path.clone(),
            start: Pos::at(state.text(), range.start),
            end: Pos::at(state.text(), range.end),
        };
        self.open_peeked(&place, side, false, w, cx);
    }

    fn next_reference(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.peek_anchor(cx);
        let Some((peek, at)) = self.peek.as_ref().zip(at) else {
            return;
        };
        let near = peek
            .path
            .as_ref()
            .and_then(|path| peek.places.nearest(path, at));
        if let Some(near) = near {
            let next = peek.places.step(near, back);
            self.go_to_reference(next, false, w, cx);
        }
    }

    pub(super) fn peek_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = &self.peek else {
            return;
        };
        let place = match peek.selected {
            Row::Place(ix) => Some(ix),
            Row::File(_) => None,
        };
        match id {
            keys::FOCUS => {
                let focus = match &peek.preview {
                    Some(preview) if self.peek_part(w, cx) != Some(Part::Preview) => {
                        preview.editor.focus_handle(cx)
                    }
                    _ => peek.focus.clone(),
                };
                w.focus(&focus, cx);
                cx.notify();
            }
            keys::NEXT => self.next_reference(false, w, cx),
            keys::PREVIOUS => self.next_reference(true, w, cx),
            keys::CLOSE => {
                self.close_peek(w, cx);
                self.focus_editor(w, cx);
            }
            keys::REVEAL => {
                if let Some(ix) = place {
                    self.reveal_reference(ix, w, cx);
                }
            }
            keys::OPEN | keys::SIDE => {
                if let Some(ix) = place {
                    self.open_reference(ix, id == keys::SIDE, true, w, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn peek_row_clicked(
        &mut self,
        row: Row,
        clicks: usize,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(peek) = &self.peek {
            w.focus(&peek.focus.clone(), cx);
        }
        match row {
            Row::File(file) => self.toggle_peek_file(file, cx),
            Row::Place(ix) if side => {
                self.select_reference(ix, w, cx);
                self.open_reference(ix, true, false, w, cx);
            }
            Row::Place(ix) if clicks == 2 => self.reveal_reference(ix, w, cx),
            Row::Place(ix) => self.select_reference(ix, w, cx),
        }
    }

    /// The keys that move in the list.
    pub(super) fn peek_list_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        const ROW: f32 = 23.;
        let Some(peek) = &self.peek else {
            return false;
        };
        let list = list_commands::List::References;
        let event = gpui::KeyDownEvent {
            keystroke: key.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        if key.modifiers != gpui::Modifiers::default() || key.key == "space" && self.seeks_in(list)
        {
            return self.type_to(list, &event, cx);
        }
        let height = f32::from(peek.scroll.0.borrow().base_handle.bounds().size.height);
        let page = ((height / ROW) as usize).max(2) - 1;
        let rows = peek.rows();
        let stops = self.stops(list);
        // The keyboard passes over all rows that a search does not match.
        let stops = Some(stops).filter(|stops| stops.len() > 1 && tree_find::moves(&key.key));
        let next = match stops {
            Some(stops) => {
                let at = rows.iter().position(|row| *row == peek.selected);
                let next = tree_find::step(stops, rows.len(), at, &key.key);
                next.map(|row| Step::Select(rows[row]))
            }
            None => step(
                &rows,
                &peek.places,
                &peek.open,
                peek.selected,
                &key.key,
                page,
            ),
        };
        match next {
            Some(Step::Select(Row::Place(ix))) => self.select_reference(ix, w, cx),
            Some(Step::Select(row)) => self.select_peek_row(row, cx),
            Some(Step::Toggle(file)) => self.toggle_peek_file(file, cx),
            None => {
                return tree_find::moves(&key.key)
                    || matches!(key.key.as_str(), "left" | "right")
                    || self.type_to(list, &event, cx);
            }
        }
        true
    }
}

/// Where a mark is by now that began at a place.
pub(super) fn followed(mark: &RangeDecorationCollection, at: Pos, text: &Rope, cx: &App) -> Pos {
    let start = mark.get_ranges(cx).first().map(|range| range.start);
    Pos::at(text, start.unwrap_or_else(|| at.byte(text)))
}

/// Follow a position while the text changes.
pub(super) fn follow(
    editor: &Entity<EditorState>,
    at: Pos,
    cx: &mut Context<Workbench>,
) -> RangeDecorationCollection {
    editor.update(cx, |state, cx| {
        let start = at.byte(state.text());
        let next = state.text().slice(start..).chars().next();
        let mark = next.map(|c| {
            RangeDecoration::new(start..start + c.len_utf8()).with_color(gpui::transparent_black())
        });
        state.create_range_decorations_collection(mark.into_iter().collect(), cx)
    })
}

#[cfg(test)]
mod tests;
