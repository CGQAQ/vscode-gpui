//! The two texts of a comparison, as languages know them. Each one has a
//! document that nobody paints. It has the key, the version and the cursor of
//! the side, so features find it like the text of any other tab.
use super::*;
use crate::workbench::locale::NativeMenu;
use crate::{
    document::{Document, FileContents},
    host::{self, Problem},
    workbench::{
        COMMANDS, Cmd, EditorState, Tab, brackets,
        decorations::{Drawn, hints::Key, look::Content},
        finder,
        hovers::surface::{Scrolled, Surface},
        layers::Spans,
        menu_key,
        view::selection_layer::chosen_letters,
    },
};
use gpui::{
    App, Bounds, Entity, Focusable, HighlightStyle, MouseButton, MouseDownEvent, UnderlineStyle,
};
use gpui::{Window, point, rgba};
use gpui_kit::component::input::{Rope, RopeExt};

/// Longer texts have only the colors of their grammar.
const MOST_LINES: usize = 20_000;

pub(super) struct Texts {
    docs: [Document; 2],
    /// Which answer of the extension host the colors of a side belong to.
    colored: [Option<(usize, String)>; 2],
}

impl Side {
    pub(super) const BOTH: [Self; 2] = [Self::Old, Self::New];

    pub(super) fn index(self) -> usize {
        usize::from(self == Self::New)
    }
}

/// What only the workbench knows about the text of one side.
#[derive(Default)]
pub(super) struct Marks {
    pub text: Rope,
    pub links: Vec<Range<usize>>,
    pub problems: Vec<(Range<usize>, HighlightStyle)>,
    pub hovered: Option<Range<usize>>,
    /// Whether the keyboard works in this side.
    pub focused: bool,
    pub cursors: Vec<usize>,
    pub selected: Vec<Range<usize>>,
    /// Whether selections have round corners.
    pub rounded: bool,
    /// Other places with the selected text.
    pub same: Vec<Range<usize>>,
    /// Where the symbol at the cursor is, and in which color.
    pub symbols: Vec<(Range<usize>, u32)>,
    /// What Find has found, and where it is now.
    pub found: Vec<Range<usize>>,
    pub current: Option<Range<usize>>,
    /// What extensions draw.
    pub drawn: Option<Drawn>,
    pub hints: Rc<[(usize, bool, Arc<Content>)]>,
    /// The part of a hint that looks like a link, and whether a click follows
    /// it.
    pub lit: Option<(Key, bool)>,
    pub brackets: Option<Rc<Still>>,
    /// The brackets of the pairs at the cursors.
    pub pairs: Vec<Range<usize>>,
}

impl Marks {
    /// Whether there is nothing behind the text.
    pub fn is_plain(&self) -> bool {
        self.hovered.is_none()
            && self.selected.is_empty()
            && self.same.is_empty()
            && self.symbols.is_empty()
            && self.found.is_empty()
    }
}

/// One side of a comparison in place of an editor.
pub(in crate::workbench) struct Pane<'a> {
    diff: &'a DiffEditor,
    side: Side,
    /// The list of files that it is in.
    list: Option<&'a many::List>,
}

impl Surface for Pane<'_> {
    fn letter(&self, text: &Rope, at: Point<Pixels>) -> Option<Range<usize>> {
        if let Some((line, byte)) = self.diff.state.note_at(self.side, at) {
            let at = line_start(text, line)? + byte;
            return Some(at..at);
        }
        let hit = self
            .diff
            .state
            .hit(at)
            .filter(|hit| hit.side == self.side)?;
        let start = line_start(text, hit.line)?;
        let letter = hit.letter?;
        Some(start + letter.start..start + letter.end)
    }

    fn place(&self, text: &Rope, offset: usize) -> Option<Point<Pixels>> {
        let point = text.offset_to_point(offset);
        self.diff.state.place(self.side, point.row, point.column)
    }

    fn area(&self) -> Bounds<Pixels> {
        let mut area = self.diff.state.area(self.side);
        if self.list.is_some() {
            let view = self.diff.state.select.frame.get();
            (area.origin.y, area.size.height) = (view.origin.y, view.size.height);
        }
        area
    }

    fn line_height(&self) -> Pixels {
        px(self.diff.state.tall())
    }

    fn scrolled(&self) -> Scrolled {
        let state = &self.diff.state;
        let (file, y) = match self.list.map(many::List::top) {
            Some((file, down)) => (file, px(down)),
            None => (0, state.scroll.0.borrow().base_handle.offset().y),
        };
        (file, point(state.horizontal.get(), y))
    }
}

fn line_start(text: &Rope, line: usize) -> Option<usize> {
    (line < text.lines_len()).then(|| text.line_start_offset(line))
}

/// The key of a side without the comparison that it is in.
pub(in crate::workbench) fn subject(key: &Path) -> &Path {
    let bare = || {
        let rest = key.to_str()?.strip_prefix("comparison:")?;
        let (version, rest) = rest.split_once(':')?;
        version.parse::<u64>().ok()?;
        rest.strip_prefix("old:").or(rest.strip_prefix("new:"))
    };
    bare().map_or(key, Path::new)
}

impl DiffEditor {
    /// The texts of both sides, once the comparison has been on the screen.
    /// An editor with one of them is a tab of its own.
    pub(in crate::workbench) fn texts(&self) -> impl Iterator<Item = &Document> {
        self.sided_texts().map(|(_, doc)| doc)
    }

    /// The same with their sides.
    pub(super) fn sided_texts(&self) -> impl Iterator<Item = (Side, &Document)> {
        let typed = self.typed_side();
        let docs = self.texts.iter().flat_map(|texts| &texts.docs);
        let sides = Side::BOTH.into_iter().zip(docs);
        sides.filter(move |(side, _)| Some(*side) != typed)
    }

    /// The text of the side that the user works with.
    pub(in crate::workbench) fn chosen_text(&self) -> Option<&Document> {
        self.text(self.state.side.get())
    }

    /// The text for Find, unless the list of changes covers it.
    pub(in crate::workbench) fn searched_text(&self) -> Option<&Document> {
        self.chosen_text().filter(|_| !self.state.viewer.is_open())
    }

    pub(in crate::workbench) fn modified_text(&self) -> Option<&Document> {
        self.text(Side::New)
    }

    pub(in crate::workbench) fn text_of_mut(
        &mut self,
        editor: &Entity<EditorState>,
    ) -> Option<&mut Document> {
        let mut docs = self.texts.iter_mut().flat_map(|texts| &mut texts.docs);
        docs.find(|doc| doc.editor == *editor)
    }

    pub(super) fn text(&self, side: Side) -> Option<&Document> {
        self.sided_texts()
            .find_map(|(own, doc)| (own == side).then_some(doc))
    }

    /// The extension host has these texts for the sides, or something else.
    fn name_texts(&mut self) {
        let Some(texts) = &mut self.texts else { return };
        for (doc, known) in texts.docs.iter_mut().zip(&self.known) {
            doc.address = known.as_ref().map(|known| known.path.clone());
            if let Some(known) = known {
                doc.mode = Some(known.language_id.clone());
            }
        }
    }

    /// What a screen reader says for the line at the cursor.
    pub(in crate::workbench) fn spoken_line(&self, cx: &App) -> Option<String> {
        let state = &self.state;
        let side = state.side.get();
        let at = match self.right_on(side) {
            Some(right) => right.cursor_line(cx),
            None => state.cursors[side.index()].get()?.line,
        };
        let model = state.model();
        let layout = Layout::Unified;
        let row = model.side_row(side, at, layout);
        let row = row.filter(|&row| row < model.rows(layout))?;
        Some(line::spoken(&model, layout, row))
    }

    /// Put the cursor somewhere in one of the texts.
    pub(super) fn set_cursor(&self, side: Side, offset: usize, cx: &mut App) {
        if let Some(doc) = self.text(side) {
            doc.editor.update(cx, |state, cx| {
                let offset = offset.min(state.text().len());
                let at = Pos::at(state.text(), offset);
                self.state.cursors[side.index()].set(Some(at));
                state.set_selected_range_with_direction(offset..offset, false, cx);
            });
        }
    }

    /// Put the cursor at the start of a line, or at the end of the text.
    pub(super) fn go_to_line(&self, side: Side, line: usize, cx: &mut App) {
        if let Some(doc) = self.text(side) {
            let start = line_start(doc.editor.read(cx).text(), line);
            self.set_cursor(side, start.unwrap_or(usize::MAX), cx);
        } else if let Some(right) = self.right_on(side) {
            right.go_to(line, cx);
        }
    }

    /// A corner of the side while the cursor is out of sight.
    fn below_cursor(&self, cx: &App) -> Point<Pixels> {
        let side = self.state.side.get();
        let place = self.text(side).and_then(|doc| {
            let state = doc.editor.read(cx);
            let at = state.text().offset_to_point(state.cursor());
            self.state.place(side, at.row, at.column)
        });
        match place {
            Some(at) => at + point(px(0.), px(self.state.tall())),
            None => self.state.area(side).origin + point(px(8.), px(8.)),
        }
    }

    /// Make room for the rows that the widget of Find covers.
    pub(super) fn note_find(&self, cx: &App) {
        let live = self.right.iter().map(|right| &right.editor);
        let mut editors = self.texts().map(|doc| &doc.editor).chain(live);
        let finder = editors.find_map(|editor| finder::of(editor.entity_id(), cx));
        let (rows, keeps) = finder.map_or((0, true), |finder| {
            let finder = finder.read(cx);
            (finder.rows_above(cx), finder.keeps_place)
        });
        self.state.find_rows.set(rows);
        self.state.find_keeps.set(keeps);
    }

    /// The widget of Find over the side that it searches.
    pub(super) fn find_widget(
        &self,
        workbench: &Workbench,
        cx: &mut Context<Workbench>,
    ) -> Option<Div> {
        let doc = self.searched_text()?;
        let area = self.state.area(self.state.side.get());
        let left = area.left() - self.state.origin.get().x;
        let room = (f32::from(area.size.width), 0.);
        let widget = workbench.finder_over(&doc.editor, room, cx)?;
        let frame = div().absolute().top_0().bottom_0();
        Some(frame.left(left).w(area.size.width).child(widget))
    }

    /// What the frame shows in the texts besides their changes. The side with
    /// the cursor has the keyboard if the comparison has it.
    pub(super) fn paint(
        &self,
        app: &Workbench,
        focused: bool,
        cx: &mut Context<Workbench>,
    ) -> Paint {
        let marks = Side::BOTH.map(|side| {
            let rounded = app.same_text(self, side, cx);
            Marks {
                rounded,
                ..app.side_marks(self, side, cx)
            }
        });
        let drawn = marks.iter().filter_map(|marks| marks.drawn.as_ref());
        let mut kinds = drawn.flat_map(|drawn| drawn.kinds.iter());
        let right = self.right.as_ref().map(|right| right.editor.entity_id());
        let has_tests = right.is_some_and(|editor| app.tests_beside(editor).is_some());
        let has_pictures = kinds.any(|kind| kind.look.gutter.is_some());
        let has_reviews = self.has_review_marks(app, cx);
        self.state.icons.set(has_tests || has_pictures);
        self.state.talks.set(has_reviews);
        Paint {
            state: self.state.clone(),
            marks,
            theme: cx.theme().highlight_theme.clone(),
            chosen: chosen_letters(cx).map(|color| rgba(color).into()),
            brackets: brackets::Colors::read(cx),
            cursor: focused.then(|| cx.theme().caret),
            live: self.typed_side(),
            covered: self.coverage(app),
        }
    }

    /// Follows the mouse for hovers.
    pub(super) fn listen(&self, cx: &mut Context<Workbench>) -> impl IntoElement + use<> {
        let (state, version) = (self.state.clone(), self.version);
        let owner = cx.weak_entity();
        let listen = gpui::canvas(
            |bounds, w, _| w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, w, _| {
                w.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let at = event.position;
                    let hit = state.half(at).or_else(|| Some(state.hit(at)?.side));
                    let side = hit.filter(|_| hitbox.is_hovered(w));
                    let _ = owner.update(cx, |app, cx| {
                        // A file in a list has no documents until now.
                        if side.is_some() {
                            app.make_compared_texts(version, w, cx);
                        }
                        let texts = app.comparison(version).into_iter();
                        let texts = texts.flat_map(Self::sided_texts);
                        let editors: Vec<_> =
                            texts.map(|(own, doc)| (own, doc.editor.clone())).collect();
                        // The side that the mouse left comes first.
                        let mut sides = Side::BOTH;
                        sides.sort_by_key(|own| side == Some(*own));
                        for own in sides {
                            let over = side == Some(own);
                            if let Some((_, editor)) = editors.iter().find(|side| side.0 == own) {
                                app.hover_mouse(editor, over, event, w, cx);
                            }
                        }
                    });
                });
            },
        );
        listen.absolute().inset_0()
    }

    /// Put the cursor at the start of the change that was gone to.
    pub(super) fn follow_change(&self, cx: &mut App) {
        let state = &self.state;
        let model = state.model();
        let Some(change) = model.changes.get(state.current.get()) else {
            return;
        };
        let (old, new) = change.ranges();
        for (side, lines) in Side::BOTH.into_iter().zip([old, new]) {
            self.go_to_line(side, lines.start, cx);
        }
    }
}

impl Workbench {
    /// Keep the texts of the comparisons on the screen ready for languages.
    pub(in crate::workbench) fn sync_compared_texts(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        for ix in shown.collect::<Vec<_>>() {
            let version = match self.tabs.get(ix) {
                Some(Tab::Diff(diff, _)) if diff.cells.is_none() => diff.version,
                Some(Tab::Changes(page)) => {
                    let id = page.id;
                    let diff = page.list.chosen().filter(|diff| diff.texts.is_some());
                    if let Some(diff) = diff {
                        self.follow_texts(diff.version, w, cx);
                    }
                    self.read_listed(id, w, cx);
                    continue;
                }
                _ => continue,
            };
            self.make_compared_texts(version, w, cx);
            for side in Side::BOTH {
                self.color_side(version, side, cx);
                self.hint_side(version, side, cx);
            }
            self.follow_texts(version, w, cx);
        }
        self.sync_compared_symbols(cx);
    }

    /// Commands and Find work in editors that nobody sees. The comparison
    /// goes where their cursor is, and it keeps the keyboard.
    fn follow_texts(&mut self, version: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let has_focus = |doc: &Document| doc.editor.focus_handle(cx).is_focused(w);
        let took_focus = { diff.texts() }.any(has_focus);
        if let Some((side, at)) = diff.follow_cursor(cx) {
            self.bring_cursor(version, side, at);
        }
        if took_focus {
            self.focus_comparison(version, w, cx);
        }
    }

    /// The texts of the comparisons that the user sees.
    pub(in crate::workbench) fn compared_on_screen(&self) -> impl Iterator<Item = &Document> {
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        tabs.flat_map(|ix| match self.tabs.get(ix) {
            Some(tab @ Tab::Diff(..)) => Some(tab.texts()),
            _ => None,
        })
        .flatten()
    }

    /// Make the documents of a comparison, if it has none.
    pub(in crate::workbench) fn make_compared_texts(
        &mut self,
        version: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let diff = self.comparison(version);
        let Some(diff) = diff.filter(|diff| diff.texts.is_none()) else {
            return;
        };
        let title = diff.title.clone();
        let modified = std::path::PathBuf::from(&diff.modified);
        let sources = [diff.state.old.clone(), diff.state.new.clone()];
        let languages =
            [&diff.original, &diff.modified].map(|uri| self.comparison_language(uri).1.to_owned());
        let docs = [0, 1].map(|side| {
            let text = gpui::SharedString::from(plain(&sources[side].text));
            // Another part of the comparison has the colors.
            let editor = self.new_text_editor(text.clone(), "text", w, cx);
            let saved = FileContents {
                text,
                ..Default::default()
            };
            let mut doc = self.new_text(None, title.clone(), "text", saved, editor.clone(), w, cx);
            // Nobody types here, and the cursor belongs to the comparison.
            doc._subscriptions.clear();
            doc.address = None;
            doc.version = version;
            doc.mode = Some(languages[side].clone());
            editor.update(cx, |state, cx| {
                state.set_readonly(true, cx);
                let lsp = state.lsp_mut();
                lsp.semantic_tokens_provider = None;
                lsp.document_color_provider = None;
                lsp.inlay_hint_provider = None;
                lsp.definition_provider = None;
            });
            doc
        });
        if let Some(diff) = self.comparison_mut(version) {
            diff.texts = Some(Box::new(Texts {
                docs,
                colored: [None, None],
            }));
            diff.name_texts();
            match diff.state.cursors.each_ref().map(Cell::get) {
                [Some(old), Some(new)] => {
                    for (side, at) in Side::BOTH.into_iter().zip([old, new]) {
                        let Some(doc) = diff.text(side) else { continue };
                        let offset = at.byte(doc.editor.read(cx).text());
                        diff.set_cursor(side, offset, cx);
                    }
                }
                _ => diff.follow_change(cx),
            }
        }
        let shown = self.tabs.iter().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => {
                Some((tab.tab_id(), diff.modified_text()?.editor.clone()))
            }
            _ => None,
        });
        if let Some((tab_id, editor)) = shown {
            self.decorations.inherit((&tab_id, &modified), &editor, cx);
        }
        self.inherit_more(version, cx);
    }

    /// The extension host tells which sides it knows.
    pub(in crate::workbench) fn compared_texts(
        &mut self,
        version: u64,
        known: [Option<host::ComparedText>; 2],
        cx: &mut Context<Self>,
    ) {
        if let Some(diff) = self.comparison_mut(version) {
            for (name, known) in diff.subjects.iter_mut().zip(&known) {
                if let Some(known) = known {
                    *name = Some(subject(&known.path).to_owned());
                }
            }
            diff.known = known;
            diff.name_texts();
            cx.notify();
        }
    }

    /// The host has stopped.
    pub(in crate::workbench) fn forget_compared_texts(&mut self) {
        let forget = |diff: &mut DiffEditor| {
            diff.known = [None, None];
            diff.name_texts();
        };
        for tab in &mut self.tabs {
            match tab {
                Tab::Diff(diff, _) => forget(diff),
                Tab::Changes(page) => page.list.comparisons_mut().for_each(forget),
                _ => {}
            }
        }
    }

    fn comparison_mut(&mut self, version: u64) -> Option<&mut DiffEditor> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => Some(&mut **diff),
            Tab::Changes(page) => page.list.comparison_mut(version),
            _ => None,
        })
    }

    /// The colors of a file in a list, by its grammar.
    pub(super) fn color_listed(&self, diff: &DiffEditor, cx: &mut Context<Self>) {
        for (side, uri) in Side::BOTH.into_iter().zip([&diff.original, &diff.modified]) {
            let (path, language) = self.comparison_language(uri);
            let text = diff.state.text(side);
            read_code(diff, side, language, &text, cx);
            let brackets = &diff.state.brackets[side.index()];
            self.find_still(brackets, path.as_deref(), language, &text, cx);
        }
    }

    /// Read the code of a side, and ask extensions about its colors.
    fn color_side(&mut self, version: u64, side: Side, cx: &mut Context<Self>) {
        if let Some(diff) = self.comparison(version)
            && let Some(doc) = diff.text(side)
        {
            let text = doc.editor.read(cx).text().clone();
            let (path, language) = (doc.key().map(subject), doc.language());
            let brackets = &diff.state.brackets[side.index()];
            self.find_still(brackets, path, language, &text, cx);
        }
        let round = self.layers.tokens.round;
        let Some(diff) = self.comparison_mut(version) else {
            return;
        };
        let state = diff.state.clone();
        let Some(doc) = diff.text(side) else { return };
        let text = doc.editor.read(cx).text().clone();
        let language = doc.language().to_owned();
        let editor = doc.editor.clone();
        let wanted = doc.key().map(|_| (round, language.clone()));
        read_code(diff, side, &language, &text, cx);
        let Some(texts) = &mut diff.texts else { return };
        if texts.colored[side.index()] == wanted || text.lines_len() > MOST_LINES {
            return;
        }
        texts.colored[side.index()] = wanted.clone();
        if wanted.is_none() {
            let mut colors = state.colors[side.index()].borrow_mut();
            colors.set_spans(Spans::default());
            return;
        }
        cx.spawn(async move |this, cx| {
            let Some(spans) = cx.update(|cx| Spans::ask(&this, &editor, cx)) else {
                return;
            };
            let spans = spans.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(diff) = app.comparison(version)
                    && let Some(texts) = &diff.texts
                    && texts.colored[side.index()] == wanted
                    && let Some(spans) = spans
                {
                    diff.state.colors[side.index()]
                        .borrow_mut()
                        .set_spans(spans);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The side of a comparison whose text is in this editor.
    pub(in crate::workbench) fn pane_of(&self, editor: &Entity<EditorState>) -> Option<Pane<'_>> {
        self.tabs.iter().find_map(|tab| {
            let find = |diff: &DiffEditor| {
                let mut texts = diff.sided_texts();
                texts.find_map(|(side, doc)| (doc.editor == *editor).then_some(side))
            };
            match tab {
                Tab::Diff(diff, _) => Some(Pane {
                    side: find(diff)?,
                    diff,
                    list: None,
                }),
                Tab::Changes(page) => page.shown_texts().find_map(|(_, diff, _)| {
                    Some(Pane {
                        side: find(diff)?,
                        diff,
                        list: Some(&page.list),
                    })
                }),
                _ => None,
            }
        })
    }

    /// The version that problems of this text have.
    pub(in crate::workbench) fn problem_version(&self, doc: &Document) -> u64 {
        let key = doc.key().map(|key| (key, subject(key)));
        key.filter(|(key, subject)| key != subject)
            .and_then(|(_, subject)| self.text_at(subject))
            .map_or(doc.version, |open| open.version)
    }

    /// What to show in the text of a side besides its colors.
    pub(super) fn side_marks(&self, diff: &DiffEditor, side: Side, cx: &App) -> Marks {
        let Some(doc) = diff.text(side) else {
            if diff.typed_side() == Some(side) {
                return Marks::default();
            }
            return Marks {
                text: diff.state.text(side),
                brackets: diff.state.brackets[side.index()].borrow().clone(),
                ..Default::default()
            };
        };
        let editor = doc.editor.read(cx);
        let text = editor.text().clone();
        let selections = editor.selections();
        let focused = diff.state.side.get() == side;
        let heads = selections.iter().map(|selection| select::ends(selection).1);
        let mut marks = Marks {
            hovered: self.hovers.marked(&doc.editor),
            links: self.links_of(doc).to_vec(),
            focused,
            cursors: if focused { heads.collect() } else { Vec::new() },
            same: self.echoes.shown(doc.editor.entity_id()),
            symbols: self.symbols_in(doc, cx),
            drawn: self.decorations.drawn(doc.editor.entity_id(), cx),
            hints: diff.hints(side),
            lit: self.decorations.lit(doc.editor.entity_id()),
            ..Default::default()
        };
        if let Some(brackets) = &*diff.state.brackets[side.index()].borrow() {
            marks.brackets = Some(brackets.clone());
            if focused {
                marks.pairs = brackets.at_cursors(&selections);
            }
        }
        let selected = selections.into_iter().map(|(range, _)| range);
        marks.selected = selected.filter(|range| !range.is_empty()).collect();
        if let Some(finder) = finder::of(doc.editor.entity_id(), cx) {
            let (found, current) = finder.read(cx).found();
            marks.found = found.to_vec();
            marks.current = current.cloned();
        }
        if let Some(key) = doc.key() {
            let version = self.problem_version(doc);
            let mine = |problem: &&Problem| problem.path == subject(key);
            let mut problems: Vec<_> = (self.problems.iter())
                .filter(mine)
                .filter_map(|problem| {
                    let range = problem.bytes(version, &text)?;
                    Some((problem.severity.as_str(), range))
                })
                .collect();
            // The worst one is on top.
            problems.sort_by_key(|(severity, _)| match *severity {
                "error" => 3,
                "warn" => 2,
                "info" => 1,
                _ => 0,
            });
            let status = &cx.theme().highlight_theme.style.status;
            marks.problems = (problems.into_iter())
                .map(|(severity, range)| {
                    let color = match severity {
                        "error" => status.error(cx),
                        "warn" => status.warning(cx),
                        "info" => status.info(cx),
                        _ => status.hint(cx),
                    };
                    (range, wave(color))
                })
                .collect();
        }
        marks.text = text;
        marks
    }

    /// The keyboard goes to the tab with a comparison.
    pub(super) fn focus_comparison(
        &mut self,
        version: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_mine = |tab: &Tab| match tab {
            Tab::Diff(diff, _) => diff.version == version,
            Tab::Changes(page) => page.list.comparison(version).is_some(),
            _ => false,
        };
        match self.tabs.iter().position(is_mine) {
            Some(ix) if self.active != self.entrance(ix, w, cx) => self.activate(ix, w, cx),
            _ => self.focus_editor(w, cx),
        }
    }

    /// The mouse goes down in a comparison.
    pub(super) fn comparison_pressed(
        &mut self,
        version: u64,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some([page, file]) = self.listed(version) {
            return self.press_change(page, file, event, w, cx);
        }
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = diff.state.clone();
        let hit = state.hit(event.position);
        let side = hit.as_ref().map(|hit| hit.side);
        let right = diff.right.clone();
        let side = side
            .or_else(|| state.half(event.position))
            .or_else(|| Some(state.numbered(event.position)?.0))
            .or(right.as_ref().map(|right| right.side));
        if let Some(side) = side {
            state.side.set(side);
            if diff.right_on(side).is_none() && diff.cells.is_none() {
                state.select.hold();
            }
            cx.notify();
        }
        // The rest is about the editor in front.
        self.focus_comparison(version, w, cx);
        match right.filter(|right| side == Some(right.side)) {
            Some(right) if event.button == MouseButton::Left => {
                right.number_pressed(&state, event, cx);
            }
            Some(_) => {}
            None => self.press_text(version, event, w, cx),
        }
    }

    /// The mouse goes down in the text of a comparison, or on the number of
    /// a line.
    pub(super) fn press_text(
        &mut self,
        version: u64,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = &diff.state;
        let hit = state.hit(event.position);
        let place = match &hit {
            Some(hit) => Some((hit.side, hit.line, hit.cursor)),
            None => (state.numbered(event.position)).map(|(side, line)| (side, line, 0)),
        };
        let Some((side, line, byte)) = place else {
            return;
        };
        let Some(doc) = diff.text(side) else { return };
        let Some(start) = line_start(doc.editor.read(cx).text(), line) else {
            return;
        };
        let (offset, editor) = (start + byte, doc.editor.clone());
        // Nothing can be inserted here, so a double click selects as usual.
        if event.button == MouseButton::Left
            && self.follows_links(event.modifiers, cx)
            && self.press_hint(editor.entity_id(), event, cx)
        {
            return;
        }
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = &diff.state;
        state.side.set(side);
        if event.button == MouseButton::Middle {
            let letter = hit.and_then(|hit| hit.letter);
            let place = select::middle::Place {
                side,
                at: offset,
                letter: letter.map(|letter| start + letter.start),
            };
            return self.press_middle(version, place, event, w, cx);
        }
        let swapped = self.adds_with_secondary();
        let click = match select::Click::of(event.modifiers, swapped, cx) {
            select::Click::Plain
                if event.click_count == 1 && self.compared_mouse(diff).selects_columns() =>
            {
                select::Click::Columns
            }
            click => click,
        };
        if event.button == MouseButton::Left {
            let separators = self.compared_separators(diff);
            let line = (hit.is_none(), click);
            let double = event.click_count == 2 && !event.modifiers.modified();
            let blocks = double && hit.is_some() && self.selects_blocks(diff);
            if !blocks || !diff.select_block(side, offset, cx) {
                diff.start_selecting((side, offset), event, line, &separators, cx);
            }
        } else if !diff.has_selected(side, offset, cx) {
            diff.set_cursor(side, offset, cx);
        }
        cx.notify();
        let Some(letter) = hit.map(|hit| hit.letter) else {
            return;
        };
        let modifiers = event.modifiers;
        let (opens, beside) = match swapped {
            true => (modifiers.alt, modifiers.secondary(cx)),
            false => (modifiers.secondary(cx), modifiers.alt),
        };
        if event.button == MouseButton::Left
            && opens
            && !modifiers.shift
            && let Some(letter) = letter
        {
            // A new tab can come in front before the button is up.
            if let Some(diff) = self.comparison(version) {
                diff.state.select.stop();
            }
            let at = start + letter.start;
            if !self.open_link_at(&editor, at, beside, w, cx) {
                self.go_to_name(offset, beside, cx);
            }
        }
        if event.button == MouseButton::Right {
            self.show_comparison_menu(version, event.position, w, cx);
        }
    }

    fn show_comparison_menu(
        &self,
        version: u64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut sides = self
            .comparison(version)
            .into_iter()
            .flat_map(DiffEditor::texts);
        if let Some(menu) = sides.find_map(|doc| {
            let editor = doc.editor.entity_id();
            self.hint_under(editor, at)?;
            self.hint_menu(editor)
        }) {
            return menu_key::show("comparison", menu, at, w, cx);
        }
        let is_front = self.front_comparison().map(|diff| diff.version) == Some(version);
        let mut menu = match is_front {
            true => self.contributed_menu(self.menu_mask(0, cx)),
            false => NativeMenu::new(),
        };
        for group in self.compared_text_menu(version, cx) {
            if !menu.is_empty() {
                menu = menu.separator();
            }
            for (title, id) in group {
                menu = menu.menu(title, Box::new(Cmd(id)));
            }
        }
        menu_key::show("comparison", menu, at, w, cx);
    }

    /// The menu of the comparison that has the keyboard, at its cursor.
    pub(in crate::workbench) fn comparison_menu_key(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(diff) = self.front_comparison() else {
            return false;
        };
        let is_mine = self.reads_comparison(w) && diff.texts.is_some();
        if is_mine {
            self.show_comparison_menu(diff.version, diff.below_cursor(cx), w, cx);
        }
        is_mine
    }

    /// Go to a place in the comparison in front, if its modified side is that
    /// file, as VS Code does.
    pub(in crate::workbench) fn reveal_compared(
        &mut self,
        path: &Path,
        at: Pos,
        cx: &mut Context<Self>,
    ) -> bool {
        // It can be the original, if somebody types there.
        if self.active_key() == Some(path) && self.groups.is_inner(self.active) {
            return self.reveal_right(at, cx);
        }
        let doc = match self.front_tab() {
            Some(Tab::Diff(diff, _)) => diff.modified_text(),
            _ => None,
        };
        doc.and_then(Document::key)
            .is_some_and(|key| subject(key) == path)
            && self.reveal_modified(at, cx)
    }

    /// Put the cursor somewhere in the modified side of the comparison in
    /// front.
    pub(in crate::workbench) fn reveal_modified(
        &mut self,
        at: Pos,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Diff(diff, _)) = self.front_tab() else {
            return false;
        };
        if diff.right_on(Side::New).is_some() {
            return self.reveal_right(at, cx);
        }
        let Some(doc) = diff.modified_text() else {
            return false;
        };
        let offset = at.byte(doc.editor.read(cx).text());
        diff.state.side.set(Side::New);
        diff.set_cursor(Side::New, offset, cx);
        diff.reveal(at, at, 2);
        cx.notify();
        true
    }

    /// The same for a selection.
    pub(in crate::workbench) fn select_modified(
        &mut self,
        start: Pos,
        end: Pos,
        cx: &mut Context<Self>,
    ) {
        if !self.reveal_modified(start, cx) || start == end {
            return;
        }
        let Some(Tab::Diff(diff, _)) = self.front_tab() else {
            return;
        };
        if let Some(editor) = self.modified_doc(diff).map(|doc| doc.editor.clone()) {
            editor.update(cx, |state, cx| {
                let [start, end] = [start, end].map(|at| at.byte(state.text()));
                state.set_selected_range_with_direction(start..end, false, cx);
            });
        }
    }

    /// The titles and commands of the menu for the text of a side, in groups.
    pub(in crate::workbench) fn compared_text_menu(
        &self,
        version: u64,
        cx: &App,
    ) -> Vec<Vec<(&'static str, &'static str)>> {
        let doc = self.comparison(version).and_then(DiffEditor::chosen_text);
        let ids: &[&str] = match doc.and_then(Document::key) {
            Some(_) => &["definition", "references"],
            None => &[],
        };
        let title = |id: &&'static str| {
            let command = COMMANDS.iter().find(|entry| entry.0 == *id);
            // The menu has no names of categories.
            command.map(|(_, title, _)| (title.trim_start_matches("Git: "), *id))
        };
        let link = ("Open Link", "editor.action.openLink");
        let mut places = Vec::from_iter(self.link_at_cursor(cx).then_some(link));
        places.extend(ids.iter().filter_map(title));
        let git = [
            "git.stageSelectedRanges",
            "git.unstageSelectedRanges",
            "git.revertSelectedRanges",
        ];
        let is_front = self.active_comparison().map(|diff| diff.version) == Some(version);
        let git = git.iter().filter(|id| self.partial_available(id));
        let git = git.filter_map(title).filter(|_| is_front);
        let mut groups = vec![
            places,
            git.collect(),
            vec![("Copy", select::COPY)],
            Vec::from_iter(title(&commands::OPEN_SIDE)),
            vec![("Command Palette...", "commands")],
        ];
        groups.retain(|group| !group.is_empty());
        groups
    }
}

/// Read the code of a side with the grammar of its language.
fn read_code(
    diff: &DiffEditor,
    side: Side,
    language: &str,
    text: &Rope,
    cx: &mut Context<Workbench>,
) {
    let version = diff.version;
    let mut colors = diff.state.colors[side.index()].borrow_mut();
    let Some(parse) = colors.parse(language, text) else {
        return;
    };
    let work = cx.background_spawn(async move { parse.run() });
    cx.spawn(async move |this, cx| {
        let done = work.await;
        let _ = this.update(cx, |app, cx| {
            if let Some(diff) = app.comparison(version) {
                diff.state.colors[side.index()].borrow_mut().parsed(done);
                cx.notify();
            }
        });
    })
    .detach();
}

fn wave(color: gpui::Hsla) -> HighlightStyle {
    HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(color),
            wavy: true,
        }),
        ..Default::default()
    }
}

/// All line endings of a comparison count the same. Editors have line feeds.
pub(super) fn plain(text: &str) -> String {
    match text.contains('\r') {
        true => text.replace("\r\n", "\n").replace('\r', "\n"),
        false => text.to_owned(),
    }
}
