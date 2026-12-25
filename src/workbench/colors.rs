//! Colors in the text of a file: a box before each of them, and the picker for
//! another color, which works in a hover and at any cursor.
use super::*;
use completions::layout::Frame;
use document::{Ranges, Tracked};
use gpui::{App, Bounds, EntityId, FocusHandle, Keystroke, Pixels, Point};
use gpui_kit::component::input::{Rope, RopeExt};
use host::colors::{Edit, Format, Found};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
use notebook::Notebook;
use source_control::merge::MergeEditor;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};

mod picker;
pub(super) use picker::{Color, Model, Next, SLIDER, Slide, is_light};

pub(super) const SHOW: &str = "editor.action.showOrFocusStandaloneColorPicker";
pub(super) const HIDE: &str = "editor.action.hideColorPicker";
pub(super) const INSERT: &str = "editor.action.insertColorWithStandaloneColorPicker";

/// Keys while the picker at the cursor is there.
pub(super) const KEYS: [(&str, &str); 2] = [(HIDE, "escape"), (INSERT, "enter")];

/// The width of a box with the room around it, in font sizes.
const ROOM: f32 = 1.2;

pub(super) fn handles(id: &str) -> bool {
    matches!(id, SHOW | HIDE | INSERT)
}

/// A color in the text.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Swatch {
    pub range: Range<usize>,
    pub color: Color,
    provider: i64,
}

/// The boxes of an editor on the screen, and where each color starts.
type Places = Rc<RefCell<Vec<(Bounds<Pixels>, usize)>>>;

/// The colors of one editor.
#[derive(Clone, Default)]
pub(super) struct Shown {
    /// The text that they were asked for.
    version: Option<u64>,
    /// The text has room for these, in their order.
    pub swatches: Rc<Vec<Swatch>>,
    /// These are known, but the text has no room for them yet.
    next: Option<Vec<Swatch>>,
    /// The editor and this list may disagree on the room.
    is_unsure: bool,
    /// How many spaces make room for a box.
    pub spaces: usize,
    pub places: Places,
}

impl Shown {
    /// Follows the text. It has to be the way of the editor, which moves the
    /// room for the boxes itself.
    fn follow(&mut self, edits: &Tracked) {
        self.version = None;
        self.is_unsure |= edits.iter().count() > 1;
        let moved = |swatches: &mut Vec<Swatch>| {
            swatches.retain_mut(|swatch| {
                let start = moved(swatch.range.start, edits);
                if let Some(start) = start {
                    let end = edits.place(swatch.range.end, true);
                    swatch.range = start..end.max(start);
                }
                start.is_some()
            });
        };
        if !self.swatches.is_empty() {
            moved(Rc::make_mut(&mut self.swatches));
        }
        self.next.iter_mut().for_each(moved);
    }

    /// Takes the colors of the text. Tells whether they need other room.
    fn take(&mut self, version: u64, found: Vec<Swatch>) -> bool {
        self.version = Some(version);
        let starts = |all: &[Swatch]| all.iter().map(|s| s.range.start).collect::<Vec<_>>();
        if !self.is_unsure && starts(&self.swatches) == starts(&found) {
            (self.swatches, self.next) = (Rc::new(found), None);
            return false;
        }
        self.next = Some(found);
        true
    }
}

fn moved(at: usize, edits: &Tracked) -> Option<usize> {
    let mut shift = 0;
    for edit in edits.iter().take_while(|edit| edit.old.start < at) {
        if at < edit.old.end {
            return None;
        }
        shift += edit.new.len() as isize - edit.old.len() as isize;
    }
    at.checked_add_signed(shift)
}

/// The picker for one color of an editor.
pub(super) struct Picker {
    editor: Entity<EditorState>,
    /// The text of the color, which every picked one replaces.
    pub range: Range<usize>,
    provider: i64,
    pub model: Model,
}

/// The picker at the cursor.
pub(super) struct Standalone {
    pub editor: Entity<EditorState>,
    /// Where the cursor was.
    pub at: usize,
    selections: Ranges,
    /// It is empty until the color in the text is known.
    pub picker: Option<Entity<Picker>>,
    /// The color was in the text, so that the new one takes its place.
    pub replaces: bool,
    pub focus: FocusHandle,
    had_focus: bool,
    pub frame: Rc<Cell<Option<Frame>>>,
    _changes: gpui::Subscription,
}

/// Who asked for formats.
enum Asked {
    Picker(Entity<Picker>),
    /// The picker at the cursor, which wants to know the color there, too.
    Start,
    /// The picker at the cursor is gone, and its color goes to these places.
    Insert {
        picker: Entity<Picker>,
        places: Vec<Range<usize>>,
        text: Rope,
    },
}

#[derive(Default)]
pub(super) struct Colors {
    files: HashMap<EntityId, Shown>,
    pub standalone: Option<Standalone>,
    sequence: u64,
    asked: HashMap<u64, Asked>,
}

impl Colors {
    /// Whether the colors of this text are known already.
    pub fn knows(&self, editor: EntityId, version: u64) -> bool {
        let shown = self.files.get(&editor);
        shown.is_some_and(|shown| shown.version == Some(version))
    }

    /// The colors have to be asked for again.
    pub fn forget(&mut self) {
        for shown in self.files.values_mut() {
            shown.version = None;
        }
    }

    pub fn of(&self, editor: EntityId) -> Option<&Shown> {
        self.files.get(&editor)
    }

    fn at(&self, editor: EntityId, at: Point<Pixels>) -> Option<&Swatch> {
        let shown = self.files.get(&editor)?;
        let places = shown.places.borrow();
        let (_, start) = places.iter().find(|(bounds, _)| bounds.contains(&at))?;
        shown.swatches.iter().find(|s| s.range.start == *start)
    }
}

fn bytes(range: &lsp_types::Range, text: &Rope) -> Range<usize> {
    let at = |p: Position| {
        let (line, character) = (p.line as usize, p.character as usize);
        document::Pos { line, character }.byte(text)
    };
    let start = at(range.start);
    start..at(range.end).max(start)
}

/// The edits in the order of the text, or none if two of them meet.
fn in_order(mut edits: Vec<(Range<usize>, String)>) -> Option<Vec<(Range<usize>, String)>> {
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let meets = |pair: &[(Range<usize>, String)]| pair[0].0.end > pair[1].0.start;
    (!edits.windows(2).any(meets)).then_some(edits)
}

/// A text that can have boxes, in one of its editors.
pub(super) struct Colored<'a> {
    editor: &'a Entity<EditorState>,
    /// What the host calls it.
    key: Option<&'a Path>,
    pub version: u64,
    path: Option<&'a Path>,
    language: &'a str,
}

impl<'a> Colored<'a> {
    fn new(doc: &'a Document, editor: &'a Entity<EditorState>) -> Self {
        Self {
            editor,
            key: doc.key(),
            version: doc.version,
            path: doc.place(),
            language: doc.language(),
        }
    }
}

impl Picker {
    /// Two editors of a text have changed places.
    pub fn exchange(&mut self, [first, second]: [&Entity<EditorState>; 2]) {
        if self.editor == *first {
            self.editor = second.clone();
        } else if self.editor == *second {
            self.editor = first.clone();
        }
    }
}

impl Workbench {
    /// The text of an editor that can have boxes.
    pub(super) fn colored(&self, id: EntityId) -> Option<Colored<'_>> {
        let docs = || self.tabs.iter().filter_map(Tab::own_text);
        if let Some(doc) = docs().find(|doc| doc.editor.entity_id() == id) {
            return Some(Colored::new(doc, &doc.editor));
        }
        let mut views = self.linked_views();
        if let Some(view) = views.find(|view| view.editor.entity_id() == id) {
            let doc = docs().find(|doc| doc.editor == view.owner)?;
            return Some(Colored::new(doc, &view.editor));
        }
        let mut cells = (self.tabs.iter())
            .filter_map(Tab::book)
            .flat_map(Notebook::texts);
        if let Some(cell) = cells.find(|doc| doc.editor.entity_id() == id) {
            return Some(Colored::new(self.text_behind(id)?, &cell.editor));
        }
        let merge = self.merge_with(id)?;
        let (key, version) = self.more.input(id)?;
        Some(Colored {
            editor: merge.input(id)?,
            key: Some(key),
            version,
            path: Some(merge.path()),
            language: document::language(merge.path()),
        })
    }

    pub(super) fn refresh_colors(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.colors.forget();
        if !enabled {
            self.colors.asked.clear();
        }
        self.refresh_layer(|l| &mut l.colors, enabled, cx);
    }

    /// The host told what colors a file has.
    pub(super) fn colors_found(
        &mut self,
        editor: EntityId,
        version: u64,
        found: Vec<Found>,
        cx: &mut Context<Self>,
    ) {
        let shown = self.colored(editor);
        let Some(Colored { editor, .. }) = shown.filter(|text| text.version == version) else {
            return;
        };
        let editor = editor.clone();
        let text = editor.read(cx).text();
        let swatches = found
            .into_iter()
            .map(|found| Swatch {
                range: bytes(&found.range, text),
                color: found.color.into(),
                provider: found.provider,
            })
            .filter(|swatch| !swatch.range.is_empty())
            .collect();
        let id = editor.entity_id();
        if !self.colors.files.contains_key(&id) {
            let gone: Vec<_> = (self.colors.files.keys().copied())
                .filter(|id| self.colored(*id).is_none())
                .collect();
            for id in gone {
                self.colors.files.remove(&id);
            }
        }
        if self
            .colors
            .files
            .entry(id)
            .or_default()
            .take(version, swatches)
        {
            editor.update(cx, |state, cx| state.refresh(cx));
        }
        cx.notify();
    }

    /// The text of a file changed.
    pub(super) fn colors_edited(&mut self, editor: EntityId, edits: &Tracked) {
        if let Some(shown) = self.colors.files.get_mut(&editor) {
            shown.follow(edits);
        }
    }

    /// How many spaces are as wide as a box.
    pub(super) fn swatch_spaces(&self, editor: EntityId, w: &Window, cx: &App) -> usize {
        let Some(text) = self.colored(editor) else {
            return 0;
        };
        let (_, letters) = self.look_of(text.editor, text.path, text.language, cx);
        let space = letters.width(' ', w).max(gpui::px(1.));
        (letters.size * ROOM / space).round().max(1.) as usize
    }

    /// Room in the text for the boxes. The editor has it from now on.
    pub(super) fn swatch_rooms(
        &mut self,
        editor: EntityId,
        spaces: usize,
        cx: &App,
    ) -> Vec<InlayHint> {
        let Some(text) = self
            .colored(editor)
            .map(|shown| shown.editor.read(cx).text().clone())
        else {
            return vec![];
        };
        let Some(shown) = self.colors.files.get_mut(&editor) else {
            return vec![];
        };
        if let Some(next) = shown.next.take() {
            shown.swatches = Rc::new(next);
            // Nothing is drawn, and so nothing is measured, without colors.
            shown.places.borrow_mut().clear();
        }
        (shown.is_unsure, shown.spaces) = (false, spaces);
        let label = " ".repeat(spaces);
        let room = |swatch: &Swatch| {
            let place = text.offset_to_point(swatch.range.start);
            let row = text.slice_line(place.row);
            InlayHint {
                position: Position::new(
                    place.row as u32,
                    row.byte_to_char_idx(place.column) as u32,
                ),
                label: InlayHintLabel::String(label.clone()),
                // The cursor of the color is behind the box.
                kind: Some(InlayHintKind::PARAMETER),
                tooltip: None,
                padding_left: None,
                padding_right: None,
                text_edits: None,
                data: None,
            }
        };
        shown.swatches.iter().map(room).collect()
    }

    /// Whether the mouse opens the picker by resting on a color, and by a click
    /// on its box.
    fn color_triggers(&self, editor: EntityId) -> (bool, bool) {
        let Some(text) = self.colored(editor) else {
            return (false, false);
        };
        let key = "editor.colorDecoratorsActivatedOn";
        let value = self.settings.at(text.path, key, text.language);
        (value != "click", value != "hover")
    }

    /// The picker at the cursor makes way for the one of a box under the mouse.
    pub(super) fn swatch_hovered(
        &mut self,
        editor: &Entity<EditorState>,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let standalone = self.colors.standalone.as_ref();
        if standalone.is_some_and(|standalone| standalone.editor == *editor)
            && self.swatch_at(editor, at).is_some()
        {
            self.hide_color_picker(w, cx);
        }
    }

    /// The start of the color whose box is under the mouse.
    pub(super) fn swatch_at(
        &self,
        editor: &Entity<EditorState>,
        at: Point<Pixels>,
    ) -> Option<usize> {
        let swatch = self.colors.at(editor.entity_id(), at)?;
        Some(swatch.range.start)
    }

    /// Whether a click at this place is one on a box.
    pub(super) fn hits_swatch(&self, at: Point<Pixels>) -> bool {
        let mut visible = (0..self.groups.len()).filter_map(|group| self.groups.showing(group));
        visible.any(|ix| {
            let tab = self.tabs.get(ix);
            let merge = tab.and_then(Tab::doc).and_then(|doc| self.merge_for(doc));
            let inputs = merge.into_iter().flat_map(MergeEditor::inputs);
            let own = tab.and_then(Tab::editor).into_iter();
            let cells = tab
                .and_then(Tab::book)
                .into_iter()
                .flat_map(Notebook::texts);
            let own = own.chain(cells.map(|doc| &doc.editor));
            let mut editors = own.chain(inputs.map(|(.., editor)| editor));
            editors.any(|editor| self.swatch_at(editor, at).is_some())
        })
    }

    pub(super) fn swatch_pressed(
        &mut self,
        editor: &Entity<EditorState>,
        start: usize,
        cx: &mut Context<Self>,
    ) {
        if self.color_triggers(editor.entity_id()).1 {
            self.hover_swatch(editor, start, cx);
        }
    }

    /// A picker for the color at a place, if it has one and may be asked for
    /// like this.
    pub(super) fn color_picker_at(
        &mut self,
        editor: &Entity<EditorState>,
        anchor: &Range<usize>,
        by_mouse: bool,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Picker>> {
        let id = editor.entity_id();
        if by_mouse && !self.color_triggers(id).0 {
            return None;
        }
        let mut swatches = self.colors.files.get(&id)?.swatches.iter();
        let covers = |range: &Range<usize>| range.start <= anchor.start && anchor.end <= range.end;
        let swatch = swatches.find(|swatch| covers(&swatch.range))?;
        let (range, provider) = (swatch.range.clone(), swatch.provider);
        let model = Model::new(swatch.color);
        let editor = editor.clone();
        let picker = cx.new(|_| Picker {
            editor,
            range,
            provider,
            model,
        });
        self.ask_formats(&picker, cx);
        Some(picker)
    }

    fn next_color_question(&mut self, asked: Asked) -> u64 {
        self.colors.sequence += 1;
        self.colors.asked.insert(self.colors.sequence, asked);
        self.colors.sequence
    }

    /// Asks how the color of a picker can be written.
    fn ask_formats(&mut self, picker: &Entity<Picker>, cx: &mut Context<Self>) {
        if picker.update(cx, |picker, _| picker.model.asks()) {
            self.send_formats(picker, Asked::Picker(picker.clone()), cx);
        }
    }

    fn send_formats(&mut self, picker: &Entity<Picker>, asked: Asked, cx: &mut Context<Self>) {
        let state = picker.read(cx);
        let text = state.editor.read(cx).text();
        let color = state.model.color.channels();
        let (start, end) = (
            Pos::at(text, state.range.start),
            Pos::at(text, state.range.end),
        );
        let mut event = json!({
            "type":"colorPresentations", "provider":state.provider,
            "range":{"start":start,"end":end},
            "color":[color.red, color.green, color.blue, color.alpha],
        });
        if let Some(text) = self.colored(state.editor.entity_id()) {
            (event["path"], event["version"]) = (json!(text.key), json!(text.version));
        }
        event["id"] = json!(self.next_color_question(asked));
        self.send(event);
    }

    pub(super) fn color_formats(
        &mut self,
        id: u64,
        formats: Vec<Format>,
        found: Option<Found>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.colors.asked.remove(&id) {
            None => {}
            Some(Asked::Start) => self.start_picker(formats, found, cx),
            Some(Asked::Insert {
                picker,
                places,
                text,
            }) => {
                let editor = picker.read(cx).editor.clone();
                if *editor.read(cx).text() == text {
                    picker.update(cx, |picker, _| picker.model.answer(formats, ""));
                    self.write_color(&picker, Some(places), w, cx);
                }
            }
            Some(Asked::Picker(picker)) => {
                let next = picker.update(cx, |picker, cx| {
                    let text = picker.editor.read(cx).text();
                    let text = text.slice(
                        picker.range.start.min(text.len())..picker.range.end.min(text.len()),
                    );
                    picker.model.answer(formats, &text.to_string())
                });
                self.hover_color_known(&picker, cx);
                match next {
                    Next::Nothing => {}
                    Next::Ask => self.ask_formats(&picker, cx),
                    Next::Write => self.write_color(&picker, None, w, cx),
                }
                cx.notify();
            }
        }
    }

    /// The mouse is at a place of the box or of a strip of the picker.
    pub(super) fn slide_color(
        &mut self,
        picker: &Entity<Picker>,
        at: (f32, f32),
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let is_other = picker.update(cx, |picker, _| {
            let slide = picker.model.slide;
            slide.is_some_and(|slide| picker.model.slide(slide, at, size))
        });
        if is_other {
            self.ask_formats(picker, cx);
            cx.notify();
        }
    }

    /// The color of the picker is chosen, so a hover writes it.
    pub(super) fn pick_color(&mut self, picker: &Entity<Picker>, cx: &mut Context<Self>) {
        let is_standalone = self.is_standalone(picker);
        let asks = picker.update(cx, |picker, _| {
            picker.model.slide = None;
            !is_standalone && picker.model.write()
        });
        if asks {
            self.send_formats(picker, Asked::Picker(picker.clone()), cx);
        }
        cx.notify();
    }

    fn is_standalone(&self, picker: &Entity<Picker>) -> bool {
        let standalone = self.colors.standalone.as_ref();
        standalone.is_some_and(|standalone| standalone.picker.as_ref() == Some(picker))
    }

    pub(super) fn next_color_format(&mut self, picker: &Entity<Picker>, cx: &mut Context<Self>) {
        picker.update(cx, |picker, _| picker.model.next_format());
        self.pick_color(picker, cx);
    }

    /// Goes back to the color that the picker started with.
    pub(super) fn reset_color(&mut self, picker: &Entity<Picker>, cx: &mut Context<Self>) {
        let is_other = picker.update(cx, |picker, _| {
            let model = &mut picker.model;
            std::mem::replace(&mut model.color, model.original) != model.original
        });
        if is_other {
            self.ask_formats(picker, cx);
        }
        self.pick_color(picker, cx);
    }

    /// Writes the color of a picker over its text, or at other places.
    fn write_color(
        &mut self,
        picker: &Entity<Picker>,
        places: Option<Vec<Range<usize>>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Picker {
            editor,
            range,
            model,
            ..
        } = picker.read(cx);
        let Some(Format { label, edit, more }) = model.format().cloned() else {
            return;
        };
        // A second editor follows the one that owns the text.
        let own = self.text_behind(editor.entity_id());
        let own = own.map(|doc| (doc.editor.clone(), range.clone()));
        let Some((editor, range)) = own else {
            return;
        };
        let Some(ix) = self.text_editor_index(&editor) else {
            return;
        };
        let state = editor.read(cx);
        if !state.is_editable() || state.is_composing() {
            return;
        }
        let text = state.text();
        let (own, new) = match edit {
            Some(Edit { range, text: new }) => (bytes(&range, text), new),
            None => (range, label),
        };
        let mut edits: Vec<_> = (more.into_iter())
            .map(|edit| (bytes(&edit.range, text), edit.text))
            .collect();
        let is_hover = places.is_none();
        let places = places.unwrap_or_else(|| vec![own.clone()]);
        edits.extend(places.into_iter().map(|range| (range, new.clone())));
        let Some(mut edits) = in_order(edits) else {
            return;
        };
        for (_, text) in &mut edits {
            *text = text.replace("\r\n", "\n");
        }
        let old = state.value();
        let mut text = String::with_capacity(old.len());
        let mut last = 0;
        for (range, new) in &edits {
            text.push_str(&old[last..range.start]);
            text.push_str(new);
            last = range.end;
        }
        text.push_str(&old[last..]);
        if *old == text {
            return;
        }
        let lengths = edits.iter().map(|(range, new)| (range.clone(), new.len()));
        let edits = Tracked::new(lengths);
        let ranges = edits.follow(&state.selections());
        let keep = tracked::Keep::Offset;
        self.edit_text(&editor, &edits, &text, ranges, keep, w, cx);
        match &mut self.tabs[ix] {
            Tab::Virtual(_) => self.virtual_changed(ix, None, w, cx),
            _ => self.in_text_of(&editor, |app| app.changed(ix, w, cx)),
        }
        if is_hover {
            let start = edits.place(own.start, true);
            let end = edits.place(own.end, false).max(start);
            picker.update(cx, |picker, _| picker.range = start..end);
            self.hover_color_written(picker, &edits, cx);
        }
        cx.notify();
    }

    pub(super) fn color_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let has_focus = |app: &Self| {
            let standalone = app.colors.standalone.as_ref();
            standalone.is_some_and(|standalone| standalone.focus.contains_focused(w, cx))
        };
        match id {
            SHOW => self.show_color_picker(w, cx),
            HIDE => self.hide_color_picker(w, cx),
            INSERT if has_focus(self) => self.insert_color(w, cx),
            _ => {}
        }
    }

    /// Shows the picker at the cursor, or moves the keyboard to it.
    fn show_color_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(standalone) = &self.colors.standalone {
            return w.focus(&standalone.focus, cx);
        }
        let Some((editor, path, version)) = self.tabs.get(self.active).and_then(|tab| match tab {
            Tab::Virtual(doc) => Some((doc.editor.clone(), None, None)),
            tab => tab
                .text()
                .map(|doc| (doc.editor.clone(), doc.key(), Some(doc.version))),
        }) else {
            return;
        };
        let state = editor.read(cx);
        let selections = state.selections();
        let Some((range, _)) = selections.first() else {
            return;
        };
        let (start, end) = (
            Pos::at(state.text(), range.start),
            Pos::at(state.text(), range.end),
        );
        let mut event = json!({
            "type":"colorPresentations", "path":path, "version":version,
            "range":{"start":start,"end":end},
        });
        if path.is_none() {
            event["text"] = json!(state.value());
        }
        let at = state.cursor();
        let changes = cx.subscribe_here(&editor, w, |app, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                app.hide_color_picker(w, cx);
            }
        });
        self.colors.standalone = Some(Standalone {
            editor,
            at,
            selections,
            picker: None,
            replaces: false,
            focus: cx.focus_handle(),
            had_focus: false,
            frame: Default::default(),
            _changes: changes,
        });
        self.colors
            .asked
            .retain(|_, asked| !matches!(asked, Asked::Start));
        event["id"] = json!(self.next_color_question(Asked::Start));
        self.send(event);
        cx.notify();
    }

    fn start_picker(&mut self, formats: Vec<Format>, found: Option<Found>, cx: &mut Context<Self>) {
        let Some(standalone) = &mut self.colors.standalone else {
            return;
        };
        let editor = standalone.editor.clone();
        let text = editor.read(cx).text().clone();
        let place = standalone.selections.first();
        let place = place.map_or(0..0, |(range, _)| range.clone());
        let (range, color, provider) = match &found {
            Some(found) => (
                bytes(&found.range, &text),
                found.color.into(),
                found.provider,
            ),
            None => (place, Color::BLACK, -1),
        };
        if found.is_some() {
            standalone.replaces = true;
            standalone.selections = vec![(range.clone(), false)];
            let selections = standalone.selections.clone();
            editor.update(cx, |state, cx| state.set_selections(selections, cx));
        }
        let mut model = Model::new(color);
        model.answer(formats, &text.slice(range.clone()).to_string());
        standalone.picker = Some(cx.new(|_| Picker {
            editor,
            range,
            provider,
            model,
        }));
        cx.notify();
    }

    /// Writes the color of the picker at the cursor to every selection.
    pub(super) fn insert_color(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(standalone) = &self.colors.standalone else {
            return;
        };
        let places = standalone.selections.iter().map(|(range, _)| range.clone());
        let (places, picker) = (places.collect(), standalone.picker.clone());
        if let Some(picker) = picker {
            let text = standalone.editor.read(cx).text().clone();
            let asked = Asked::Insert {
                picker: picker.clone(),
                places,
                text,
            };
            self.send_formats(&picker, asked, cx);
        }
        self.hide_color_picker(w, cx);
    }

    pub(super) fn hide_color_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(standalone) = self.colors.standalone.take() {
            if standalone.focus.contains_focused(w, cx) {
                self.focus_editor(w, cx);
            }
            cx.notify();
        }
    }

    /// Hides the picker at the cursor when the cursor or the keyboard is
    /// elsewhere.
    pub(super) fn sync_color_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let editor = self.tabs.get(self.active).and_then(Tab::text_editor);
        let Some(standalone) = &mut self.colors.standalone else {
            return;
        };
        let has_focus = standalone.focus.contains_focused(w, cx);
        let is_left = std::mem::replace(&mut standalone.had_focus, has_focus) && !has_focus;
        let is_here = editor == Some(&standalone.editor)
            && standalone.editor.read(cx).selections() == standalone.selections;
        if is_left || !is_here {
            self.hide_color_picker(w, cx);
        }
    }

    pub(super) fn color_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(standalone) = &self.colors.standalone else {
            return false;
        };
        let has_focus = standalone.focus.contains_focused(w, cx);
        if key.modifiers.modified()
            || w.has_pending_keystrokes()
            || !has_focus && self.binding_focus(w, cx) != 0
        {
            return false;
        }
        let id = match key.key.as_str() {
            "escape" => HIDE,
            "enter" if has_focus => INSERT,
            _ => return false,
        };
        let is_mine = !self.takes_key(id, key, w, cx);
        if is_mine {
            self.color_command(id, w, cx);
        }
        is_mine
    }

    /// What conditions of key bindings can ask.
    pub(super) fn color_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let standalone = self.colors.standalone.as_ref();
        let has_focus = standalone.is_some_and(|shown| shown.focus.contains_focused(w, cx));
        let known = [
            ("standaloneColorPickerVisible", standalone.is_some()),
            ("standaloneColorPickerFocused", has_focus),
        ];
        // The picker is a part of its editor.
        known
            .into_iter()
            .chain(has_focus.then_some(("editorFocus", true)))
    }

    /// Whether the list of commands has this one now.
    pub(super) fn color_command_listed(&self, id: &str) -> bool {
        match id {
            HIDE => self.colors.standalone.is_some(),
            // The list has the keyboard then.
            INSERT => false,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swatch(range: Range<usize>) -> Swatch {
        Swatch {
            range,
            color: Color::BLACK,
            provider: -1,
        }
    }

    fn shown(ranges: &[(usize, usize)]) -> Shown {
        Shown {
            swatches: Rc::new(ranges.iter().map(|&(a, b)| swatch(a..b)).collect()),
            ..Default::default()
        }
    }

    fn after(ranges: &[(usize, usize)], edits: &[(Range<usize>, usize)]) -> Vec<(usize, usize)> {
        let mut shown = shown(ranges);
        shown.follow(&Tracked::new(edits.iter().cloned()));
        let ranges = shown.swatches.iter().map(|s| &s.range);
        ranges.map(|range| (range.start, range.end)).collect()
    }

    #[test]
    fn boxes_move_with_the_text_like_the_room_for_them() {
        // "a #fff #000"
        let all = [(2, 6), (7, 11)];
        assert_eq!(after(&all, &[(0..0, 3)]), [(5, 9), (10, 14)]);
        // Text before a box moves it, and text behind it does not.
        assert_eq!(after(&all, &[(2..2, 1)]), [(2, 7), (8, 12)]);
        assert_eq!(after(&all, &[(0..2, 0)]), [(0, 4), (5, 9)]);
        assert_eq!(after(&all, &[(3..4, 1)]), all);
        assert_eq!(after(&all, &[(2..6, 0)]), [(2, 2), (3, 7)]);
        // The place of the box itself is gone.
        assert_eq!(after(&all, &[(1..6, 0)]), [(2, 6)]);
        assert_eq!(after(&all, &[(0..1, 0), (6..8, 5)]), [(1, 5)]);
    }

    #[test]
    fn other_places_need_other_room() {
        let mut shown = shown(&[(2, 6)]);
        assert!(!shown.take(1, vec![swatch(2..9)]));
        assert_eq!(
            (shown.version, shown.swatches[0].range.clone()),
            (Some(1), 2..9)
        );
        assert!(shown.take(1, vec![swatch(2..6), swatch(7..9)]));
        // The old boxes stay until the text has room.
        assert_eq!(shown.swatches.len(), 1);
        shown.next = None;
        // After several edits at once the editor may have dropped the room.
        shown.follow(&Tracked::new([(0..0, 1), (1..1, 1)]));
        assert_eq!(shown.version, None);
        let same = shown.swatches.to_vec();
        assert!(shown.take(2, same));
    }

    #[test]
    fn edits_that_meet_are_not_made() {
        let edit = |range: Range<usize>| (range, String::new());
        let ordered = in_order(vec![edit(5..8), edit(0..0), edit(0..5)]).unwrap();
        assert_eq!(ordered, [edit(0..0), edit(0..5), edit(5..8)]);
        assert_eq!(in_order(vec![edit(4..8), edit(0..5)]), None);
    }
}
