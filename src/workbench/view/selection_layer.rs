//! Shows what is selected in an editor, other places with the same text, and
//! what its find box has found. The component draws selections with square
//! corners, only while it has the focus, and in the color of found text.
use super::*;
use cursor_motion::words::{Kind, classify};
use finder::Finder;
use fonts::Letters;
use gpui::{
    App, BorderStyle, Bounds, ContentMask, EntityId, HighlightStyle, PathBuilder, Pixels, Point,
    WeakEntity, canvas, fill, outline, point, rgba,
};
use gpui_kit::component::input::{
    OverviewRulerDecoration, Rope, RopeExt, TextDecoration, TextDecorationCollection,
};
use multi_cursor::Made;
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// More places than these have no mark, as in VS Code.
pub(in crate::workbench) const MOST_ECHOES: usize = 999;
/// A longer document has no marks for the selected text.
const MOST_BYTES: usize = 20_000_000;

const RADIUS: f32 = 3.;

/// A part of one row on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Piece {
    left: Pixels,
    right: Pixels,
    top: Pixels,
    bottom: Pixels,
}

impl Piece {
    pub(in crate::workbench) fn new(bounds: Bounds<Pixels>) -> Self {
        Self {
            left: bounds.left(),
            right: bounds.right(),
            top: bounds.top(),
            bottom: bounds.bottom(),
        }
    }

    fn touches(&self, below: &Self) -> bool {
        self.bottom == below.top && self.left < below.right && below.left < self.right
    }

    pub(in crate::workbench) fn bounds(&self) -> Bounds<Pixels> {
        Bounds::from_corners(point(self.left, self.top), point(self.right, self.bottom))
    }
}

/// The corners around pieces that touch each other, clockwise from the top
/// left. Edges that are closer than `snap` become one.
fn corners(pieces: &[Piece], snap: Pixels) -> Vec<Point<Pixels>> {
    let mut pieces = pieces.to_vec();
    for ix in 1..pieces.len() {
        let above = pieces[ix - 1];
        let piece = &mut pieces[ix];
        if (piece.left - above.left).abs() < snap {
            piece.left = above.left;
        }
        if (piece.right - above.right).abs() < snap {
            piece.right = above.right;
        }
    }
    let mut points: Vec<Point<Pixels>> = Vec::with_capacity(pieces.len() * 4);
    let mut add = |x: Pixels, y: Pixels| {
        let next = point(x, y);
        // Leave out what lies on a straight line.
        if let [.., a, b] = points[..]
            && (a.x == b.x && b.x == x || a.y == b.y && b.y == y)
        {
            points.pop();
        }
        if points.last() != Some(&next) {
            points.push(next);
        }
    };
    for piece in &pieces {
        add(piece.right, piece.top);
        add(piece.right, piece.bottom);
    }
    for piece in pieces.iter().rev() {
        add(piece.left, piece.bottom);
        add(piece.left, piece.top);
    }
    points
}

/// Where a rounded corner starts and ends.
fn bend(points: &[Point<Pixels>], ix: usize) -> (Point<Pixels>, Point<Pixels>) {
    let count = points.len();
    let at = points[ix];
    let toward = |other: Point<Pixels>| {
        let (x, y) = (f32::from(other.x - at.x), f32::from(other.y - at.y));
        let length = x.abs() + y.abs();
        let step = RADIUS.min(length / 2.) / length.max(f32::EPSILON);
        at + point(px(x * step), px(y * step))
    };
    (
        toward(points[(ix + count - 1) % count]),
        toward(points[(ix + 1) % count]),
    )
}

fn shape(points: &[Point<Pixels>]) -> Option<gpui::Path> {
    let mut path = PathBuilder::fill();
    for ix in 0..points.len() {
        let (from, to) = bend(points, ix);
        if ix == 0 {
            path.move_to(from);
        } else {
            path.line_to(from);
        }
        path.curve_to(to, points[ix]);
    }
    path.close();
    path.build().ok()
}

/// The rows that are on the screen, with the text they start and end with.
pub(in crate::workbench) struct Rows<'a> {
    editor: &'a EditorState,
    rows: Vec<(Range<usize>, bool)>,
    letters: &'a Letters,
    space: Pixels,
}

impl<'a> Rows<'a> {
    pub(in crate::workbench) fn new(
        editor: &'a EditorState,
        letters: &'a Letters,
        w: &Window,
    ) -> Self {
        let map = editor.display_map();
        let text = editor.text();
        let mut rows = Vec::new();
        for line in editor
            .visible_row_range()
            .into_iter()
            .flat_map(|rows| guide_layer::visible_rows(editor, rows))
        {
            let Some(span) = map.buffer_line_to_display_row_range(line) else {
                continue;
            };
            let end = text.line_end_offset(line);
            for row in span.clone() {
                let start = map.display_row_column_to_offset(row, 0);
                let is_last = row + 1 == span.end;
                let end = if is_last {
                    end
                } else {
                    map.display_row_column_to_offset(row + 1, 0)
                };
                rows.push((start..end, is_last));
            }
        }
        Self {
            editor,
            rows,
            letters,
            space: letters.width(' ', w),
        }
    }

    /// Leave out what is beside the window in very long rows.
    pub(super) fn cut(mut self, clip: Bounds<Pixels>) -> Self {
        const LONG: usize = 1000;
        let (editor, text) = (self.editor, self.editor.text());
        for (row, is_last) in self.rows.iter_mut().filter(|(row, _)| row.len() > LONG) {
            let Some(place) = editor.range_to_bounds(&(row.start..row.start)) else {
                continue;
            };
            let y = place.center().y;
            let y = y.min(clip.bottom() - px(1.)).max(clip.top());
            let at = |x| editor.index_for_mouse_position(point(x, y)).0;
            let start = text.floor_char_boundary(at(clip.left()).saturating_sub(4));
            let end = text.ceil_char_boundary((at(clip.right()) + 4).min(text.len()));
            let shown = start.max(row.start)..end.min(row.end);
            if shown.start < shown.end {
                *is_last |= shown.end < row.end;
                *row = shown;
            }
        }
        self
    }

    pub(super) fn text(&self) -> &'a Rope {
        self.editor.text()
    }

    /// The place between two letters, if it is on the screen.
    pub(super) fn caret(&self, at: usize) -> Option<Bounds<Pixels>> {
        let row = self.rows.partition_point(|(row, _)| row.end < at);
        self.rows.get(row).filter(|(row, _)| row.start <= at)?;
        self.editor.range_to_bounds(&(at..at))
    }

    /// The rows that a range touches, from one side of an area to the other.
    pub(super) fn across(&self, range: &Range<usize>, area: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
        let first = self.rows.partition_point(|(row, _)| row.end < range.start);
        self.rows[first..]
            .iter()
            .take_while(|(row, _)| row.start <= range.end)
            // The end of a wrapped row is also the start of the next one.
            .filter(|(row, is_last)| *is_last || row.end > range.start)
            .filter_map(|(row, _)| {
                let place = self.editor.range_to_bounds(&(row.start..row.start))?;
                let from = point(area.left(), place.top());
                Some(Bounds::from_corners(
                    from,
                    point(area.right(), place.bottom()),
                ))
            })
            .collect()
    }

    /// The parts of the rows that a range covers. A line break inside it can
    /// look like a space.
    pub(in crate::workbench) fn pieces(
        &self,
        range: &Range<usize>,
        with_breaks: bool,
        w: &Window,
    ) -> Vec<Piece> {
        let first = self.rows.partition_point(|(row, _)| row.end < range.start);
        let place = |at: usize| self.editor.range_to_bounds(&(at..at));
        self.rows[first..]
            .iter()
            .take_while(|(row, _)| row.start <= range.end)
            .filter_map(|(row, is_last)| {
                let (start, end) = (range.start.max(row.start), range.end.min(row.end));
                let breaks = with_breaks && *is_last && range.end > row.end;
                if start >= end && !breaks {
                    return None;
                }
                let from = place(start)?;
                let right = if end < row.end || *is_last {
                    place(end)?.left()
                } else {
                    // The next place is already on the row below.
                    let rope = self.editor.text();
                    let last = rope.char_at(end.saturating_sub(1).max(start))?;
                    let at = end - last.len_utf8().min(end - start);
                    place(at)?.left() + self.letters.width(last, w)
                };
                Some(Piece {
                    left: from.left(),
                    right: right + if breaks { self.space } else { px(0.) },
                    top: from.top(),
                    bottom: from.bottom(),
                })
            })
            .collect()
    }

    fn paint(&self, range: &Range<usize>, look: Look, w: &mut Window) {
        paint_pieces(self.pieces(range, true, w), look, self.space, w);
    }

    /// The text from the first row to the last one.
    pub(super) fn shown(&self) -> Range<usize> {
        let start = self.rows.first().map_or(0, |(row, _)| row.start);
        start..self.rows.last().map_or(0, |(row, _)| row.end)
    }

    /// Names that have no letters yet still have a thin mark.
    fn paint_names(&self, names: &[Range<usize>], color: u32, w: &mut Window) {
        self.paint_all(names.iter(), |_| Look::Plain(color), w);
        for name in names.iter().filter(|name| name.is_empty()) {
            if let Some(mut mark) = self.editor.range_to_bounds(name) {
                mark.size.width = px(1.);
                w.paint_quad(fill(mark, rgba(color)));
            }
        }
    }

    /// Fill the lines that a range touches from one side to the other.
    fn paint_lines(&self, range: &Range<usize>, area: Bounds<Pixels>, color: u32, w: &mut Window) {
        for (row, _) in &self.rows {
            if row.end >= range.start
                && row.start <= range.end
                && let Some(place) = self.editor.range_to_bounds(&(row.start..row.start))
            {
                let from = point(area.left(), place.top());
                let to = point(area.right(), place.bottom());
                w.paint_quad(fill(Bounds::from_corners(from, to), rgba(color)));
            }
        }
    }

    fn paint_all<'r>(
        &self,
        ranges: impl Iterator<Item = &'r Range<usize>>,
        look: impl Fn(&Range<usize>) -> Look,
        w: &mut Window,
    ) {
        let shown = self.shown();
        for range in ranges.filter(|r| r.end >= shown.start && r.start <= shown.end) {
            self.paint(range, look(range), w);
        }
    }
}

/// Paint what a range covers, in the order of its rows. `space` is as wide as a
/// blank.
pub(in crate::workbench) fn paint_pieces(
    pieces: Vec<Piece>,
    look: Look,
    space: Pixels,
    w: &mut Window,
) {
    let (color, radius) = match look {
        Look::Plain(color) => (color, 0.),
        Look::Round(color) => (color, RADIUS),
        Look::Frame(color, width, style) => {
            for piece in pieces {
                let frame = outline(piece.bounds(), rgba(color), style);
                w.paint_quad(frame.border_widths(px(width)));
            }
            return;
        }
    };
    if color & 0xff == 0 {
        return;
    }
    for group in pieces.chunk_by(Piece::touches) {
        if group.len() > 1 && radius > 0. {
            if let Some(path) = shape(&corners(group, space / 4.)) {
                w.paint_path(path, rgba(color));
            }
            continue;
        }
        for piece in group {
            w.paint_quad(fill(piece.bounds(), rgba(color)).corner_radii(px(radius)));
        }
    }
}

/// The color behind names that change together.
fn linked_ink(cx: &App) -> u32 {
    let usual = match cx.global::<theme::Active>().kind.as_str() {
        "hcLight" => 0xffffffff,
        _ => 0xff00004d,
    };
    theme::ink(cx, "editor.linkedEditingBackground", usual, usual)
}

#[derive(Clone, Copy)]
pub(in crate::workbench) enum Look {
    Plain(u32),
    Round(u32),
    Frame(u32, f32, BorderStyle),
}

/// The colors of the theme. High contrast has frames in place of most fills.
pub(in crate::workbench) struct Colors {
    selection: u32,
    pub echo: Look,
    pub found: Look,
    pub current: Look,
    /// The lines that a search stays in, and the line of the current match.
    scope: u32,
    line: u32,
    pub hover: u32,
}

/// The color of selected letters, if the theme or high contrast has one.
pub(in crate::workbench) fn chosen_letters(cx: &App) -> Option<u32> {
    let usual = match cx.global::<theme::Active>().kind.as_str() {
        "hcDark" => Some(0x000000ff),
        "hcLight" => Some(0xffffffff),
        _ => None,
    };
    let named = theme::named_color(cx, "editor.selectionForeground", 0);
    named.map(|color| color << 8 | 0xff).or(usual)
}

impl Colors {
    pub(in crate::workbench) fn selected(&self, rounded: bool) -> Look {
        match rounded {
            true => Look::Round(self.selection),
            false => Look::Plain(self.selection),
        }
    }

    /// Also says whether selections are round.
    pub(in crate::workbench) fn new(focused: bool, rounded: bool, cx: &App) -> (Self, bool) {
        let kind = cx.global::<theme::Active>().kind.as_str();
        let frame = match kind {
            "hcDark" => Some(0xf38518ff),
            "hcLight" => Some(0x0f4a85ff),
            _ => None,
        };
        let ink = |key, dark, light| theme::ink(cx, key, dark, light);
        let mark = |fill, border, dark, light, width, style| {
            let border = ink(border, frame.unwrap_or(0), frame.unwrap_or(0));
            match border & 0xff {
                0 => Look::Plain(ink(fill, dark, light)),
                _ => Look::Frame(border, width, style),
            }
        };
        let selection = ink("editor.selectionBackground", 0x264f78ff, 0xadd6ffff);
        let share = if kind == "hcDark" { 0.7 } else { 0.5 };
        let faint = selection & !0xff | (f64::from(selection & 0xff) * share) as u32;
        let colors = Self {
            selection: if focused {
                selection
            } else {
                ink("editor.inactiveSelectionBackground", faint, faint)
            },
            echo: mark(
                "editor.selectionHighlightBackground",
                "editor.selectionHighlightBorder",
                0xadd6ff26,
                0xadd6ff80,
                1.,
                BorderStyle::Dashed,
            ),
            found: mark(
                "editor.findMatchHighlightBackground",
                "editor.findMatchHighlightBorder",
                0xea5c0055,
                0xea5c0055,
                1.,
                BorderStyle::Dashed,
            ),
            current: mark(
                "editor.findMatchBackground",
                "editor.findMatchBorder",
                0x515c6aff,
                0xa8ac94ff,
                2.,
                BorderStyle::Solid,
            ),
            scope: ink(
                "editor.findRangeHighlightBackground",
                0x3a3d4166,
                0xb4b4b44d,
            ),
            line: ink("editor.rangeHighlightBackground", 0xffffff0b, 0xfdff0033),
            hover: ink("editor.hoverHighlightBackground", 0x264f7840, 0xadd6ff26),
        };
        (colors, rounded && frame.is_none())
    }
}

/// Where the settings want marks for the selected text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Rule {
    /// None does the same as the find box.
    pub case: Option<bool>,
    /// Also if it has more than one line.
    lines: bool,
    /// The number of UTF-16 units, or 0 for all.
    longest: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Style {
    pub rounded: bool,
    pub echo: Option<Rule>,
}

impl settings::Settings {
    /// How to compare selected text with the rest of a document.
    pub(in crate::workbench) fn matches_case(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> Option<bool> {
        match self
            .at(path, "editor.selectedTextMatchMode", language)
            .as_str()
        {
            Some("caseSensitive") => Some(true),
            Some("caseInsensitive") => Some(false),
            _ => None,
        }
    }

    pub(in crate::workbench) fn selection_style(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> Style {
        let get = |key| self.at(path, key, language);
        let longest = get("editor.selectionHighlightMaxLength").as_u64();
        Style {
            rounded: get("editor.roundedSelection") != false,
            echo: (get("editor.selectionHighlight") != false).then(|| Rule {
                case: self.matches_case(path, language),
                lines: get("editor.selectionHighlightMultiline") == true,
                longest: longest.map_or(200, |longest| longest as usize),
            }),
        }
    }
}

/// A text to look for.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Needle {
    pub text: String,
    pub case: bool,
    /// Only whole words, which end at these characters.
    pub whole: Option<Rc<str>>,
}

impl Needle {
    /// What is selected, unless the settings leave it out or the find widget
    /// marks the same text.
    pub fn selected(
        editor: &EditorState,
        rule: Rule,
        whole: Option<Rc<str>>,
        found: Option<&str>,
    ) -> Option<Self> {
        let selections = editor.selections();
        let text = editor.text();
        let (first, _) = selections.first()?;
        let row = |at| text.offset_to_point(at).row;
        let too_long = rule.longest > 0 && first.len() > rule.longest * 4;
        if first.is_empty() || too_long || !rule.lines && row(first.start) != row(first.end) {
            return None;
        }
        let case = rule.case == Some(true);
        let read = |range: &Range<usize>| text.slice(range.clone()).to_string();
        let fold = |text: String| if case { text } else { text.to_lowercase() };
        let needle = read(first);
        let same = fold(needle.clone());
        let is_blank = needle.chars().all(|c| matches!(c, ' ' | '\t'));
        if is_blank
            || rule.longest > 0 && needle.encode_utf16().count() > rule.longest
            || selections[1..]
                .iter()
                .any(|(range, _)| range.is_empty() || fold(read(range)) != same)
            || found.is_some_and(|text| fold(text.to_owned()) == same)
        {
            return None;
        }
        Some(Self {
            text: needle,
            case,
            whole,
        })
    }

    /// Where the text is in a part of a document.
    pub fn find<'t>(
        &'t self,
        text: &'t str,
        within: Range<usize>,
    ) -> impl Iterator<Item = Range<usize>> + 't {
        let pattern = (!self.case).then(|| {
            regex::RegexBuilder::new(&regex::escape(&self.text))
                .case_insensitive(true)
                .size_limit(usize::MAX)
                .build()
        });
        let part = &text[..within.end];
        let mut from = within.start;
        std::iter::from_fn(move || {
            if self.text.is_empty() {
                return None;
            }
            loop {
                let hit = match &pattern {
                    Some(pattern) => pattern.as_ref().ok()?.find_at(part, from)?.range(),
                    None => {
                        let start = from + part[from..].find(&self.text)?;
                        start..start + self.text.len()
                    }
                };
                from = hit.end;
                if (self.whole.as_ref()).is_none_or(|ends| is_whole(text, &hit, ends)) {
                    return Some(hit);
                }
            }
        })
    }
}

fn is_whole(text: &str, range: &Range<usize>, separators: &str) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| classify(c, separators) == Kind::Regular);
    let found = &text[range.clone()];
    let ends = |outer, inner| !is_word(outer) || !is_word(inner);
    ends(
        text[..range.start].chars().next_back(),
        found.chars().next(),
    ) && ends(text[range.end..].chars().next(), found.chars().next_back())
}

/// Leaves out what the selections cover. Both are in document order.
fn outside(found: &[Range<usize>], selections: &[Range<usize>]) -> Vec<Range<usize>> {
    let covers = |range: &Range<usize>| {
        let next = selections.partition_point(|s| s.end <= range.start);
        selections.get(next).is_some_and(|s| s.start < range.end)
    };
    found
        .iter()
        .filter(|range| !covers(range))
        .cloned()
        .collect()
}

/// The same text in one editor.
struct Echo {
    editor: WeakEntity<EditorState>,
    text: Rope,
    needle: Option<Needle>,
    found: Vec<Range<usize>>,
    /// Those that are not selected.
    shown: Vec<Range<usize>>,
    ruler: ruler::Ruler,
    letters: TextDecorationCollection,
    colored: (Option<u32>, Vec<Range<usize>>),
}

impl Echo {
    fn new(state: &Entity<EditorState>, cx: &mut App) -> Self {
        let editor = state.downgrade();
        state.update(cx, |state, cx| Self {
            editor,
            text: Rope::new(),
            needle: None,
            found: Vec::new(),
            shown: Vec::new(),
            ruler: ruler::Ruler::new(state, vec![], cx),
            letters: state.create_decorations_collection(vec![], cx),
            colored: (None, Vec::new()),
        })
    }

    fn sync(
        &mut self,
        text: Rope,
        needle: Option<Needle>,
        mut selections: Vec<Range<usize>>,
        ink: Option<u32>,
        cx: &mut App,
    ) {
        selections.sort_unstable_by_key(|range| range.start);
        let is_known = self.needle == needle && (needle.is_none() || self.text == text);
        if !is_known {
            self.found = match &needle {
                Some(needle) => {
                    let text = text.to_string();
                    let hits = needle.find(&text, 0..text.len());
                    hits.take(MOST_ECHOES).collect()
                }
                None => Vec::new(),
            };
            (self.needle, self.text) = (needle, text);
        }
        let shown = outside(&self.found, &selections);
        if self.shown != shown {
            let color = theme::ink(
                cx,
                "editorOverviewRuler.selectionHighlightForeground",
                0xa0a0a0cc,
                0xa0a0a0cc,
            );
            let mark = |range: &Range<usize>| {
                OverviewRulerDecoration::new(range.clone()).with_color(rgba(color).into())
            };
            self.ruler.set(shown.iter().map(mark).collect(), cx);
            self.shown = shown;
        }
        let colored = (ink, ink.map_or_else(Vec::new, |_| selections));
        if self.colored != colored {
            let style = HighlightStyle {
                color: ink.map(|ink| rgba(ink).into()),
                ..Default::default()
            };
            let color = |range: &Range<usize>| TextDecoration::new(range.clone(), style);
            self.letters.set(colored.1.iter().map(color).collect(), cx);
            self.colored = colored;
        }
    }
}

/// The same text in every editor of a window.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Echoes(
    Rc<RefCell<HashMap<EntityId, Echo>>>,
    Rc<RefCell<Option<(EntityId, Made)>>>,
);

impl Echoes {
    /// What the last command for several cursors left in an editor.
    pub(in crate::workbench) fn made(&self, editor: EntityId) -> Option<Made> {
        let made = self.1.borrow();
        made.as_ref()
            .filter(|(id, _)| *id == editor)
            .map(|(_, made)| made.clone())
    }

    pub(in crate::workbench) fn keep(&self, editor: EntityId, made: Made) {
        self.1.replace(Some((editor, made)));
    }

    /// Forget it when something else made the selections.
    fn check(&self, editor: EntityId, selections: &[(Range<usize>, bool)]) {
        let mut kept = self.1.borrow_mut();
        if let Some((id, made)) = &mut *kept
            && *id == editor
            && !made.follow(selections)
        {
            *kept = None;
        }
    }

    pub(in crate::workbench) fn sync(
        &self,
        state: &Entity<EditorState>,
        mut rule: Option<Rule>,
        searched: Option<&str>,
        cx: &mut App,
    ) {
        let editor = state.read(cx);
        self.check(state.entity_id(), &editor.selections());
        let made = self.made(state.entity_id());
        let needle = made
            .as_ref()
            .and_then(|made| made.needle(&editor.selections()));
        // Marks are where the next command would look.
        let mut whole = needle.and_then(|needle| needle.whole.clone());
        let is_word = whole.is_some();
        let finder = finder::of(state.entity_id(), cx);
        if let Some(rule) = &mut rule {
            if rule.case.is_none() && !is_word {
                whole = finder::whole(state, cx);
            }
            let same = || is_word || finder::matches_case(state, cx);
            rule.case = Some(rule.case.unwrap_or_else(same));
        }
        let small = editor.text().len() <= MOST_BYTES;
        let needle = rule.filter(|_| small).and_then(|rule| {
            let session = editor.search_session();
            let found = match &finder {
                Some(finder) => finder.read(cx).shown_text(),
                None => searched.or(session.is_active().then_some(session.query.as_str())),
            };
            Needle::selected(editor, rule, whole, found.filter(|_| !is_word))
        });
        let selections = editor
            .selections()
            .into_iter()
            .map(|(range, _)| range)
            .filter(|range| !range.is_empty())
            .collect::<Vec<_>>();
        let ink = chosen_letters(cx).filter(|_| !selections.is_empty());
        let text = editor.text().clone();
        let mut all = self.0.borrow_mut();
        if !all.contains_key(&state.entity_id()) {
            if needle.is_none() && ink.is_none() {
                return;
            }
            all.retain(|_, echo| echo.editor.upgrade().is_some());
            all.insert(state.entity_id(), Echo::new(state, cx));
        }
        if let Some(echo) = all.get_mut(&state.entity_id()) {
            echo.sync(text, needle, selections, ink, cx);
        }
    }

    /// Other places with the selected text.
    pub(in crate::workbench) fn shown(&self, editor: EntityId) -> Vec<Range<usize>> {
        let all = self.0.borrow();
        all.get(&editor)
            .map_or_else(Vec::new, |echo| echo.shown.clone())
    }
}

/// Other text to mark: what a hover belongs to, and names that change together.
#[derive(Default)]
pub(in crate::workbench) struct Marked {
    pub hovered: Option<Range<usize>>,
    pub names: Vec<Range<usize>>,
    /// What the chosen code action is about.
    pub acted: Vec<Range<usize>>,
    /// The search of a notebook, whose cells have no find widget of their own.
    pub found: Option<Found>,
    /// Whether a cell with the keyboard also types here.
    pub follows: bool,
}

/// What a search shows in an editor.
pub(in crate::workbench) struct Found {
    pub text: SharedString,
    pub all: Vec<Range<usize>>,
    pub current: Option<Range<usize>>,
    pub scopes: Vec<Range<usize>>,
}

/// Place this in front of the editor, so that it is behind the text.
pub(in crate::workbench) fn layer(
    state: &Entity<EditorState>,
    letters: Letters,
    style: Style,
    echoes: &Echoes,
    marked: Marked,
) -> impl IntoElement + use<> {
    let (editor, state) = (state.clone(), state.clone());
    let (update, echoes) = (echoes.clone(), echoes.clone());
    let searched = marked.found.as_ref().map(|found| found.text.clone());
    canvas(
        move |_, _, cx| update.sync(&editor, style.echo, searched.as_deref(), cx),
        move |_, _, w, cx| paint(&state, &letters, style, &echoes, &marked, w, cx),
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn paint(
    state: &Entity<EditorState>,
    letters: &Letters,
    style: Style,
    echoes: &Echoes,
    marked: &Marked,
    w: &mut Window,
    cx: &App,
) {
    let Marked {
        hovered,
        names,
        acted,
        found: other,
        follows,
    } = marked;
    let editor = state.read(cx);
    let finder = finder::of(state.entity_id(), cx);
    let finder = finder.as_ref().map(|finder| finder.read(cx));
    let session = editor.search_session();
    let theirs = session.matcher.matched_ranges();
    let (found, current) = match finder {
        Some(finder) => finder.found(),
        None if let Some(other) = other => (&other.all[..], other.current.as_ref()),
        None if session.is_active() => {
            let current = session.matcher.current();
            (&theirs[..], current.and_then(|index| theirs.get(index)))
        }
        None => (&[][..], None),
    };
    let others = other.as_ref().map_or(&[][..], |found| &found.scopes);
    let scopes = finder.map_or(others, Finder::scopes);
    let selections = editor.selections();
    let is_empty = selections.iter().all(|(range, _)| range.is_empty());
    let is_plain = found.is_empty() && scopes.is_empty() && names.is_empty();
    if is_empty && is_plain && hovered.is_none() && acted.is_empty() {
        return;
    }
    let Some(layout) = guide_layer::Layout::new(editor, letters, w) else {
        return;
    };
    let focused = *follows || lines::is_focused(editor, w, cx);
    let (colors, rounded) = Colors::new(focused, style.rounded, cx);
    let rows = Rows::new(editor, letters, w);
    let mask = ContentMask {
        bounds: layout.clip,
    };
    w.with_content_mask(Some(mask), |w| {
        for scope in scopes {
            rows.paint_lines(scope, layout.clip, colors.scope, w);
        }
        // Notebooks mark only the match itself.
        if let Some(current) = current.filter(|_| finder.is_some()) {
            rows.paint_lines(current, layout.clip, colors.line, w);
        }
        let echoes = echoes.shown(state.entity_id());
        rows.paint_all(echoes.iter(), |_| colors.echo, w);
        let look = |range: &Range<usize>| match current == Some(range) {
            true => colors.current,
            false => colors.found,
        };
        rows.paint_all(found.iter(), look, w);
        rows.paint_all(acted.iter(), |_| colors.found, w);
        rows.paint_all(hovered.iter(), |_| Look::Plain(colors.hover), w);
        let selected = selections.iter().map(|(range, _)| range);
        let look = |_: &Range<usize>| colors.selected(rounded);
        // The component marks composed text itself.
        let composed = usize::from(editor.is_composing());
        let selected = selected.skip(composed).filter(|range| !range.is_empty());
        rows.paint_all(selected, look, w);
        rows.paint_names(names, linked_ink(cx), w);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use cursor_motion::words::DEFAULT_SEPARATORS;

    fn piece(row: i32, left: f32, right: f32) -> Piece {
        let top = px(row as f32 * 20.);
        Piece {
            left: px(left),
            right: px(right),
            top,
            bottom: top + px(20.),
        }
    }

    fn around(pieces: &[Piece]) -> Vec<(f32, f32)> {
        corners(pieces, px(2.))
            .into_iter()
            .map(|at| (at.x.into(), at.y.into()))
            .collect()
    }

    #[test]
    fn rows_that_touch_have_one_outline() {
        let square = [(50., 0.), (50., 20.), (10., 20.), (10., 0.)];
        assert_eq!(around(&[piece(0, 10., 50.)]), square);
        // The same width needs no corner between the rows.
        let tall = [(50., 0.), (50., 40.), (10., 40.), (10., 0.)];
        assert_eq!(around(&[piece(0, 10., 50.), piece(1, 11., 49.)]), tall);
        let steps = [
            (50., 0.),
            (50., 20.),
            (30., 20.),
            (30., 40.),
            (0., 40.),
            (0., 20.),
            (10., 20.),
            (10., 0.),
        ];
        assert_eq!(around(&[piece(0, 10., 50.), piece(1, 0., 30.)]), steps);
        assert!(piece(0, 10., 50.).touches(&piece(1, 0., 30.)));
        assert!(!piece(0, 40., 50.).touches(&piece(1, 0., 30.)));
        assert!(!piece(0, 0., 50.).touches(&piece(2, 0., 30.)));
    }

    #[test]
    fn corners_bend_by_at_most_half_of_a_side() {
        let points = corners(&[piece(0, 10., 14.)], px(2.));
        let (from, to) = bend(&points, 0);
        assert_eq!((from, to), (point(px(12.), px(0.)), point(px(14.), px(3.))));
    }

    #[test]
    fn the_same_text_is_found_without_the_selection() {
        let find = |text: &str, case, whole: bool, inside: &str| {
            let needle = Needle {
                text: text.into(),
                case,
                whole: whole.then(|| DEFAULT_SEPARATORS.into()),
            };
            needle
                .find(inside, 0..inside.len())
                .map(|range| range.start)
                .collect::<Vec<_>>()
        };
        assert_eq!(find("old", false, false, "old Old bold"), [0, 4, 9]);
        assert_eq!(find("old", true, false, "old Old bold"), [0, 9]);
        assert_eq!(find("old", true, true, "old Old bold old_ (old)"), [0, 19]);
        assert_eq!(find("a.b", true, false, "acb a.b"), [4]);
        assert_eq!(find("é", false, false, "É é"), [0, 3]);
        let found = [0..3, 4..7, 9..12];
        let starts = |selected: Range<usize>| {
            let left = outside(&found, std::slice::from_ref(&selected));
            left.into_iter()
                .map(|range| range.start)
                .collect::<Vec<_>>()
        };
        assert_eq!(starts(4..7), [0, 9]);
        assert_eq!(starts(2..5), [9]);
        assert_eq!(starts(7..9), [0, 4, 9]);
    }

    #[test]
    fn settings_choose_which_text_has_marks() {
        let mut settings = settings::Settings::default();
        let style = settings.selection_style(None, "");
        assert!(style.rounded);
        let rule = style.echo.unwrap();
        assert_eq!((rule.case, rule.lines, rule.longest), (None, false, 200));
        settings.user = json!({
            "editor.roundedSelection": false, "editor.selectedTextMatchMode": "caseSensitive",
            "editor.selectionHighlightMaxLength": 0, "editor.selectionHighlightMultiline": true,
            "[rust]": {"editor.selectionHighlight": false}
        });
        let style = settings.selection_style(None, "");
        let rule = style.echo.unwrap();
        assert_eq!((rule.case, rule.lines, rule.longest), (Some(true), true, 0));
        assert!(!style.rounded && settings.selection_style(None, "rust").echo.is_none());
    }
}
