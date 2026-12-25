//! What extensions decorate in the editors. The editor component draws the
//! letters and the marks in the overview ruler. `view::decoration_layer` draws
//! everything else.
use super::*;
use crate::host::HoverText;
use gpui::{
    App, Bounds, Edges, EntityId, Hsla, Pixels, Point, Size, Subscription, WeakEntity, point, px,
    rgba, size,
};
use gpui_kit::component::input::{
    InputEditsEvent, LineDecoration, LineDecorationProvider, OverviewRulerDecoration,
    OverviewRulerLane, Rope, RopeExt, TextDecoration, TextDecorationCollection,
};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
use serde::Deserialize;
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

pub(super) mod hints;
pub(super) mod look;
pub(super) mod pictures;
pub(super) mod rooms;
pub(super) mod spans;
pub(crate) use hints::Known as HintKnown;
use look::{Beside, Content, Inks, Look, Scale};
use rooms::{Fitted, Room, Spaces};
use spans::{Behavior, Span, Spans};

/// Changes that an extension may still have to hear about.
const HISTORY: usize = 40;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Update {
    Register {
        key: String,
        whole: bool,
        #[serde(default)]
        behavior: u8,
        #[serde(default)]
        lane: u8,
        dark: Box<Look>,
        light: Box<Look>,
    },
    Set {
        tab_id: Option<String>,
        key: String,
        path: PathBuf,
        version: u64,
        /// How long the text is that the ranges are about.
        size: Option<usize>,
        ranges: Vec<[usize; 4]>,
        /// What some of the ranges say themselves, as numbers of a range and
        /// of a look.
        #[serde(default)]
        own: Vec<(usize, usize)>,
        #[serde(default)]
        looks: Vec<OwnLook>,
        /// What hovers over some of them say, as numbers of a range and of a
        /// hover.
        #[serde(default)]
        said: Vec<(usize, usize)>,
        #[serde(default)]
        hovers: Vec<Vec<HoverText>>,
    },
    Dispose {
        key: String,
    },
    Clear {
        tab_id: Option<String>,
        path: PathBuf,
    },
}

impl Update {
    /// Whether nothing of an earlier one stays.
    pub(super) fn replaces(&self, last: &Self) -> bool {
        let Self::Set {
            path: editor, key, ..
        } = last
        else {
            return false;
        };
        match self {
            Self::Set { path, key: own, .. } => path == editor && own == key,
            Self::Register { key: own, .. } | Self::Dispose { key: own } => own == key,
            Self::Clear { path, .. } => path == editor,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct OwnLook {
    dark: Beside,
    light: Beside,
}

fn is_light(cx: &App) -> bool {
    cx.global::<theme::Active>().is_light()
}

/// A color by its name in the theme, or as an extension wrote it.
pub(super) fn color(value: &str, colors: &BTreeMap<String, Option<u32>>) -> Option<Hsla> {
    let named = colors.get(value).copied().flatten();
    named
        .or_else(|| theme::rgba(value))
        .map(|color| rgba(color).into())
}

fn bytes([line, character, last, end]: [usize; 4], text: &Rope) -> Option<Range<usize>> {
    if line >= text.lines_len() || (line, character) > (last, end) {
        return None;
    }
    let start = Pos { line, character }.byte(text);
    let end = Pos {
        line: last,
        character: end,
    };
    Some(start..end.byte(text).max(start))
}

/// All of the lines that a range touches.
pub(super) fn lines_of(range: &Range<usize>, text: &Rope) -> Range<usize> {
    let row = |at: usize| text.offset_to_point(at).row;
    text.line_start_offset(row(range.start))..text.line_end_offset(row(range.end))
}

/// Colors behind whole lines, for searches.
pub(super) struct Bands {
    rows: Range<usize>,
    color: Hsla,
}

impl Bands {
    pub(super) fn lines(rows: Range<usize>, color: Hsla) -> Self {
        Self { rows, color }
    }
}

impl LineDecorationProvider for Bands {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        (self.rows.start.max(rows.start)..self.rows.end.min(rows.end))
            .map(|row| LineDecoration::new(row).with_background(self.color))
            .collect()
    }
}

struct Kind {
    /// The first kinds win where only one can be seen.
    order: usize,
    whole: bool,
    behavior: Behavior,
    lane: OverviewRulerLane,
    dark: Rc<Look>,
    light: Rc<Look>,
}

impl Kind {
    fn look(&self, light: bool) -> &Rc<Look> {
        if light { &self.light } else { &self.dark }
    }

    /// Whether something takes room between the letters.
    fn needs_room(&self) -> bool {
        [&self.dark, &self.light]
            .iter()
            .any(|look| look.beside.speaks() || look.spacing.is_some())
    }
}

/// The ranges of one kind in one editor.
#[derive(Default)]
struct Layer {
    spans: Rc<Spans>,
    looks: Rc<[OwnLook]>,
    text: Option<TextDecorationCollection>,
    ruler: Option<ruler::Ruler>,
}

#[derive(Default)]
pub(super) struct Decorations {
    kinds: BTreeMap<String, Kind>,
    editors: HashMap<WeakEntity<EditorState>, EditorLayers>,
    count: usize,
    /// The inlay hint under the mouse.
    aimed: Option<hints::Aimed>,
}

#[derive(Default)]
struct EditorLayers {
    tab_id: String,
    path: PathBuf,
    /// The text that the ranges are about.
    text: Rope,
    /// Cells of notebooks have no overview ruler.
    is_cell: bool,
    layers: BTreeMap<String, Layer>,
    // Text collections have clear() but no dispose(). Reuse them across editor switches.
    spare: Vec<TextDecorationCollection>,
    rooms: rooms::Shared,
    /// The latest texts with what led to them, for ranges that arrive late.
    past: VecDeque<(u64, Rope, document::Tracked)>,
    _edits: Option<Subscription>,
}

/// One kind of decoration in an editor, as it is drawn.
pub(super) struct Drawing {
    pub whole: bool,
    pub order: usize,
    pub light: bool,
    pub look: Rc<Look>,
    pub spans: Rc<Spans>,
    /// What some of the ranges say themselves.
    pub own: Rc<[OwnLook]>,
}

impl Drawing {
    /// What stands beside the ranges, where it is, and whether that is behind
    /// the range. With a part of the text, only for ranges that touch it.
    pub(super) fn contents(
        &self,
        text: &Rope,
        part: Option<Range<usize>>,
    ) -> Vec<(usize, bool, Arc<Content>)> {
        let usual = &self.look.beside;
        if self.own.is_empty() && !usual.speaks() {
            return vec![];
        }
        let mut found = vec![];
        for span in self.spans.within(part.unwrap_or(0..usize::MAX)) {
            let own = span.own.and_then(|own| self.own.get(own));
            let beside = own.map_or(usual, |own| if self.light { &own.light } else { &own.dark });
            if !beside.speaks() {
                continue;
            }
            let range = match self.whole {
                true => lines_of(&span.range, text),
                false => span.range.clone(),
            };
            let before = beside.before.clone();
            found.extend(before.map(|content| (range.start, false, content)));
            let after = beside.after.clone();
            found.extend(after.map(|content| (range.end, true, content)));
        }
        found
    }
}

/// Where pictures beside the lines go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Icons {
    Hidden,
    /// Into the column that breakpoints have, too.
    Column,
    /// Into a column of their own.
    Beside,
}

/// What extensions draw in an editor.
#[derive(Clone)]
pub(super) struct Drawn {
    pub kinds: Rc<[Drawing]>,
    pub rooms: rooms::Shared,
}

impl Decorations {
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.editors.retain(|editor, layers| {
            layers.reset(cx);
            editor.is_upgradable()
        });
        self.kinds.clear();
    }

    fn of(&self, editor: EntityId) -> Option<&EditorLayers> {
        let mut editors = self.editors.iter();
        editors.find_map(|(handle, owner)| (handle.entity_id() == editor).then_some(owner))
    }

    /// Know what stands between the letters of an editor.
    pub(super) fn watch(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        if self.of(editor.entity_id()).is_none() {
            let owner = self.editors.entry(editor.downgrade());
            owner.or_default().listen(editor, cx);
            editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    /// How wide everything is that comes behind the letters at a place.
    pub(super) fn behind(
        &self,
        editor: EntityId,
        at: usize,
        letters: &fonts::Letters,
        w: &Window,
    ) -> Pixels {
        let owner = self.of(editor);
        owner.map_or(px(0.), |owner| {
            owner.rooms.borrow_mut().behind(at, letters, w)
        })
    }

    #[cfg(feature = "smoke")]
    pub(super) fn active_layers(&self) -> usize {
        self.editors
            .values()
            .map(|editor| editor.layers.len())
            .sum()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn ranges(&self, editor: &Entity<EditorState>, key: &str) -> Vec<Range<usize>> {
        let owner = self.of(editor.entity_id());
        let layer = owner.and_then(|owner| owner.layers.get(key));
        layer.map_or_else(Vec::new, |layer| layer.spans.ranges())
    }

    #[cfg(feature = "smoke")]
    pub(super) fn all_ranges(&self, editor: &Entity<EditorState>) -> Vec<Range<usize>> {
        let layers = self.of(editor.entity_id()).into_iter();
        let layers = layers.flat_map(|owner| owner.layers.values());
        layers.flat_map(|layer| layer.spans.ranges()).collect()
    }

    /// Whether all pictures are there.
    #[cfg(feature = "smoke")]
    pub(super) fn is_ready(&self, editor: EntityId) -> bool {
        self.of(editor)
            .is_some_and(|owner| owner.rooms.borrow().waiting.is_empty())
    }

    /// The texts beside the ranges of an editor, with their places.
    #[cfg(feature = "smoke")]
    pub(super) fn notes(&self, editor: &Entity<EditorState>, cx: &App) -> Vec<(usize, String)> {
        let text = editor.read(cx).text();
        let contents = self.contents(editor.entity_id(), text, cx);
        contents
            .into_iter()
            .filter_map(|(at, _, content)| Some((at, content.text.as_ref()?.to_string())))
            .collect()
    }

    fn contents(
        &self,
        editor: EntityId,
        text: &Rope,
        cx: &App,
    ) -> Vec<(usize, bool, Arc<Content>)> {
        let drawn = self.drawn(editor, cx);
        let kinds = drawn.iter().flat_map(|drawn| drawn.kinds.iter());
        kinds.flat_map(|kind| kind.contents(text, None)).collect()
    }

    /// Places with room after a letter, and how much they need.
    fn spread(
        &self,
        editor: EntityId,
        text: &Rope,
        light: bool,
        scale: Scale,
    ) -> Vec<(usize, Pixels)> {
        let mut found = vec![];
        let layers = self.of(editor).into_iter().flat_map(|owner| &owner.layers);
        for (key, layer) in layers {
            let kind = &self.kinds[key];
            let Some(room) = kind.look(light).spacing.map(|by| scale.get(by)) else {
                continue;
            };
            // Letters can't move closer together.
            if room <= px(0.) {
                continue;
            }
            for span in layer.spans.iter() {
                let range = match kind.whole {
                    true => lines_of(&span.range, text),
                    false => span.range.clone(),
                };
                let mut at = range.start;
                for letter in text.slice(range).chars() {
                    at += letter.len_utf8();
                    if letter != '\n' {
                        found.push((at, room));
                    }
                    if found.len() >= rooms::MOST_SPREAD {
                        return found;
                    }
                }
            }
        }
        found
    }

    /// What hovers over a place say, with the part of its line that each one
    /// is about.
    pub(super) fn said(
        &self,
        editor: EntityId,
        text: &Rope,
        anchor: &Range<usize>,
    ) -> Vec<(Range<usize>, Rc<[HoverText]>)> {
        let line = lines_of(&(anchor.start..anchor.start), text);
        let layers = self.of(editor).into_iter().flat_map(|owner| &owner.layers);
        let mut found = vec![];
        for (key, layer) in layers {
            let kind = &self.kinds[key];
            for span in layer.spans.within(line.clone()) {
                let Some(says) = &span.says else {
                    continue;
                };
                let part = span.range.start.max(line.start)..span.range.end.min(line.end);
                if kind.whole || part.start <= anchor.start && anchor.end <= part.end {
                    found.push((span.range.start, kind.order, part, says.clone()));
                }
            }
        }
        found.sort_by_key(|(start, order, ..)| (*start, *order));
        found
            .into_iter()
            .map(|(_, _, part, says)| (part, says))
            .collect()
    }

    /// The place in the text of what stands between the letters there.
    pub(super) fn content_at(&self, editor: EntityId, mouse: Point<Pixels>) -> Option<usize> {
        Some(self.of(editor)?.rooms.borrow().under(mouse)?.at)
    }

    /// What to draw in an editor, or none if there is nothing.
    pub(super) fn drawn(&self, editor: EntityId, cx: &App) -> Option<Drawn> {
        let owner = self.of(editor)?;
        if owner.layers.is_empty() && !owner.rooms.borrow().has_contents() {
            return None;
        }
        let light = is_light(cx);
        let kinds = owner.layers.iter().map(|(key, layer)| {
            let kind = &self.kinds[key];
            Drawing {
                whole: kind.whole,
                order: kind.order,
                light,
                look: kind.look(light).clone(),
                spans: layer.spans.clone(),
                own: layer.looks.clone(),
            }
        });
        Some(Drawn {
            kinds: kinds.collect(),
            rooms: owner.rooms.clone(),
        })
    }

    /// Move everything in an editor with its text, which has this version now.
    pub(super) fn follow(
        &mut self,
        editor: &Entity<EditorState>,
        edits: &document::Tracked,
        version: u64,
        cx: &mut App,
    ) {
        let Some(owner) = self.editors.get_mut(&editor.downgrade()) else {
            return;
        };
        let text = editor.read(cx).text().clone();
        owner.text = text.clone();
        for (key, layer) in &mut owner.layers {
            let kind = &self.kinds[key];
            Rc::make_mut(&mut layer.spans).follow(edits, kind.behavior);
            layer.sync(kind, &text, cx);
        }
        owner.past.push_back((version, text, edits.clone()));
        if owner.past.len() > HISTORY {
            owner.past.pop_front();
        }
    }

    pub(super) fn exchange_views(
        &mut self,
        first: &Entity<EditorState>,
        second: &Entity<EditorState>,
        cx: &mut App,
    ) {
        if first == second {
            return;
        }
        // GPUI collections belong to their creating editor. Capture the
        // ranges of both tabs before painting either destination, leaving
        // cleared text collections in each entity's own spare pool.
        let [a, b] = [first, second].map(|editor| {
            let owner = self.editors.get_mut(&editor.downgrade())?;
            if owner.layers.is_empty() {
                return None;
            }
            let layers = owner
                .layers
                .iter()
                .map(|(key, layer)| (key.clone(), layer.spans.clone(), layer.looks.clone()));
            let layers = layers.collect::<Vec<_>>();
            owner.reset(cx);
            Some((
                std::mem::take(&mut owner.tab_id),
                std::mem::take(&mut owner.path),
                layers,
            ))
        });
        for (editor, snapshot) in [(first, b), (second, a)] {
            let Some((tab_id, path, layers)) = snapshot else {
                continue;
            };
            let owner = self.editors.entry(editor.downgrade()).or_default();
            owner.listen(editor, cx);
            owner.tab_id = tab_id;
            owner.path = path;
            for (key, spans, looks) in layers {
                owner.paint(editor, key.clone(), &self.kinds[&key], spans, looks, cx);
            }
            editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    /// A comparison has read its files again, into an editor of its own. What
    /// extensions drew stays where the text is still the same.
    pub(super) fn inherit(
        &mut self,
        (tab_id, path): (&str, &Path),
        editor: &Entity<EditorState>,
        cx: &mut App,
    ) {
        let heir = editor.downgrade();
        let old = self.editors.iter().find_map(|(handle, owner)| {
            let is_old = *handle != heir && owner.matches(path, Some(tab_id));
            is_old.then(|| handle.clone())
        });
        let Some(old) = old.and_then(|old| self.editors.remove(&old)) else {
            return;
        };
        let text = editor.read(cx).text().clone();
        let edits = spans::between(&old.text, &text);
        let owner = self.editors.entry(heir).or_default();
        owner.tab_id = tab_id.to_owned();
        owner.path = path.to_owned();
        for (key, layer) in old.layers {
            let kind = &self.kinds[&key];
            let mut spans = layer.spans;
            if let Some(edits) = &edits {
                Rc::make_mut(&mut spans).follow(edits, kind.behavior);
            }
            owner.paint(editor, key, kind, spans, layer.looks, cx);
        }
    }

    /// Whether extensions have drawn something in one of the other editors.
    pub(super) fn marks(&self, id: &Path) -> bool {
        let mut owners = self.editors.values();
        owners.any(|owner| owner.matches(id, Some("")) && !owner.layers.is_empty())
    }

    /// One of the other editors was closed.
    pub(super) fn leave(&mut self, id: &Path, cx: &mut App) {
        let owners = self.editors.values_mut();
        for owner in owners.filter(|owner| owner.matches(id, Some(""))) {
            owner.reset(cx);
            owner.path = PathBuf::new();
        }
    }

    /// The app has put another text into this editor.
    pub(super) fn replaced(
        &mut self,
        editor: &Entity<EditorState>,
        old: &Rope,
        version: u64,
        cx: &mut App,
    ) {
        if self.of(editor.entity_id()).is_some()
            && let Some(edits) = spans::between(old, editor.read(cx).text())
        {
            self.follow(editor, &edits, version, cx);
        }
    }

    fn remove_type(&mut self, key: &str, cx: &mut App) {
        let needed_room = self.kinds.remove(key).is_some_and(|kind| kind.needs_room());
        for (handle, owner) in &mut self.editors {
            let said = owner.remove(key, cx);
            if (said || needed_room)
                && let Some(editor) = handle.upgrade()
            {
                editor.update(cx, |state, cx| state.refresh(cx));
            }
        }
    }
}

impl Layer {
    /// Bring what the editor draws itself in line with the ranges. It has
    /// rules of its own for their edges, and drops those that become empty.
    fn sync(&self, kind: &Kind, text: &Rope, cx: &mut App) {
        let light = is_light(cx);
        let look = kind.look(light).clone();
        if let Some(layer) = &self.text {
            let ranges = self.letters(kind, text);
            if layer.get_ranges(cx) != ranges {
                let style = look.skin.highlight(None, &Inks::new(cx));
                let marks = ranges.into_iter();
                let marks = marks.map(|range| TextDecoration::new(range, style));
                layer.set(marks.collect(), cx);
            }
        }
        if let Some(layer) = &self.ruler
            && layer.get_ranges(cx) != self.spans.ranges()
        {
            layer.set(self.marks(kind, cx), cx);
        }
    }

    /// The parts of the text whose letters look different.
    fn letters(&self, kind: &Kind, text: &Rope) -> Vec<Range<usize>> {
        let ranges = self.spans.iter().map(|span| match kind.whole {
            true => lines_of(&span.range, text),
            false => span.range.clone(),
        });
        ranges.filter(|range| !range.is_empty()).collect()
    }

    fn marks(&self, kind: &Kind, cx: &App) -> Vec<OverviewRulerDecoration> {
        let inks = Inks::new(cx);
        let look = kind.look(is_light(cx));
        let color = look.overview.as_ref().and_then(|name| inks.get(name));
        let Some(color) = color else {
            return vec![];
        };
        let ranges = self.spans.ranges().into_iter();
        let mark = |range| {
            let mark = OverviewRulerDecoration::new(range);
            mark.with_lane(kind.lane).with_color(color)
        };
        ranges.map(mark).collect()
    }
}

impl EditorLayers {
    fn matches(&self, path: &Path, tab_id: Option<&str>) -> bool {
        self.path == path && tab_id.is_none_or(|id| self.tab_id == id)
    }

    fn listen(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        self._edits.get_or_insert_with(|| {
            let rooms = self.rooms.clone();
            cx.subscribe(editor, move |_, event: &InputEditsEvent, _| {
                rooms.borrow_mut().edited(event);
            })
        });
    }

    /// Whether something between the letters goes, too.
    fn remove(&mut self, key: &str, cx: &mut App) -> bool {
        let Some(layer) = self.layers.remove(key) else {
            return false;
        };
        if let Some(ruler) = layer.ruler {
            ruler.dispose(cx);
        }
        if let Some(text) = layer.text {
            text.clear(cx);
            self.spare.push(text);
        }
        !layer.looks.is_empty()
    }

    fn reset(&mut self, cx: &mut App) {
        for key in self.layers.keys().cloned().collect::<Vec<_>>() {
            self.remove(&key, cx);
        }
        self.past.clear();
    }

    fn paint(
        &mut self,
        editor: &Entity<EditorState>,
        key: String,
        kind: &Kind,
        spans: Rc<Spans>,
        looks: Rc<[OwnLook]>,
        cx: &mut App,
    ) {
        self.remove(&key, cx);
        if spans.is_empty() {
            return;
        }
        let text = editor.read(cx).text().clone();
        self.text = text.clone();
        let look = kind.look(is_light(cx)).clone();
        let mut layer = Layer {
            spans,
            looks,
            ..Layer::default()
        };
        let style = look.skin.highlight(None, &Inks::new(cx));
        if style != Default::default() {
            let marks = layer.letters(kind, &text).into_iter();
            let marks = marks
                .map(|range| TextDecoration::new(range, style))
                .collect();
            layer.text = Some(if let Some(text) = self.spare.pop() {
                text.set(marks, cx);
                text
            } else {
                editor.update(cx, |s, cx| s.create_decorations_collection(marks, cx))
            });
        }
        let marks = layer.marks(kind, cx);
        if !marks.is_empty() && !self.is_cell {
            layer.ruler = Some(editor.update(cx, |state, cx| ruler::Ruler::new(state, marks, cx)));
        }
        self.layers.insert(key, layer);
    }

    /// Ranges in an earlier text, where they are now.
    fn late(&self, mut spans: Spans, version: u64, behavior: Behavior) -> Spans {
        for (_, _, edits) in self.past.iter().filter(|(at, ..)| *at > version) {
            spans.follow(edits, behavior);
        }
        spans
    }
}

impl Tab {
    /// The editor in which extensions can decorate this text, and its version.
    fn decorated(&self, path: &Path) -> Option<(&Entity<EditorState>, u64)> {
        match self {
            Self::Linked(view) => {
                (view.key.as_deref() == Some(path)).then_some((&view.editor, view.version))
            }
            Self::Diff(diff, _) => {
                let is_it = Path::new(&diff.modified) == path;
                let doc = diff.modified_text().filter(|_| is_it)?;
                Some((&doc.editor, doc.version))
            }
            Self::Notebook(book) | Self::Twin(book) => {
                let doc = { book.shown_texts() }.find(|doc| doc.key() == Some(path))?;
                Some((&doc.editor, doc.version))
            }
            tab => {
                let doc = tab.open_text().filter(|doc| doc.key() == Some(path))?;
                Some((&doc.editor, doc.version))
            }
        }
    }
}

impl Workbench {
    /// Move the decorations of a tab with its text.
    pub(super) fn decorations_edited(
        &mut self,
        ix: usize,
        edits: &document::Tracked,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.tabs[ix].text() {
            self.decorations.follow(&doc.editor, edits, doc.version, cx);
        }
    }

    /// How much is left free beside an editor, and where the pictures of
    /// extensions and of tests go. A line with a breakpoint has no more room
    /// for one.
    pub(super) fn decoration_lane(
        &self,
        drawn: Option<&Drawn>,
        tests: &[usize],
        text: &Rope,
        path: Option<&Path>,
        language: &str,
    ) -> Icons {
        if !self.settings.has_icon_column(path, language) {
            return Icons::Hidden;
        }
        self.lane_beside(drawn, tests, text, path)
    }

    /// The same for a text that has the column. `key` is what debuggers call it.
    pub(super) fn lane_beside(
        &self,
        drawn: Option<&Drawn>,
        tests: &[usize],
        text: &Rope,
        key: Option<&Path>,
    ) -> Icons {
        let marked = key.map(|key| self.debug.marked_rows(key));
        let marked = marked.unwrap_or_default();
        let has_test = marked.iter().any(|row| tests.contains(row));
        match has_test || drawn.is_some_and(|drawn| drawn.needs_lane(text, &marked)) {
            true => Icons::Beside,
            false => Icons::Column,
        }
    }

    /// An editor of an open text, also one that only follows another.
    fn editor_of_text(&self, id: EntityId) -> Option<&Entity<EditorState>> {
        let own = self.text_in(id).map(|doc| &doc.editor);
        own.or_else(|| {
            let views = self.linked_views().map(|view| &view.editor);
            let mut others = views.chain(self.twin_texts().map(|(_, doc)| &doc.editor));
            let other = others.find(|editor| editor.entity_id() == id);
            other.or_else(|| self.merge_with(id)?.input(id))
        })
    }

    /// What takes room between the letters of an editor for its decorations,
    /// next to the hints that it has already.
    pub(super) fn decoration_hints(
        &mut self,
        editor: EntityId,
        text: &Rope,
        hints: &mut Vec<InlayHint>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let Some((letters, height)) = self.letters_of(editor, cx) else {
            return;
        };
        let text_of = |doc: &'_ Document| (doc.path.clone(), doc.language().to_owned());
        let about = self.text_behind(editor).map(text_of).or_else(|| {
            let path = self.merge_with(editor)?.path();
            Some((Some(path.to_owned()), document::language(path).to_owned()))
        });
        let style = about.map(|(path, language)| {
            let (path, language) = (path.as_deref(), &*language);
            let get = |key: &str| self.settings.at(path, key, language).clone();
            hints::Style::new(get, letters.size.into())
        });
        let style = style.unwrap_or_default();
        let mut own = vec![];
        hints.retain(|hint| {
            let Some(parts) = style.parts(hint) else {
                return true;
            };
            let at = text.position_to_offset(&hint.position);
            let after = hint.kind != Some(InlayHintKind::PARAMETER);
            own.extend(parts.into_iter().map(|part| (at, after, part)));
            false
        });
        if !own.is_empty()
            && let Some(state) = self.editor_of_text(editor).cloned()
        {
            let owner = self.decorations.editors.entry(state.downgrade());
            owner.or_default().listen(&state, cx);
        }
        let Some(rooms) = self.decorations.of(editor).map(|owner| owner.rooms.clone()) else {
            return;
        };
        let light = is_light(cx);
        let spaces = Spaces::new(&letters, w);
        let mut list: Vec<_> = hints.iter().map(|hint| Room::of(hint, text)).collect();
        let place = |at: usize| {
            let point = text.offset_to_point(at);
            let row = text.slice_line(point.row);
            let column = row.byte_to_char_idx(point.column.min(row.len()));
            Position::new(point.row as u32, column as u32)
        };
        let mut waiting = vec![];
        let mut add = |at: usize, after: bool, width: Pixels, contents: Vec<_>| {
            let label = spaces.label(width);
            if !label.is_empty() {
                hints.push(InlayHint {
                    position: place(at),
                    label: InlayHintLabel::String(label.to_string()),
                    kind: (!after).then_some(InlayHintKind::PARAMETER),
                    tooltip: None,
                    padding_left: None,
                    padding_right: None,
                    text_edits: None,
                    data: None,
                });
            }
            list.push(Room::new(at, after, label, contents));
        };
        let (known, mut fits) = rooms.borrow_mut().fits.next(&letters, height);
        let mut contents = own;
        contents.extend(self.decorations.contents(editor, text, cx));
        contents.retain(|(at, ..)| *at <= text.len());
        contents.sort_by_key(|(at, after, _)| (*at, *after));
        let mut fit = |content: &Arc<Content>| {
            if let Some(width) = known.get(content) {
                fits.keep(content, width);
                return width;
            }
            let icon = content.icon.as_ref();
            let picture = icon.and_then(|icon| {
                let known = cx.fetch_asset::<pictures::Loader>(icon);
                if known.is_none() {
                    waiting.push(icon.clone());
                }
                known.flatten()
            });
            let is_known = icon.is_none() || picture.is_some();
            let fitted = Fitted::new(content, picture, &letters, height, &Inks::new(cx), w, cx);
            let width = match content.floats {
                true => px(0.),
                false => fitted.room(),
            };
            if is_known {
                fits.keep(content, width);
            }
            width
        };
        // Those at one place share a label, which can be a bit too wide.
        for group in contents.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let mut width = px(0.);
            let place = |(_, _, content): &(usize, bool, Arc<Content>)| {
                let from = width;
                width += fit(content);
                (from, content.clone())
            };
            let shown = group.iter().map(place).collect();
            add(group[0].0, group[0].1, width, shown);
        }
        let scale = Scale::new(&letters, height, w);
        for (at, width) in self.decorations.spread(editor, text, light, scale) {
            add(at, true, width, vec![]);
        }
        let mut rooms = rooms.borrow_mut();
        rooms.fits = fits;
        rooms.waiting = waiting;
        rooms.set(list);
    }

    /// The letters of an editor and the height of its lines.
    fn letters_of(&self, editor: EntityId, cx: &App) -> Option<(fonts::Letters, Pixels)> {
        let Some(doc) = self.text_behind(editor) else {
            return self.more_letters(editor, cx);
        };
        let (path, language) = (doc.place(), doc.language());
        let height = px(self.metrics(path, language).height);
        Some((self.letters(path, language, cx), height))
    }

    pub(super) fn refresh_decorations(&mut self, cx: &mut Context<Self>) {
        for (handle, owner) in &mut self.decorations.editors {
            let Some(editor) = handle.upgrade() else {
                continue;
            };
            for key in owner.layers.keys().cloned().collect::<Vec<_>>() {
                let layer = &owner.layers[&key];
                let (spans, looks) = (layer.spans.clone(), layer.looks.clone());
                let kind = &self.decorations.kinds[&key];
                owner.paint(&editor, key, kind, spans, looks, cx);
            }
            // The other kind of theme can have other texts.
            if owner.rooms.borrow().has_contents() {
                editor.update(cx, |state, cx| state.refresh(cx));
            }
        }
    }

    pub(super) fn decorate(&mut self, update: Update, cx: &mut Context<Self>) {
        let more = match &update {
            Update::Set { path, version, .. } => self.more_drawn(path, *version),
            _ => None,
        };
        let decorations = &mut self.decorations;
        let tabs = &self.tabs;
        decorations.editors.retain(|editor, owner| {
            // A comparison that reads its files again gets another editor soon.
            let is_its = |tab: &Tab| matches!(tab, Tab::Diff(..)) && tab.tab_id() == owner.tab_id;
            editor.is_upgradable() || tabs.iter().any(is_its) || self.more.has(&owner.path)
        });
        // A legacy path-only update must identify a single editor, including
        // when clearing marks on a tab that has just been hidden.
        if let Update::Set {
            path, tab_id: None, ..
        }
        | Update::Clear { path, tab_id: None } = &update
            && self
                .tabs
                .iter()
                .filter(|tab| tab.view_key() == Some(path.as_path()))
                .nth(1)
                .is_some()
        {
            return;
        }
        match update {
            Update::Register {
                key,
                whole,
                behavior,
                lane,
                dark,
                light,
            } => {
                decorations.remove_type(&key, cx);
                decorations.count += 1;
                let kind = Kind {
                    order: decorations.count,
                    whole,
                    behavior: behavior.into(),
                    lane: match lane {
                        1 => OverviewRulerLane::Left,
                        4 => OverviewRulerLane::Right,
                        7 => OverviewRulerLane::Full,
                        _ => OverviewRulerLane::Center,
                    },
                    dark: Rc::new(*dark),
                    light: Rc::new(*light),
                };
                decorations.kinds.insert(key, kind);
            }
            Update::Dispose { key } => decorations.remove_type(&key, cx),
            Update::Clear { path, tab_id } => {
                for owner in decorations
                    .editors
                    .values_mut()
                    .filter(|e| e.matches(&path, tab_id.as_deref()))
                {
                    owner.reset(cx);
                }
            }
            Update::Set {
                tab_id,
                key,
                path,
                version,
                size: _,
                ranges,
                own,
                looks,
                said,
                hovers,
            } => {
                // Clearing has no coordinates. A late clear after typing must still
                // remove this editor's old layer, even if the version has advanced.
                if ranges.is_empty() {
                    let spoke = (decorations.kinds.get(&key)).is_some_and(Kind::needs_room);
                    for (handle, owner) in &mut decorations.editors {
                        if owner.matches(&path, tab_id.as_deref())
                            && (owner.remove(&key, cx) || spoke)
                            && let Some(editor) = handle.upgrade()
                        {
                            editor.update(cx, |state, cx| state.refresh(cx));
                        }
                    }
                    cx.notify();
                    return;
                }
                let shown = (0..self.groups.len())
                    .filter_map(|group| self.groups.showing(group))
                    .filter_map(|ix| self.tabs.get(ix));
                let found = shown
                    .filter(|tab| tab_id.as_ref().is_none_or(|id| tab.tab_id() == *id))
                    .find_map(|tab| Some((tab, tab.decorated(&path)?)));
                // The lines of another comparison say nothing about this one.
                let found = found
                    .filter(|(tab, (_, now))| !matches!(tab, Tab::Diff(..)) || version == *now);
                let found = match &more {
                    Some((editor, now)) => Some((editor, *now, false, String::new())),
                    None => found.map(|(tab, (editor, now))| {
                        (editor, now, tab.book().is_some(), tab.tab_id())
                    }),
                };
                let Some((editor, current_version, is_cell, view)) = found else {
                    return;
                };
                let Some(kind) = decorations.kinds.get(&key) else {
                    return;
                };
                let owner = decorations.editors.entry(editor.downgrade()).or_default();
                owner.is_cell = is_cell;
                if !owner.matches(&path, Some(&view)) {
                    owner.reset(cx);
                    owner.path = path;
                    owner.tab_id = view;
                }
                owner.listen(editor, cx);
                let past = owner.past.iter().find(|(at, ..)| *at == version);
                // Like VS Code, take the text of now for one that nobody
                // remembers.
                let past = past.filter(|_| version != current_version);
                let is_late = past.is_some();
                let text = match past {
                    Some((_, text, _)) => text.clone(),
                    None => editor.read(cx).text().clone(),
                };
                let own: HashMap<_, _> = own.into_iter().collect();
                let said: HashMap<_, _> = said.into_iter().collect();
                let hovers: Vec<Rc<[HoverText]>> = hovers.into_iter().map(Rc::from).collect();
                let spans = ranges.into_iter().enumerate().filter_map(|(index, range)| {
                    Some(Span {
                        range: bytes(range, &text)?,
                        own: own.get(&index).copied(),
                        says: said.get(&index).and_then(|at| hovers.get(*at).cloned()),
                    })
                });
                let mut spans = Spans::new(spans.collect());
                if is_late {
                    spans = owner.late(spans, version, kind.behavior);
                }
                let had = owner.layers.get(&key).is_some_and(|l| !l.looks.is_empty());
                let has = !looks.is_empty();
                owner.paint(editor, key, kind, Rc::new(spans), looks.into(), cx);
                if had || has || kind.needs_room() {
                    editor.clone().update(cx, |state, cx| state.refresh(cx));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ranges_keep_utf16_columns_and_whole_lines_include_empty_rows() {
        let text = Rope::from("😀ab\n\nb\n");
        let whole = |range| Some(lines_of(&bytes(range, &text)?, &text));
        assert_eq!(bytes([0, 2, 0, 4], &text), Some(4..6));
        assert_eq!(whole([0, 2, 0, 2]), Some(0..6));
        assert_eq!(whole([1, 0, 1, 0]), Some(7..7));
        assert_eq!(whole([2, 0, usize::MAX, 0]), Some(8..10));
        assert_eq!(bytes([4, 0, 5, 0], &text), None);
        assert_eq!(bytes([0, 4, 0, 2], &text), None);
    }

    #[test]
    fn a_later_update_stands_for_earlier_ones_of_its_kind_and_editor() {
        let read = |update: serde_json::Value| serde_json::from_value::<Update>(update).unwrap();
        let set = |path: &str, key: &str| {
            read(json!({"kind":"set", "path":path, "key":key, "version":1, "size":3, "ranges":[]}))
        };
        let last = set("a", "k");
        assert!(set("a", "k").replaces(&last));
        assert!(!set("a", "l").replaces(&last) && !set("b", "k").replaces(&last));
        assert!(read(json!({"kind":"dispose", "key":"k"})).replaces(&last));
        assert!(!read(json!({"kind":"dispose", "key":"l"})).replaces(&last));
        assert!(read(json!({"kind":"clear", "path":"a", "size":3})).replaces(&last));
        assert!(!last.replaces(&read(json!({"kind":"clear", "path":"a"}))));
    }

    #[test]
    fn styles_deserialize_and_preserve_theme_colors_and_alpha() {
        let event: crate::host::Event = serde_json::from_value(json!({
            "type": "decorations", "update": {
                "kind": "register", "key": "a", "whole": true, "behavior": 1, "lane": 4,
                "light": { "background": "diffEditor.insertedLineBackground" },
                "dark": { "gutter": { "picture": "a.svg" }, "background": "#1e784033" }
            }
        }))
        .unwrap();
        let crate::host::Event::Decorations {
            update: Update::Register { dark, light, .. },
        } = event
        else {
            panic!("unexpected registration")
        };
        assert_eq!(&*dark.gutter.as_ref().unwrap().picture, "a.svg");
        assert_eq!(
            color(
                dark.skin.background.as_deref().unwrap(),
                &Default::default()
            ),
            Some(rgba(0x1e784033).into())
        );
        let token = light.skin.background.unwrap();
        let colors = [(token.clone(), Some(0xaa1122ff)), ("other".into(), None)].into();
        assert_eq!(color(&token, &colors), Some(rgba(0xaa1122ff).into()));
        assert_eq!(color("other", &colors), None);
        assert_eq!(color("url(https://invalid.example/image)", &colors), None);
    }

    #[test]
    fn conflicts_have_the_colors_of_their_first_lines() {
        let mut theme = theme::find("Dark+").unwrap();
        let colors = theme.resolved();
        let shown = |name| color(name, &colors);
        let header = Some(rgba(0x40c8ae80).into());
        assert_eq!(shown("merge.currentHeaderBackground"), header);
        let content = Some(rgba(0x40c8ae33).into());
        assert_eq!(shown("merge.currentContentBackground"), content);
        let mark = shown("editorOverviewRuler.incomingContentForeground");
        assert_eq!(mark, Some(rgba(0x40a6ff80).into()));
        assert_eq!(shown("merge.border"), None);

        let own = ("merge.currentHeaderBackground", "#11223344");
        theme.colors.insert(own.0.into(), own.1.into());
        let content = color("merge.currentContentBackground", &theme.resolved());
        assert_eq!(content, Some(rgba(0x1122331b).into()));
    }

    #[test]
    fn single_ranges_can_say_something_themselves() {
        let set: Update = serde_json::from_value(json!({
            "kind": "set", "key": "a", "path": "a.rs", "version": 1, "editor": null,
            "ranges": [[0, 0, 0, 1], [1, 0, 1, 1]],
            "looks": [{ "dark": { "before": { "text": "x" } }, "light": {} }],
            "own": [[1, 0]]
        }))
        .unwrap();
        let Update::Set { own, looks, .. } = set else {
            panic!("unexpected update")
        };
        assert_eq!(own, [(1, 0)]);
        let before = looks[0].dark.before.as_ref().unwrap();
        assert_eq!(before.text.as_deref(), Some("x"));
        assert!(!looks[0].light.speaks());
    }

    #[test]
    fn ranges_for_an_earlier_text_catch_up() {
        let mut owner = EditorLayers::default();
        for (version, at) in [(2, 0), (3, 4)] {
            let edits = document::Tracked::new([(at..at, 2)]);
            owner.past.push_back((version, Rope::from(""), edits));
        }
        let spans = || {
            Spans::new(vec![Span {
                range: 6..8,
                own: None,
                says: None,
            }])
        };
        let late = |version| owner.late(spans(), version, 1.into()).ranges();
        assert_eq!(late(1)[0], 10..12);
        assert_eq!(late(2)[0], 8..10);
        assert_eq!(late(3)[0], 6..8);
    }
}
