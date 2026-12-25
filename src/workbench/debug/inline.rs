//! Breakpoints between the characters of a line, and the places where a
//! running debugger can take more of them. Also the marks beside the text.
use super::*;
use gpui::{
    Bounds, ContentMask, CursorStyle, EntityId, HitboxBehavior, IntoElement, TransformationMatrix,
    canvas, point, px, rgba, size,
};
use gpui_kit::component::input::{OverviewRulerDecoration, OverviewRulerLane, Rope, RopeExt};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
use std::collections::{HashMap, HashSet};

/// Characters that make room for an icon.
const ROOM: &str = "  ";

/// What the debugger said about the lines of one file.
#[derive(Default)]
struct Lines {
    version: u64,
    /// None while the answer is on its way.
    columns: HashMap<usize, Option<Vec<usize>>>,
}

#[derive(Default)]
pub(in crate::workbench) struct Places {
    session: Option<String>,
    files: HashMap<PathBuf, Lines>,
    /// The marks that every editor has made room for.
    shown: HashMap<EntityId, Vec<Mark>>,
    rulers: HashMap<EntityId, ruler::Ruler>,
    /// Whether each cell of a notebook has a column for icons.
    lanes: HashMap<EntityId, bool>,
}

impl Places {
    /// Whether the marks of a cell fit its column.
    pub(in crate::workbench) fn knows_lane(&self, editor: EntityId, lane: bool) -> bool {
        self.lanes.get(&editor) == Some(&lane)
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn has_ruler(&self, editor: EntityId) -> bool {
        self.rulers.contains_key(&editor)
    }

    pub(super) fn forget(&mut self) {
        self.session = None;
        self.files.clear();
    }
}

/// An icon before a character.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Mark {
    /// Counted from 1, in UTF-16 code units.
    pub line: usize,
    pub column: usize,
    offset: usize,
    /// The breakpoint, or none where one can be set.
    pub point: Option<String>,
    icon: &'static str,
    tone: Tone,
}

/// Where marks need room in the text.
fn places(marks: &[Mark]) -> Vec<(usize, usize)> {
    marks.iter().map(|mark| (mark.line, mark.column)).collect()
}

/// Which breakpoints and free places of one line get an icon in the text.
/// The breakpoint of the whole line has one only among others.
fn in_line<'a>(
    text: &str,
    points: &[&'a Breakpoint],
    places: &[usize],
) -> Vec<(usize, Option<&'a Breakpoint>)> {
    let blank = text.len() - text.trim_start().len();
    let first = text[..blank].encode_utf16().count() + 1;
    let last = text.trim_end().encode_utf16().count() + 1;
    let mut marks: Vec<_> = points
        .iter()
        .filter_map(|point| {
            let column = point.column?;
            (points.len() > 1 || column > first).then_some((column, Some(*point)))
        })
        .collect();
    let has_later = points
        .iter()
        .any(|point| point.column.unwrap_or(first) > first);
    for &place in places {
        let taken = marks.iter().any(|(column, _)| *column == place);
        if taken || place <= first && !has_later || place > last {
            continue;
        }
        let whole = points
            .iter()
            .find(|point| place == first && point.column.is_none());
        marks.push((place, whole.copied()));
    }
    marks.sort_by_key(|(column, _)| *column);
    marks
}

impl Debugger {
    fn marks(&self, path: &Path, version: u64, text: &Rope, with_places: bool) -> Vec<Mark> {
        let mut lines: Vec<_> = self
            .points
            .iter()
            .filter(|point| point.path == path && (1..=text.lines_len()).contains(&point.line))
            .map(|point| point.line)
            .collect();
        lines.dedup();
        let known = self
            .places
            .files
            .get(path)
            .filter(|lines| with_places && lines.version == version && self.takes_places());
        let mut marks = vec![];
        for line in lines {
            let points: Vec<_> = self.on_line(path, line).collect();
            let places = known.and_then(|lines| lines.columns.get(&line)?.as_deref());
            let row = text.slice_line(line - 1);
            for (column, point) in in_line(&row.to_string(), &points, places.unwrap_or_default()) {
                let (icon, tone) = point.map_or(("debug/outline.svg", Tone::Off), |p| {
                    p.mark(self.is_inactive)
                });
                let at = row.utf16_to_byte_idx((column - 1).min(row.byte_to_utf16_idx(row.len())));
                marks.push(Mark {
                    line,
                    column,
                    offset: text.line_start_offset(line - 1) + at,
                    point: point.map(|point| point.id.clone()),
                    icon,
                    tone,
                });
            }
        }
        marks
    }

    fn takes_places(&self) -> bool {
        self.session_id.is_some()
            && self.places.session == self.session_id
            && matches!(self.status, Status::Running | Status::Paused)
    }

    /// The lines of a file whose places nobody has asked for yet.
    fn ask(&mut self, path: &Path, version: u64) -> Vec<usize> {
        let mut wanted: Vec<_> = (self.points.iter())
            .filter(|point| point.path == path)
            .map(|point| point.line)
            .collect();
        if wanted.is_empty() {
            return wanted;
        }
        if self.places.session != self.session_id {
            self.places.files.clear();
            self.places.session.clone_from(&self.session_id);
        }
        if !self.takes_places() {
            return vec![];
        }
        let lines = self.places.files.entry(path.to_owned()).or_default();
        if lines.version != version {
            *lines = Lines {
                version,
                ..Lines::default()
            };
        }
        wanted.retain(|line| {
            let is_new = !lines.columns.contains_key(line);
            if is_new {
                lines.columns.insert(*line, None);
            }
            is_new
        });
        wanted
    }

    pub(super) fn receive_places(
        &mut self,
        session: &str,
        path: &Path,
        line: usize,
        columns: Vec<usize>,
    ) {
        if self.places.session.as_deref() == Some(session)
            && let Some(lines) = self.places.files.get_mut(path)
            && let Some(known) = lines.columns.get_mut(&line)
        {
            *known = Some(columns);
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn sync_debug_markers(&mut self, cx: &mut Context<Self>) {
        self.sync_points_presentation();
        self.settle_points();
        let ruler = theme::ink(cx, "debugIcon.breakpointForeground", 0xe51400ff, 0xe51400ff);
        let mut open = HashSet::new();
        let mut asks = vec![];
        let mut views = HashMap::<_, Vec<_>>::new();
        for view in self.linked_views() {
            let others = views.entry(view.owner.entity_id()).or_default();
            others.push(view.editor.clone());
            open.insert(view.editor.entity_id());
            let path = view.path.as_deref();
            let icons = self.settings.has_icon_column(path, &view.language);
            let points = self.debug.markers(path, icons, cx);
            view.debug_lines.set_provider(points, cx);
        }
        for tab in &self.tabs {
            let Some(editor) = tab.editor() else {
                continue;
            };
            let (path, language, rows) = if let Some(doc) = tab.doc() {
                let (path, language) = (doc.path.as_deref(), doc.language());
                let icons = self.settings.has_icon_column(path, language);
                doc.debug_lines
                    .set_provider(self.debug.markers(path, icons, cx), cx);
                let points = self.debug.points.iter();
                let rows = points
                    .filter(|point| path == Some(point.path.as_path()))
                    .map(|point| point.line);
                (path, language, rows.collect::<Vec<_>>())
            } else if let Tab::Virtual(doc) = tab
                && doc.debug_session.is_some()
            {
                let icons = self.settings.has_icon_column(None, &doc.language);
                doc.debug_lines
                    .set_provider(self.debug.source_markers(&doc.uri, icons, cx), cx);
                let points = self.debug.generated.iter();
                let rows = points
                    .filter(|point| point.uri == doc.uri)
                    .map(|point| point.binding.line);
                (None, doc.language.as_str(), rows.collect())
            } else {
                continue;
            };
            // Every editor of a file has the same marks.
            let mut editors = views.remove(&editor.entity_id()).unwrap_or_default();
            editors.push(editor.clone());
            open.extend(editors.iter().map(Entity::entity_id));
            let with_ruler =
                self.settings
                    .at(path, "debug.showBreakpointsInOverviewRuler", language)
                    == true;
            let rows = if with_ruler { rows } else { vec![] };
            let rulers = &mut self.debug.places.rulers;
            for editor in &editors {
                let id = editor.entity_id();
                if rows.is_empty() && !rulers.contains_key(&id) {
                    continue;
                }
                let text = editor.read(cx).text().clone();
                let marks = rows
                    .iter()
                    .filter(|line| (1..=text.lines_len()).contains(*line))
                    .map(|line| {
                        let range =
                            text.line_start_offset(line - 1)..text.line_end_offset(line - 1);
                        OverviewRulerDecoration::new(range)
                            .with_lane(OverviewRulerLane::Left)
                            .with_color(rgba(ruler).into())
                    })
                    .collect();
                let layer = rulers.entry(id).or_insert_with(|| {
                    editor.update(cx, |state, cx| ruler::Ruler::new(state, vec![], cx))
                });
                layer.set(marks, cx);
            }
            let (Some(path), Some(doc)) = (path, tab.doc()) else {
                continue;
            };
            if self.host.is_some() && self.shows_places(doc) {
                let lines = self.debug.ask(path, doc.version);
                if !lines.is_empty() {
                    asks.push((path.to_owned(), lines));
                }
            }
            let marks = self.marks_of(doc, cx);
            for editor in &editors {
                let shown = self.debug.places.shown.entry(editor.entity_id());
                let last = std::mem::replace(shown.or_default(), marks.clone());
                if places(&last) != places(&marks) {
                    editor.update(cx, |state, cx| state.refresh(cx));
                }
            }
        }
        self.debug.places.rulers.retain(|id, _| open.contains(id));
        self.mark_cells(&mut open, &mut asks, cx);
        self.debug.places.shown.retain(|id, _| open.contains(id));
        self.debug.places.lanes.retain(|id, _| open.contains(id));
        for id in open {
            self.debug.places.shown.entry(id).or_default();
        }
        self.sync_test_rulers(cx);
        for (path, lines) in asks {
            self.send(
                json!({"type":"debug","action":"locations","path":path,"lines":lines,
                "sessionId":self.debug.session_id}),
            );
        }
    }

    /// Bring the cells of notebooks up to date, in all their editors.
    fn mark_cells(
        &mut self,
        open: &mut HashSet<EntityId>,
        asks: &mut Vec<(PathBuf, Vec<usize>)>,
        cx: &mut Context<Self>,
    ) {
        for tab in &self.tabs {
            let Some(book) = tab.book() else { continue };
            let lanes = self.lanes(book.texts());
            for (doc, lane) in book.texts().zip(lanes) {
                let id = doc.editor.entity_id();
                open.insert(id);
                self.debug.places.lanes.insert(id, lane);
                let path = doc.source();
                doc.debug_lines
                    .set_provider(self.debug.markers(path, lane, cx), cx);
                if let Some(path) = path
                    && matches!(tab, Tab::Notebook(_))
                    && self.host.is_some()
                    && self.shows_places(doc)
                {
                    let lines = self.debug.ask(path, doc.version);
                    if !lines.is_empty() {
                        asks.push((path.to_owned(), lines));
                    }
                }
                let marks = self.marked(id).map(|doc| self.marks_of(doc, cx));
                let marks = marks.unwrap_or_default();
                let shown = self.debug.places.shown.entry(id).or_default();
                if places(shown) != places(&marks) {
                    doc.editor.update(cx, |state, cx| state.refresh(cx));
                }
                *shown = marks;
            }
        }
    }

    /// A new second editor of a file has the marks when it is drawn first.
    pub(in crate::workbench) fn sync_new_points(&mut self, cx: &mut Context<Self>) {
        let known = &self.debug.places.shown;
        let is_new = |view: &linked::View| !known.contains_key(&view.editor.entity_id());
        if self.linked_views().any(is_new) {
            self.sync_debug_markers(cx);
        }
    }

    /// The places on a line are others when its text changed.
    pub(in crate::workbench) fn points_edited(&mut self, cx: &mut Context<Self>) {
        if self.debug.takes_places() {
            self.sync_debug_markers(cx);
        }
    }

    fn marks_of(&self, doc: &Document, cx: &App) -> Vec<Mark> {
        let Some(path) = doc.source() else {
            return vec![];
        };
        let text = doc.editor.read(cx).text();
        self.debug
            .marks(path, doc.version, text, self.shows_places(doc))
    }

    fn shows_places(&self, doc: &Document) -> bool {
        let key = "debug.showInlineBreakpointCandidates";
        self.settings.at(doc.place(), key, doc.language()) != false
    }

    fn marked(&self, editor: EntityId) -> Option<&Document> {
        match self.tab_behind(editor) {
            Some(tab) => tab.doc(),
            None => self.cell_behind(editor),
        }
    }

    /// Where the text has room for icons, and how many characters wide it is.
    pub(in crate::workbench) fn point_rooms(
        &self,
        editor: EntityId,
        cx: &App,
    ) -> (Vec<usize>, usize) {
        let marks = self.marked(editor).map(|doc| self.marks_of(doc, cx));
        let marks = marks.unwrap_or_default();
        (marks.iter().map(|mark| mark.offset).collect(), ROOM.len())
    }

    /// Room in the text for the icons.
    pub(in crate::workbench) fn point_spaces(&self, editor: EntityId, cx: &App) -> Vec<InlayHint> {
        let marks = self.marked(editor).map(|doc| (doc, self.marks_of(doc, cx)));
        let Some((doc, marks)) = marks else {
            return vec![];
        };
        let text = doc.editor.read(cx).text();
        marks
            .iter()
            .map(|mark| {
                let row = text.slice_line(mark.line - 1);
                let at = mark.offset - text.line_start_offset(mark.line - 1);
                InlayHint {
                    position: Position::new(mark.line as u32 - 1, row.byte_to_char_idx(at) as u32),
                    label: InlayHintLabel::String(ROOM.into()),
                    // The cursor of the character is behind the icon.
                    kind: Some(InlayHintKind::PARAMETER),
                    tooltip: None,
                    padding_left: None,
                    padding_right: None,
                    text_edits: None,
                    data: None,
                }
            })
            .collect()
    }

    /// The icons over the text of an editor.
    pub(in crate::workbench) fn point_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let marks = self.marks_of(self.marked(editor.entity_id())?, cx);
        if marks.is_empty() {
            return None;
        }
        let (state, view) = (editor.clone(), editor.clone());
        let owner = cx.weak_entity();
        Some(
            canvas(
                move |_, w, cx| {
                    let editor = state.read(cx);
                    let area = editor.input_bounds();
                    let place = |mark: &Mark| {
                        let at = editor.range_to_bounds(&(mark.offset..mark.offset))?;
                        let side = (editor.line_height()? * 0.72).min(px(15.));
                        let corner = point(
                            at.left() - side - px(1.),
                            at.top() + (at.size.height - side) / 2.,
                        );
                        area.contains(&at.center())
                            .then(|| Bounds::new(corner, size(side, side)))
                    };
                    let found: Vec<_> = marks
                        .iter()
                        .filter_map(|mark| Some((mark.clone(), place(mark)?)))
                        .collect();
                    found
                        .into_iter()
                        .map(|(mark, bounds)| {
                            (
                                mark,
                                bounds,
                                w.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
                            )
                        })
                        .collect::<Vec<_>>()
                },
                move |_, marks, w, cx| {
                    let mask = ContentMask {
                        bounds: view.read(cx).input_bounds(),
                    };
                    let editor = view.entity_id();
                    for (mark, bounds, hitbox) in marks {
                        w.with_content_mask(Some(mask), |w| {
                            let _ = w.paint_svg(
                                bounds,
                                mark.icon.into(),
                                Some(points::glyph(mark.icon)),
                                TransformationMatrix::default(),
                                rgb(mark.tone.color(cx)).into(),
                                cx,
                            );
                        });
                        w.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                        let owner = owner.clone();
                        w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                            if phase.capture() && hitbox.is_hovered(w) {
                                cx.stop_propagation();
                                let _ = owner.update(cx, |app, cx| {
                                    app.inline_click(editor, &mark, event.button, w, cx);
                                });
                            }
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    fn inline_click(
        &mut self,
        editor: EntityId,
        mark: &Mark,
        button: MouseButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.marked(editor).and_then(Document::source);
        let Some(path) = path.map(Path::to_owned) else {
            return;
        };
        let point = mark.point.as_deref().and_then(|id| self.debug.point(id));
        // The breakpoint is gone, but the icon was not drawn again yet.
        if point.is_none() && mark.point.is_some() {
            return;
        }
        let column = (mark.column > 1).then_some(mark.column);
        match (button, point) {
            (MouseButton::Right, point) => {
                let points = Vec::from_iter(point);
                let menu = self.point_menu(&points, &path, mark.line, column, cx);
                menu.show(window.mouse_position(), window, cx);
            }
            (MouseButton::Left, Some(point)) => {
                let ids = vec![point.id.clone()];
                let change = if point.enabled {
                    Change::remove(ids)
                } else {
                    self.debug.switch(&ids, true)
                };
                self.change_points(&change, cx);
            }
            (MouseButton::Left, None) => {
                let point = Breakpoint {
                    column,
                    ..Breakpoint::new(path, mark.line)
                };
                self.change_points(&Change::add(point), cx);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(column: Option<usize>) -> Breakpoint {
        Breakpoint {
            column,
            ..Breakpoint::new("a.js".into(), 1)
        }
    }

    fn shown(text: &str, points: &[&Breakpoint], places: &[usize]) -> Vec<(usize, bool)> {
        in_line(text, points, places)
            .iter()
            .map(|(column, point)| (*column, point.is_some()))
            .collect()
    }

    #[test]
    fn a_line_shows_places_and_only_the_breakpoints_that_have_one() {
        let text = "  f(g(x)); ";
        let (whole, start, inside) = (point(None), point(Some(3)), point(Some(5)));
        assert_eq!(shown(text, &[&whole], &[]), []);
        assert_eq!(shown(text, &[&start], &[]), []);
        assert_eq!(shown(text, &[&inside], &[]), [(5, true)]);
        assert_eq!(shown(text, &[&start, &inside], &[]), [(3, true), (5, true)]);
        // The place at the start is the breakpoint of the line itself.
        assert_eq!(shown(text, &[&whole], &[3, 5, 40]), [(5, false)]);
        assert_eq!(
            shown(text, &[&whole, &inside], &[3, 5, 7]),
            [(3, true), (5, true), (7, false)]
        );
        assert_eq!(
            shown(text, &[&inside], &[1, 3]),
            [(1, false), (3, false), (5, true)]
        );
    }

    #[test]
    fn places_belong_to_one_program_and_one_text() {
        let mut debug = Debugger {
            points: vec![point(None)],
            session_id: Some("one".into()),
            status: Status::Starting,
            ..Default::default()
        };
        let path = Path::new("a.js");
        let text = Rope::from("😀 f(x)");
        assert!(debug.ask(path, 1).is_empty());
        debug.status = Status::Running;
        assert_eq!(debug.ask(path, 1), [1]);
        assert!(debug.ask(path, 1).is_empty());
        debug.receive_places("two", path, 1, vec![4]);
        assert!(debug.marks(path, 1, &text, true).is_empty());
        debug.receive_places("one", path, 1, vec![4]);
        let marks = debug.marks(path, 1, &text, true);
        assert_eq!((marks[0].column, marks[0].offset), (4, 5));
        assert_eq!(marks[0].point, None);
        assert!(debug.marks(path, 1, &text, false).is_empty());
        assert!(debug.marks(path, 2, &text, true).is_empty());
        assert_eq!(debug.ask(path, 2), [1]);
        debug.receive_places("one", path, 1, vec![4]);
        debug.session_id = Some("two".into());
        assert!(debug.marks(path, 2, &text, true).is_empty());
        assert_eq!(debug.ask(path, 2), [1]);
    }
}
