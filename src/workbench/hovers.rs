//! Hovers of the text editors: what shows them, what keeps them there, and
//! what they say. The view draws the one that is visible.
use super::*;
use completions::layout::Frame;
use gpui::{App, Modifiers, MouseMoveEvent, Pixels, Point, ScrollHandle};
use gpui_kit::component::{
    input::{InputHitArea, Rope, RopeExt},
    text::TextViewState,
};
use host::{Commands, Hover, HoverText, Problem};
use std::{cell::Cell, ops::Range, rc::Rc};

pub(super) mod art;
pub(super) mod keys;
pub(super) mod rules;
pub(super) mod surface;
mod values;
use rules::Way;
use surface::Scrolled;

/// The editor does not color longer lines.
const LONG_LINE: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Enabled {
    On,
    Off,
    /// Only while the key is down that does not add cursors.
    Modifier,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Options {
    enabled: Enabled,
    /// Ctrl or Cmd adds cursors, so that Alt shows hovers.
    swapped: bool,
    pub delay: Duration,
    hiding: Duration,
    sticky: bool,
    pub above: bool,
}

impl Options {
    pub fn shows(&self, held: &Modifiers) -> bool {
        match self.enabled {
            Enabled::On => true,
            Enabled::Off => false,
            Enabled::Modifier if self.swapped => held.alt,
            Enabled::Modifier => held.control || held.platform,
        }
    }
}

impl settings::Settings {
    pub(super) fn hovering(&self, path: Option<&Path>, language: &str) -> Options {
        let get = |key| self.at(path, key, language);
        let time = |key, most| {
            let time = get(key).as_f64().unwrap_or(300.).clamp(0., most);
            Duration::from_millis(time as u64)
        };
        Options {
            enabled: match get("editor.hover.enabled") {
                Value::Bool(false) => Enabled::Off,
                Value::String(value) if value == "off" => Enabled::Off,
                Value::String(value) if value == "onKeyboardModifier" => Enabled::Modifier,
                _ => Enabled::On,
            },
            swapped: self.adds_with_secondary(path, language),
            delay: time("editor.hover.delay", 10_000.),
            hiding: time("editor.hover.hidingDelay", 600_000.),
            sticky: get("editor.hover.sticky") != false,
            above: get("editor.hover.above") != false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Mouse(Point<Pixels>),
    /// The box of a color was clicked.
    Click,
    Keyboard,
    /// Alt went down over the value of a debugger.
    Alt,
}

/// How a hover starts, and what it does then.
#[derive(Clone, Copy)]
struct Want {
    source: Source,
    focus: bool,
    /// An empty answer leaves the visible hover as it is.
    insist: bool,
    /// Whether to show where the text is defined, too.
    definition: bool,
    /// The part of an inlay hint that it is about, instead of the text.
    hint: Option<decorations::hints::Key>,
}

impl Want {
    fn mouse(at: Point<Pixels>, insist: bool) -> Self {
        Self {
            source: Source::Mouse(at),
            focus: false,
            insist,
            definition: false,
            hint: None,
        }
    }
}

/// Where the mouse is in an editor.
#[derive(Clone)]
struct Mouse {
    editor: Entity<EditorState>,
    at: Point<Pixels>,
    held: Modifiers,
}

/// What to do some time after a question.
type Step = fn(&mut Workbench, u64, &mut Context<Workbench>);

/// A question to the extensions. It stays after the answer, so that the same
/// place is not asked about again.
struct Ask {
    id: u64,
    editor: Entity<EditorState>,
    anchor: Range<usize>,
    want: Want,
    debug: bool,
    version: u64,
    scroll: Scrolled,
    /// It is too early to show anything.
    waits: bool,
    slow: bool,
    done: bool,
    hovers: Vec<Hover>,
    color: Option<Entity<colors::Picker>>,
    _timer: Option<Task<()>>,
}

/// Whether there is a fix for the first problem of a hover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Fixes {
    #[default]
    Asked,
    /// The answer takes some time.
    Slow,
    None,
    Some,
}

pub(super) enum Says {
    Problem(Box<Problem>),
    Color(Entity<colors::Picker>),
    Texts {
        hover: Hover,
        texts: Vec<(Entity<TextViewState>, HoverText)>,
    },
    Loading,
}

pub(super) struct Part {
    pub range: Range<usize>,
    pub says: Says,
}

/// The hover on the screen.
pub(super) struct Card {
    id: u64,
    pub editor: Entity<EditorState>,
    pub anchor: Range<usize>,
    hint: Option<decorations::hints::Key>,
    pub parts: Vec<Part>,
    pub fixes: Fixes,
    keyboard: bool,
    complete: bool,
    debug: bool,
    way: Way,
    version: u64,
    place: Scrolled,
    pub scroll: ScrollHandle,
    pub frame: Rc<Cell<Option<Frame>>>,
}

impl Card {
    /// The value of a debugger that the hover shows.
    pub fn value(&self) -> Option<&host::debug::Variable> {
        self.parts.iter().find_map(|part| match &part.says {
            Says::Texts { hover, .. } => hover.value.as_deref(),
            _ => None,
        })
    }

    /// Whether the hover has a list to work with.
    pub fn has_list(&self) -> bool {
        self.value().is_some_and(host::debug::Variable::expands)
    }

    /// Where the text starts that the hover is about.
    pub fn first(&self, line: usize) -> usize {
        let starts = self.parts.iter().map(|part| part.range.start);
        starts.fold(self.anchor.start, usize::min).max(line)
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.parts.iter().find_map(|part| match &part.says {
            Says::Problem(problem) => Some(&**problem),
            _ => None,
        })
    }

    pub fn narrowest(&self) -> f32 {
        match self.color() {
            Some(_) => rules::WITH_COLOR,
            None => rules::NARROWEST,
        }
    }

    pub fn color(&self) -> Option<&Entity<colors::Picker>> {
        self.parts.iter().find_map(|part| match &part.says {
            Says::Color(picker) => Some(picker),
            _ => None,
        })
    }

    /// What the text says that an extension can change, and how to ask.
    fn adjustable(&self, index: Option<usize>, more: bool) -> Option<u64> {
        let can = |hover: &Hover| if more { hover.more } else { hover.less };
        let texts = self.parts.iter().filter_map(|part| match &part.says {
            Says::Texts { hover, .. } => Some(hover),
            _ => None,
        });
        let mut texts = texts.skip(index.unwrap_or(0));
        let found = match index {
            Some(_) => texts.next().filter(|hover| can(hover)),
            None => texts.find(|hover| can(hover)),
        };
        found?.key
    }
}

pub(super) struct Hovers {
    pub card: Option<Card>,
    pub focus: FocusHandle,
    asked: Option<Ask>,
    mouse: Option<Mouse>,
    /// The mouse left the text of the hover a moment ago.
    hiding: Option<Task<()>>,
    /// A button went down outside of the hover.
    pressed: bool,
    /// Alt is down. The language has the word then, and not the debugger.
    alt: bool,
    /// Counts commands that need the hover to stay when their key hides it.
    kept: u64,
    /// The next frame gives the hover the keyboard.
    wants_focus: bool,
    /// What had the keyboard before, if that is in no tab.
    back: Option<FocusHandle>,
    fixing: u64,
    fix_timer: Option<Task<()>>,
}

impl Hovers {
    /// The editor below the hover, or the one that will have it.
    pub fn editor(&self) -> Option<&Entity<EditorState>> {
        let card = self.card.as_ref().map(|card| &card.editor);
        card.or(self.asked.as_ref().map(|ask| &ask.editor))
    }

    /// Two editors of a text have changed places. The hover stays where it is
    /// on the screen, and so does the mouse.
    pub fn exchange(&mut self, pair: [&Entity<EditorState>; 2], cx: &mut App) {
        let [first, second] = pair;
        let pickers = (self.asked.iter()).filter_map(|ask| ask.color.as_ref());
        for picker in pickers.chain(self.card.iter().filter_map(Card::color)) {
            picker.update(cx, |picker, _| picker.exchange(pair));
        }
        let mouse = self.mouse.as_mut().map(|mouse| &mut mouse.editor);
        let asked = self.asked.as_mut().map(|ask| &mut ask.editor);
        let card = self.card.as_mut().map(|card| &mut card.editor);
        for editor in [mouse, asked, card].into_iter().flatten() {
            if editor == first {
                *editor = second.clone();
            } else if editor == second {
                *editor = first.clone();
            }
        }
    }

    pub fn new(cx: &mut App) -> Self {
        Self {
            card: None,
            focus: cx.focus_handle(),
            asked: None,
            mouse: None,
            hiding: None,
            pressed: false,
            alt: false,
            kept: 0,
            wants_focus: false,
            back: None,
            fixing: 0,
            fix_timer: None,
        }
    }

    pub fn has_keyboard(&self, w: &Window, cx: &App) -> bool {
        self.card.is_some() && self.focus.contains_focused(w, cx)
    }

    /// The text that the hover is about, to mark it.
    pub fn marked(&self, editor: &Entity<EditorState>) -> Option<Range<usize>> {
        let card = self.card.as_ref().filter(|card| card.editor == *editor)?;
        let ranges = card.parts.iter().map(|part| &part.range);
        ranges.fold(None, |all: Option<Range<usize>>, range| {
            Some(all.map_or(range.clone(), |all| {
                all.start.min(range.start)..all.end.max(range.end)
            }))
        })
    }

    fn covers(&self, at: Point<Pixels>) -> bool {
        let frame = self.card.as_ref().and_then(|card| card.frame.get());
        frame.is_some_and(|frame| rules::distance(pair(at), frame) == 0.)
    }
}

fn pair(at: Point<Pixels>) -> (f32, f32) {
    (at.x.into(), at.y.into())
}

/// The letter under the mouse, or the end of the line close to it.
fn letter_at(editor: &EditorState, at: Point<Pixels>) -> Option<Range<usize>> {
    let hit = editor.hit_test(at).filter(|hit| !hit.spacer)?;
    let InputHitArea::Text { offset, .. } = hit.area else {
        return None;
    };
    // The nearest place for a cursor is at one side of the letter.
    let text = editor.text();
    let row = text.offset_to_point(offset).row;
    let line = text.slice_line(row).to_string();
    let start = text.line_start_offset(row);
    let column = (offset - start).min(line.len());
    let before = line[..column].chars().next_back();
    let after = line[column..].chars().next();
    let letters = [
        before.map(|c| offset - c.len_utf8()..offset),
        after.map(|c| offset..offset + c.len_utf8()),
    ];
    let under = letters.into_iter().flatten().find(|range| {
        let bounds = editor.range_to_bounds(range);
        bounds.is_some_and(|bounds| bounds.contains(&at))
    });
    if under.is_some() || after.is_some() {
        return under;
    }
    let end = editor.range_to_bounds(&(offset..offset))?;
    let height = editor.line_height()?;
    let near = at.x >= end.left() && at.x - end.left() < height / 5.;
    (near && (end.top()..end.top() + height).contains(&at.y)).then_some(offset..offset)
}

/// The problems that a place is part of, the worst first.
fn problems_at<'a>(
    problems: impl Iterator<Item = &'a Problem>,
    version: u64,
    text: &Rope,
    anchor: &Range<usize>,
) -> Vec<Part> {
    let line = text.offset_to_point(anchor.start).row;
    let mut parts: Vec<_> = problems
        .filter(|problem| (problem.line..=problem.end_line).contains(&line))
        .filter_map(|problem| Some((problem, problem.bytes(version, text)?)))
        .filter(|(_, range)| covers(range, anchor))
        .map(|(problem, range)| Part {
            range,
            says: Says::Problem(Box::new(problem.clone())),
        })
        .collect();
    let weight = |part: &Part| match &part.says {
        Says::Problem(problem) => match problem.severity.as_str() {
            "error" => 0,
            "warn" => 1,
            "info" => 2,
            _ => 3,
        },
        _ => 4,
    };
    parts.sort_by_key(weight);
    parts
}

fn covers(range: &Range<usize>, anchor: &Range<usize>) -> bool {
    range.start <= anchor.start && range.end >= anchor.end
}

fn bytes(range: &lsp_types::Range, text: &Rope) -> Range<usize> {
    let at = |p: lsp_types::Position| {
        let (line, character) = (p.line as usize, p.character as usize);
        Pos { line, character }.byte(text)
    };
    let (start, end) = (at(range.start), at(range.end));
    start..end.max(start)
}

/// Why a line has no colors, if it is too long for them. The setting is only
/// for grammars of extensions, and can't allow more than the editor.
fn too_long(
    bytes: usize,
    letters: impl FnOnce() -> usize,
    most: Option<u64>,
) -> Option<&'static str> {
    let most = most.map_or(usize::MAX, |most| most as usize);
    if most <= LONG_LINE && bytes >= most && letters() >= most {
        return Some(
            "Tokenization is skipped for long lines for performance reasons. This can be \
             configured via `editor.maxTokenizationLineLength`.",
        );
    }
    let reason = "Tokenization is skipped for long lines for performance reasons.";
    (bytes > LONG_LINE).then_some(reason)
}

fn texts_of(mut hover: Hover, cx: &mut App) -> Says {
    hover.value = hover.value.map(|item| Box::new(item.settle()));
    let view = |text: &HoverText, cx: &mut App| {
        let state = cx.new(|cx| TextViewState::markdown(&text.value, cx));
        (state, text.clone())
    };
    let texts = match &hover.value {
        // Readers hear the name too, but on the screen the mouse is there.
        Some(item) => {
            let value = values::fenced(&item.value);
            let text = HoverText {
                value,
                commands: Commands::All(false),
                base: None,
            };
            vec![view(&text, cx)]
        }
        None => hover.contents.iter().map(|text| view(text, cx)).collect(),
    };
    Says::Texts { hover, texts }
}

impl Workbench {
    /// The tab with an editor, and the file that it shows.
    fn hovered(&self, editor: &Entity<EditorState>) -> Option<(usize, &Document)> {
        let shows = |tab: &Tab| {
            let twin = matches!(tab, Tab::Twin(book) if book.has_editor(editor));
            twin || tab.editor() == Some(editor) || tab.texts().any(|doc| doc.editor == *editor)
        };
        let ix = self.tabs.iter().position(shows)?;
        let doc = match &self.tabs[ix] {
            Tab::Notebook(_) | Tab::Diff(..) => self.text_in(editor.entity_id())?,
            Tab::Twin(_) => self.text_behind(editor.entity_id())?,
            _ => self.text_of(ix)?,
        };
        doc.key().is_some().then_some((ix, doc))
    }

    /// Where the text is on the screen, to notice when it moves.
    fn scrolled(&self, editor: &Entity<EditorState>, cx: &App) -> Scrolled {
        match self.surface_of(editor) {
            Some(surface) => surface.scrolled(),
            None => (0, editor.read(cx).scroll_offset()),
        }
    }

    pub(super) fn hover_options(&self, editor: &Entity<EditorState>) -> Option<Options> {
        Some(self.subject(editor)?.options)
    }

    /// The mouse moved, over this editor or elsewhere.
    pub(super) fn hover_mouse(
        &mut self,
        editor: &Entity<EditorState>,
        over: bool,
        event: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The color can also be picked outside of its box.
        if self.picks_color(cx) {
            self.hovers.hiding = None;
            return;
        }
        self.hovers.alt = event.modifiers.alt;
        if over {
            self.swatch_hovered(editor, event.position, w, cx);
        }
        let hovers = &self.hovers;
        let mine = |other: &Entity<EditorState>| other == editor;
        let on_card = hovers.card.as_ref().is_some_and(|card| mine(&card.editor))
            && hovers.covers(event.position);
        let aim = (over && !on_card).then_some(event.position);
        self.aim_hint(editor.entity_id(), aim, event.modifiers, cx);
        let hovers = &self.hovers;
        let known = hovers.mouse.as_ref().map(|mouse| mouse.editor.clone());
        if !over && !on_card {
            if known.as_ref().is_some_and(mine) {
                self.hovers.mouse = None;
                self.hide_hover(cx);
            }
            return;
        }
        if known.is_some_and(|known| known != *editor) {
            self.hide_hover(cx);
        }
        if self.hovers.pressed && event.pressed_button.is_none() {
            self.hovers.pressed = false;
        }
        if self.hovers.pressed && !on_card {
            // The hover would cover what the mouse selects.
            self.hovers.mouse = None;
            return self.hide_hover(cx);
        }
        self.hovers.mouse = Some(Mouse {
            editor: editor.clone(),
            at: event.position,
            held: event.modifiers,
        });
        let Some(options) = self.hover_options(editor) else {
            return;
        };
        let Some(card) = &self.hovers.card else {
            return self.follow_mouse(cx);
        };
        let picker = card.color().filter(|_| mine(&card.editor));
        let on_color = picker.is_some_and(|picker| {
            let start = picker.read(cx).range.start;
            on_card || self.swatch_at(editor, event.position) == Some(start)
        });
        let sticky = options.sticky || card.has_list();
        if self.hovers.has_keyboard(w, cx) || sticky && (card.keyboard || on_card) || on_color {
            self.hovers.hiding = None;
        } else if !sticky || options.hiding.is_zero() {
            self.follow_mouse(cx);
        } else if self.hovers.hiding.is_none() {
            self.hovers.hiding = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(options.hiding).await;
                let _ = this.update(cx, |app, cx| {
                    app.hovers.hiding = None;
                    app.follow_mouse(cx);
                });
            }));
        }
    }

    pub(super) fn hover_pressed(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.hovers.covers(at) && !self.hits_swatch(at) {
            self.hovers.pressed = true;
            self.hide_hover(cx);
        }
    }

    pub(super) fn hover_modifiers(&mut self, held: Modifiers, cx: &mut Context<Self>) {
        let Some(mouse) = &mut self.hovers.mouse else {
            return;
        };
        let more = held != mouse.held;
        mouse.held = held;
        let (editor, at) = (mouse.editor.clone(), mouse.at);
        let aim = (!self.hovers.covers(at)).then_some(at);
        self.aim_hint(editor.entity_id(), aim, held, cx);
        let options = self.hover_options(&editor);
        if options.is_some_and(|options| {
            more && options.enabled == Enabled::Modifier && options.shows(&held)
        }) && self.hovers.card.is_none()
        {
            self.follow_mouse(cx);
        }
    }

    /// Shows, keeps or hides a hover for the last place of the mouse.
    fn follow_mouse(&mut self, cx: &mut Context<Self>) {
        let Some(mouse) = self.hovers.mouse.clone() else {
            return;
        };
        let Some(options) = self.hover_options(&mouse.editor) else {
            return self.hide_hover(cx);
        };
        if !options.shows(&mouse.held) {
            return self.hide_hover(cx);
        }
        // The editor takes the box of a color for the letter before it.
        let swatch = self.swatch_at(&mouse.editor, mouse.at);
        let anchor = match (self.hovers.covers(mouse.at), swatch) {
            (true, _) => None,
            (false, Some(start)) => Some(start..start),
            (false, None) => {
                let editor = mouse.editor.entity_id();
                let content = self.decorations.content_at(editor, mouse.at);
                match (content, self.surface_of(&mouse.editor)) {
                    (Some(at), _) => Some(at..at),
                    (None, Some(surface)) => surface.letter(mouse.editor.read(cx).text(), mouse.at),
                    (None, None) => letter_at(mouse.editor.read(cx), mouse.at),
                }
            }
        };
        let hint = self.hint_under(mouse.editor.entity_id(), mouse.at);
        let hint = hint.filter(|_| !self.hovers.covers(mouse.at));
        let want = |insist| Want {
            hint,
            ..Want::mouse(mouse.at, insist)
        };
        let Some(card) = &mut self.hovers.card else {
            match anchor {
                Some(anchor) => self.ask_hover(mouse.editor, anchor, want(false), cx),
                None => self.hide_hover(cx),
            }
            return;
        };
        let frame = card.frame.get();
        let sticky = options.sticky || card.has_list();
        if sticky && frame.is_some_and(|frame| card.way.closer(pair(mouse.at), frame)) {
            // What is under the mouse can replace the hover, but not hide it.
            if let Some(anchor) = anchor {
                self.ask_hover(mouse.editor, anchor, want(true), cx);
            }
            return;
        }
        let Some(anchor) = anchor else {
            return self.hide_hover(cx);
        };
        self.move_hover(mouse.editor, anchor, want(false), cx);
    }

    /// Keeps what a visible hover says about another place too.
    fn move_hover(
        &mut self,
        editor: Entity<EditorState>,
        anchor: Range<usize>,
        want: Want,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = &mut self.hovers.card {
            if card.anchor == anchor && card.editor == editor && card.hint == want.hint {
                return;
            }
            let text = editor.read(cx).text();
            let line = |at| text.offset_to_point(at).row;
            let near = card.hint == want.hint
                && card.editor == editor
                && line(card.anchor.start) == line(anchor.start);
            card.parts.retain(|part| {
                near && !matches!(part.says, Says::Loading) && covers(&part.range, &anchor)
            });
            if card.parts.is_empty() {
                self.close_hover(cx);
            }
            cx.notify();
        }
        self.ask_hover(editor, anchor, want, cx);
    }

    fn ask_hover(
        &mut self,
        editor: Entity<EditorState>,
        anchor: Range<usize>,
        want: Want,
        cx: &mut Context<Self>,
    ) {
        let asked = self.hovers.asked.as_ref();
        let clicked = want.source == Source::Click;
        if asked.is_some_and(|ask| {
            ask.anchor == anchor
                && ask.editor == editor
                && ask.want.hint == want.hint
                && (ask.want.source == Source::Click) == clicked
        }) {
            return;
        }
        self.drop_ask();
        let Some(subject) = self.subject(&editor) else {
            return;
        };
        let (version, options) = (subject.version, subject.options);
        let delay = match self.frame_context(&subject.key) {
            Some(_) => values::delay(options.delay),
            None => options.delay,
        };
        let id = self.language.next_id();
        let timer = matches!(want.source, Source::Mouse(_)).then(|| {
            cx.spawn(async move |this, cx| {
                let half = delay / 2;
                let steps: [(Duration, Step); 3] = [
                    (half, Self::send_ask),
                    (delay - half, Self::show_answer),
                    (delay * 2, |app, id, cx| {
                        let ask = app.hovers.asked.as_mut().filter(|ask| ask.id == id);
                        if let Some(ask) = ask.filter(|ask| !ask.done) {
                            ask.slow = true;
                            app.show_answer(id, cx);
                        }
                    }),
                ];
                for (time, step) in steps {
                    cx.background_executor().timer(time).await;
                    if this.update(cx, |app, cx| step(app, id, cx)).is_err() {
                        break;
                    }
                }
            })
        });
        let scroll = self.scrolled(&editor, cx);
        let at_once = timer.is_none();
        self.hovers.asked = Some(Ask {
            id,
            editor,
            anchor,
            want,
            debug: false,
            version,
            scroll,
            waits: true,
            slow: false,
            done: false,
            hovers: vec![],
            color: None,
            _timer: timer,
        });
        if at_once {
            self.send_ask(id, cx);
            self.show_answer(id, cx);
        }
    }

    fn send_ask(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(ask) = self.hovers.asked.as_ref().filter(|ask| ask.id == id) else {
            return;
        };
        let Some(subject) = self.subject(&ask.editor) else {
            return self.hide_hover(cx);
        };
        let (path, version) = (&subject.key, subject.version);
        let silent = self.host.is_none();
        let context = self.frame_context(path);
        let position = Pos::at(ask.editor.read(cx).text(), ask.anchor.start);
        let question = json!({
            "type":"language", "feature":"hover", "id":id, "path":path, "version":version,
            "position":position, "debugContext":context, "definition":ask.want.definition,
            "hint":ask.want.hint,
        });
        if !silent {
            self.send(question);
        }
        let about_text = ask.want.hint.is_none();
        let (debug, done) = (context.is_some(), silent);
        let (editor, anchor) = (ask.editor.clone(), ask.anchor.clone());
        let by_mouse = matches!(ask.want.source, Source::Mouse(_));
        let color = match done || !about_text {
            true => None,
            false => self.color_picker_at(&editor, &anchor, by_mouse, cx),
        };
        if let Some(ask) = &mut self.hovers.asked {
            (ask.debug, ask.done, ask.color) = (debug, done, color);
        }
    }

    /// The debugger to ask about a file. Alt asks the language instead.
    fn frame_context(&self, path: &Path) -> Option<&str> {
        // A cell has it wherever the user works.
        let is_here = self.active_path() == Some(path) || texts::is_cell(path);
        let asks = is_here && !self.hovers.alt;
        self.debug.local_frame_context(path).filter(|_| asks)
    }

    /// Alt went down or up. While it is down, the hover of the language is in
    /// the place of the debugger's, as in Code - OSS.
    pub(super) fn hover_alt(&mut self, held: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.hovers.alt, held) == held {
            return;
        }
        let Some(card) = &self.hovers.card else {
            if self.hovers.asked.as_ref().is_some_and(|ask| ask.debug) {
                self.hide_hover(cx);
            }
            return;
        };
        let (editor, anchor) = (card.editor.clone(), card.anchor.clone());
        let is_value = card.value().is_some();
        if held && is_value {
            self.hide_hover(cx);
            let want = Want {
                source: Source::Alt,
                focus: false,
                insist: false,
                definition: false,
                hint: None,
            };
            self.move_hover(editor, anchor, want, cx);
        } else if !held && !is_value && !card.keyboard {
            let key = self.subject(&editor).map(|subject| subject.key);
            if key.is_some_and(|key| self.frame_context(&key).is_some()) {
                self.hide_hover(cx);
            }
        }
    }

    /// Shows the picker of a color whose box was clicked.
    pub(super) fn hover_swatch(
        &mut self,
        editor: &Entity<EditorState>,
        start: usize,
        cx: &mut Context<Self>,
    ) {
        let card = self.hovers.card.as_ref();
        if card.is_some_and(|card| card.color().is_some()) || self.hovered(editor).is_none() {
            return;
        }
        let text = editor.read(cx).text();
        let row = text.offset_to_point(start).row;
        let line = text.slice_line(row).to_string();
        let first = line[start - text.line_start_offset(row)..].chars().next();
        let at = start + first.map_or(0, char::len_utf8);
        let want = Want {
            source: Source::Click,
            focus: false,
            insist: false,
            definition: false,
            hint: None,
        };
        self.move_hover(editor.clone(), at..at, want, cx);
    }

    /// The formats of a color are known, so that a hover can show it.
    pub(super) fn hover_color_known(
        &mut self,
        picker: &Entity<colors::Picker>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ask) = &self.hovers.asked
            && ask.color.as_ref() == Some(picker)
            && !ask.waits
            && self.hovers.card.as_ref().and_then(Card::color) != Some(picker)
        {
            self.show_answer(ask.id, cx);
        }
    }

    /// Whether the mouse moves in the picker of the hover.
    fn picks_color(&self, cx: &App) -> bool {
        let picker = self.hovers.card.as_ref().and_then(Card::color);
        picker.is_some_and(|picker| picker.read(cx).model.slide.is_some())
    }

    /// The picker of the hover has changed the text, so that the hover stays.
    pub(super) fn hover_color_written(
        &mut self,
        picker: &Entity<colors::Picker>,
        edits: &document::Tracked,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = &self.hovers.card else {
            return;
        };
        if card.color() != Some(picker) {
            return;
        }
        let Some((_, doc)) = self.hovered(&card.editor) else {
            return;
        };
        let (version, scroll) = (doc.version, self.scrolled(&card.editor, cx));
        let written = picker.read(cx).range.clone();
        let place = |range: &Range<usize>| {
            let start = edits.place(range.start, true);
            start..edits.place(range.end, false).max(start)
        };
        if let Some(card) = &mut self.hovers.card {
            for part in &mut card.parts {
                part.range = match part.says {
                    Says::Color(_) => written.clone(),
                    _ => place(&part.range),
                };
            }
            card.anchor = written.start..written.start;
            (card.version, card.place) = (version, scroll);
        }
        // What is still asked for was about the old text.
        self.hovers.hiding = None;
        self.drop_ask();
        cx.notify();
    }

    pub(super) fn hover_answer(
        &mut self,
        id: u64,
        hovers: Vec<Hover>,
        done: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(ask) = self.hovers.asked.as_mut().filter(|ask| ask.id == id) else {
            if done && hovers.iter().any(|hover| hover.key.is_some()) {
                self.send(json!({"type":"releaseHovers","id":id}));
            }
            return;
        };
        ask.hovers = hovers;
        ask.done = done;
        if !ask.waits {
            self.show_answer(id, cx);
        }
    }

    /// Makes a hover of what is known so far.
    fn show_answer(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(ask) = self.hovers.asked.as_mut().filter(|ask| ask.id == id) else {
            return;
        };
        ask.waits = false;
        // The debugger has the first word, and the others only without a value.
        if ask.debug && !ask.done && ask.hovers.is_empty() {
            return;
        }
        let (editor, anchor) = (ask.editor.clone(), ask.anchor.clone());
        let (version, slow) = (ask.version, ask.slow);
        let is_hint = ask.want.hint.is_some();
        // An extension takes its time to say how a color can be written.
        let color = ask.color.clone();
        let is_known = |picker: &Entity<colors::Picker>| picker.read(cx).model.is_known();
        let done = ask.done && color.as_ref().is_none_or(is_known);
        let color = color.filter(is_known);
        let hovers = ask.hovers.clone();
        let subject = self.subject(&editor);
        let Some(subject) = subject.filter(|subject| subject.version == version) else {
            return self.hide_hover(cx);
        };
        let doc = subject.doc;
        let text = editor.read(cx).text().clone();
        // A hint has its own hovers, and none of the text next to it.
        let mut parts = match doc.filter(|_| !is_hint) {
            Some(doc) => self.problem_parts(doc, &text, &anchor),
            None => vec![],
        };
        if let Some(picker) = color {
            parts.push(Part {
                range: picker.read(cx).range.clone(),
                says: Says::Color(picker),
            });
        }
        for hover in hovers {
            let range = hover.range.as_ref().map(|range| bytes(range, &text));
            parts.push(Part {
                range: range.unwrap_or_else(|| anchor.clone()),
                says: texts_of(hover, cx),
            });
        }
        let long = doc.and_then(|doc| self.long_line(doc, &text, &anchor));
        if let Some(hover) = long.filter(|_| !is_hint) {
            parts.push(Part {
                range: anchor.clone(),
                says: texts_of(hover, cx),
            });
        }
        let said = self.decorations.said(editor.entity_id(), &text, &anchor);
        for (range, says) in said.into_iter().filter(|_| !is_hint) {
            let contents = says.to_vec();
            let says = Hover {
                contents,
                ..Default::default()
            };
            parts.push(Part {
                range,
                says: texts_of(says, cx),
            });
        }
        let tests = self.test_words(editor.entity_id(), &text, &anchor);
        if let Some(text) = tests.filter(|_| !is_hint) {
            let says = Hover {
                contents: vec![text],
                ..Default::default()
            };
            parts.push(Part {
                range: anchor.clone(),
                says: texts_of(says, cx),
            });
        }
        let notes = self.letter_notes(editor.entity_id(), &anchor, cx);
        for note in notes.into_iter().filter(|_| !is_hint) {
            let text = HoverText {
                value: format!("{} {}", note.text, note.link),
                commands: Commands::Some(vec![lookalikes::CHOOSE.into()]),
                base: None,
            };
            let contents = vec![text];
            let says = Hover {
                contents,
                ..Default::default()
            };
            parts.push(Part {
                range: note.range,
                says: texts_of(says, cx),
            });
        }
        if slow && !done {
            parts.push(Part {
                range: anchor.clone(),
                says: Says::Loading,
            });
        }
        // The value of a debugger is there alone.
        let is_value = |part: &Part| match &part.says {
            Says::Texts { hover, .. } => hover.value.is_some(),
            _ => false,
        };
        if parts.iter().any(is_value) {
            parts.retain(is_value);
        }
        let Some(ask) = &self.hovers.asked else {
            return;
        };
        if let Some(card) = &self.hovers.card
            && card.complete
            && (!done || parts.is_empty() && ask.want.insist)
        {
            return;
        }
        let in_use = |picker: &Entity<colors::Picker>| picker.read(cx).model.is_busy();
        if self
            .hovers
            .card
            .as_ref()
            .and_then(Card::color)
            .is_some_and(in_use)
        {
            return;
        }
        if parts.is_empty() {
            return self.close_hover(cx);
        }
        let start = match ask.want.source {
            Source::Mouse(at) => Some(pair(at)),
            Source::Click | Source::Keyboard | Source::Alt => None,
        };
        let focus = ask.want.focus;
        let mut card = Card {
            id,
            editor,
            anchor,
            hint: ask.want.hint,
            parts,
            fixes: Fixes::Asked,
            keyboard: ask.want.source == Source::Keyboard,
            complete: done,
            debug: ask.debug,
            way: Way::from(start),
            version,
            place: ask.scroll,
            scroll: ScrollHandle::new(),
            frame: Default::default(),
        };
        let old = self.hovers.card.take();
        let is_new = old.as_ref().is_none_or(|old| old.id != id);
        if let Some(old) = old {
            if old.problem() == card.problem() {
                card.fixes = old.fixes;
            }
            if old.id == id {
                (card.way, card.scroll, card.frame) = (old.way, old.scroll, old.frame);
            } else {
                self.release_hovers(old.id);
            }
        }
        let value = card.value().map(|item| item.reference);
        self.hovers.card = Some(card);
        match value {
            None => self.debug.end_hover(),
            Some(reference) if is_new => {
                if let Some(id) = self.debug.hover_over(reference) {
                    self.variable_action("variables", id);
                }
            }
            Some(_) => {}
        }
        self.find_fixes(cx);
        self.hovers.wants_focus |= focus;
        cx.notify();
    }

    pub(super) fn problem_parts(
        &self,
        doc: &Document,
        text: &Rope,
        anchor: &Range<usize>,
    ) -> Vec<Part> {
        let key = doc.key().map(diff::sides::subject);
        let mine = |problem: &&Problem| Some(problem.path.as_path()) == key;
        let hints = key.map_or_else(Vec::new, |path| self.policy_hints(path, text));
        let known = (self.problems.iter().chain(&self.quiet_problems)).chain(&hints);
        problems_at(known.filter(mine), self.problem_version(doc), text, anchor)
    }

    /// Tells why a very long line has no colors.
    fn long_line(&self, doc: &Document, text: &Rope, anchor: &Range<usize>) -> Option<Hover> {
        let set = |key| self.settings.at(doc.place(), key, doc.language());
        let row = text.offset_to_point(anchor.start).row;
        let line = text.slice_line(row);
        let most = set("editor.maxTokenizationLineLength").as_u64();
        let own = document::has_parser(doc.language());
        let reason = too_long(
            line.len(),
            || line.chars().map(char::len_utf16).sum(),
            most.filter(|_| !own),
        )?;
        (set("editor.hover.showLongLineWarning") != false).then(|| Hover {
            contents: vec![HoverText {
                value: format!(
                    "{} [{}](command:{})",
                    say(reason),
                    say("Don't Show Again"),
                    keys::NO_WARNING
                ),
                commands: Commands::Some(vec![keys::NO_WARNING.into()]),
                base: None,
            }],
            ..Default::default()
        })
    }

    pub(super) fn release_hovers(&self, id: u64) {
        self.send(json!({"type":"releaseHovers","id":id}));
    }

    fn drop_ask(&mut self) {
        let Some(ask) = self.hovers.asked.take() else {
            return;
        };
        if !ask.done {
            self.send(json!({"type":"cancelLookup","id":ask.id}));
        } else if self
            .hovers
            .card
            .as_ref()
            .is_none_or(|card| card.id != ask.id)
        {
            self.release_hovers(ask.id);
        }
    }

    fn close_hover(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.hovers.card.take() {
            if self
                .hovers
                .asked
                .as_ref()
                .is_none_or(|ask| ask.id != card.id)
            {
                self.release_hovers(card.id);
            }
            self.hovers.fix_timer = None;
            self.debug.end_hover();
            cx.notify();
        }
    }

    pub(super) fn hide_hover(&mut self, cx: &mut Context<Self>) {
        self.hovers.hiding = None;
        self.close_hover(cx);
        self.drop_ask();
    }

    pub(super) fn clear_debug_hover(&mut self, cx: &mut Context<Self>) {
        let hovers = &self.hovers;
        if hovers.card.as_ref().is_some_and(|card| card.debug)
            || hovers.asked.as_ref().is_some_and(|ask| ask.debug)
        {
            self.hide_hover(cx);
        }
    }

    /// Hides a hover whose text changed or moved, and gives the keyboard back.
    pub(super) fn sync_hover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let hovers = &self.hovers;
        let card = (hovers.card.as_ref()).map(|card| (&card.editor, card.version, card.place));
        let ask = (hovers.asked.as_ref()).map(|ask| (&ask.editor, ask.version, ask.scroll));
        let stale = card.into_iter().chain(ask).any(|(editor, version, place)| {
            self.subject(editor).is_none_or(|subject| {
                subject.version != version || !subject.visible || self.scrolled(editor, cx) != place
            })
        });
        if stale {
            self.hide_hover(cx);
        }
        let wanted = std::mem::take(&mut self.hovers.wants_focus);
        let focused = self.hovers.focus.contains_focused(w, cx);
        if let Some(card) = &self.hovers.card {
            if wanted {
                if !focused {
                    let elsewhere = self.hovered(&card.editor).is_none();
                    self.hovers.back = w.focused(cx).filter(|_| elsewhere);
                }
                let list = self.debug.hover.list.focus.as_ref();
                let list = list.filter(|_| card.has_list());
                w.focus(list.unwrap_or(&self.hovers.focus), cx);
            }
        } else if focused {
            match self.hovers.back.take() {
                Some(back) => w.focus(&back, cx),
                None => self.focus_editor(w, cx),
            }
        }
    }

    /// Shows a hover at the cursor, or moves the keyboard to the visible one.
    pub(super) fn show_hover(&mut self, args: &Value, definition: bool, cx: &mut Context<Self>) {
        let focus = match &args["focus"] {
            Value::Bool(true) => "autoFocusImmediately",
            Value::String(value) => value.as_str(),
            _ => "focusIfVisible",
        };
        self.hovers.kept += 1;
        if self.hovers.card.is_none() || definition {
            self.hide_hover(cx);
        } else if focus != "noAutoFocus" {
            self.hovers.wants_focus = true;
            return cx.notify();
        }
        let Some((editor, cursor)) = self.hover_target(cx) else {
            return self.message("info", "Open a saved document first.", cx);
        };
        self.hovers.mouse = None;
        self.hovers.hiding = None;
        let want = Want {
            source: Source::Keyboard,
            focus: definition || focus == "autoFocusImmediately",
            insist: false,
            definition,
            hint: None,
        };
        self.move_hover(editor, cursor..cursor, want, cx);
    }

    /// Asks an extension for more or less of a text.
    pub(super) fn adjust_hover(&mut self, key: u64, more: bool) {
        let delta = if more { 1 } else { -1 };
        self.send(json!({"type":"hoverVerbosity","key":key,"delta":delta}));
    }

    pub(super) fn hover_changed(&mut self, key: u64, hover: Option<Hover>, cx: &mut Context<Self>) {
        let (Some(hover), Some(card)) = (hover, &mut self.hovers.card) else {
            return;
        };
        let part = card.parts.iter_mut().find(|part| match &part.says {
            Says::Texts { hover, .. } => hover.key == Some(key),
            _ => false,
        });
        if let Some(part) = part {
            if let Some(range) = &hover.range {
                part.range = bytes(range, card.editor.read(cx).text());
            }
            part.says = texts_of(hover, cx);
            cx.notify();
        }
    }

    /// Whether the user can change the file of a hover.
    pub(super) fn hover_writable(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        self.hovered(editor)
            .is_some_and(|(_, doc)| self.can_edit(doc, cx))
    }

    fn find_fixes(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &self.hovers.card else {
            return;
        };
        if card.fixes != Fixes::Asked || !self.hover_writable(&card.editor, cx) {
            return;
        }
        let Some((_, doc)) = self.hovered(&card.editor) else {
            return;
        };
        let Some(problem) = card.problem() else {
            return;
        };
        let session = self.hovers.fixing + 1;
        self.send(json!({
            "type":"codeActions", "purpose":"hover", "session":session, "path":doc.key(),
            "version":doc.version, "start":start(problem), "end":end(problem),
        }));
        self.hovers.fixing = session;
        self.hovers.fix_timer = Some(cx.spawn(async move |this, cx| {
            let time = Duration::from_millis(200);
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |app, cx| {
                let card = app.hovers.card.as_mut();
                if let Some(card) = card.filter(|card| card.fixes == Fixes::Asked) {
                    card.fixes = Fixes::Slow;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn fixes_found(&mut self, found: &host::CodeActions, cx: &mut Context<Self>) {
        if found.session == self.hovers.fixing
            && let Some(card) = &mut self.hovers.card
        {
            card.fixes = match found.count {
                0 => Fixes::None,
                _ => Fixes::Some,
            };
            self.hovers.fix_timer = None;
            cx.notify();
        }
    }

    /// Lets the user choose a fix for the first problem of the hover.
    pub(super) fn fix_hovered(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = &self.hovers.card else {
            return;
        };
        let (Some((_, doc)), Some(problem)) = (self.hovered(&card.editor), card.problem()) else {
            return;
        };
        let event = json!({
            "type":"language", "feature":"codeAction", "command":"hover", "path":doc.key(),
            "version":doc.version, "anchor":start(problem), "position":end(problem),
        });
        // The host asks the active editor.
        let index = self.hovered(&card.editor).map(|(ix, _)| ix);
        if let Some(ix) = index.filter(|&ix| ix != self.active) {
            self.activate(ix, w, cx);
        }
        self.send(event);
        self.hide_hover(cx);
    }

    /// Shows the first problem of the hover in the list of all problems.
    pub(super) fn view_hovered(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let problem = self.hovers.card.as_ref().and_then(Card::problem).cloned();
        self.hide_hover(cx);
        if let Some(problem) = problem {
            self.show_problem(&problem, w, cx);
        }
    }

    /// Follows a link in a hover.
    pub(super) fn follow_hover(
        &mut self,
        link: &str,
        allowed: &Commands,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((id, args)) = rules::command(link, allowed) {
            self.send(json!({"type":"command","id":id,"args":args}));
        } else if let Some((path, place)) = document_links::local_target(link) {
            let (start, end) = place.unwrap_or_default();
            self.go_to_target(&language::Target { path, start, end }, w, cx);
        } else if let Some(page) = rules::page(link) {
            self.open_page(&page, sites::From::Elsewhere, false, w, cx);
        }
    }

    pub(super) fn show_related(
        &mut self,
        path: PathBuf,
        start: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hide_hover(cx);
        let end = start;
        self.go_to_target(&language::Target { path, start, end }, w, cx);
    }
}

fn start(problem: &Problem) -> Pos {
    Pos {
        line: problem.line,
        character: problem.character,
    }
}

fn end(problem: &Problem) -> Pos {
    Pos {
        line: problem.end_line,
        character: problem.end_character,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_line_names_the_setting_only_if_that_decides() {
        let read = |bytes: usize, most| {
            super::too_long(bytes, || bytes, most).map(|text| text.contains("configured via"))
        };
        assert_eq!(read(3_000, None), None);
        assert_eq!(read(10_001, None), Some(false));
        assert_eq!(read(10_001, Some(20_000)), Some(false));
        assert_eq!(read(3_000, Some(20_000)), None);
        assert_eq!(read(3_000, Some(3_000)), Some(true));
        assert_eq!(read(2_999, Some(3_000)), None);
        // Letters count, not bytes.
        assert_eq!(super::too_long(4_000, || 2_000, Some(3_000)), None);
    }

    use super::*;

    #[test]
    fn ranges_after_an_emoji_keep_their_text() {
        let lookup: host::Lookup = serde_json::from_value(json!({
            "feature":"hover", "version":1, "path":"/tmp/program", "debugContext":"session:1",
            "hovers":[{
                "contents":[{"value":"count = 7","commands":false}, {"value":"b","commands":["c"]}],
                "range":{"start":{"line":0,"character":3},"end":{"line":0,"character":8}},
            }],
        }))
        .unwrap();
        assert_eq!(lookup.debug_context.as_deref(), Some("session:1"));
        let [hover] = lookup.hovers.as_slice() else {
            panic!("{:?}", lookup.hovers);
        };
        assert_eq!(hover.contents[1].commands, Commands::Some(vec!["c".into()]));
        assert!(!hover.more && !hover.less && hover.key.is_none());
        let text = Rope::from("😀 count");
        let range = bytes(hover.range.as_ref().unwrap(), &text);
        assert_eq!(range, "😀 ".len()..text.len());
    }

    fn problem(severity: &str, line: usize, from: usize, to: usize) -> Problem {
        Problem {
            severity: severity.into(),
            message: severity.into(),
            model_version_id: Some(1),
            line,
            character: from,
            end_line: line,
            end_character: to,
            ..Default::default()
        }
    }

    #[test]
    fn a_hover_starts_with_the_worst_problem_under_it() {
        let text = Rope::from("one two\nthree");
        let all = [
            problem("info", 0, 0, 7),
            problem("error", 0, 4, 7),
            problem("warn", 0, 0, 3),
            problem("error", 1, 0, 5),
        ];
        let found = |version, anchor: Range<usize>| -> Vec<_> {
            let parts = problems_at(all.iter(), version, &text, &anchor);
            let one = |part: Part| match part.says {
                Says::Problem(problem) => (problem.severity, part.range),
                _ => unreachable!(),
            };
            parts.into_iter().map(one).collect()
        };
        let [error, info] = [("error".to_owned(), 4..7), ("info".to_owned(), 0..7)];
        assert_eq!(found(1, 5..6), [error, info.clone()]);
        assert_eq!(found(1, 3..4), [info]);
        assert_eq!(found(1, 9..10), [("error".to_owned(), 8..13)]);
        // The text has changed since.
        assert_eq!(found(2, 5..6), []);
    }

    #[test]
    fn hovers_can_wait_for_a_key() {
        let options = |enabled, swapped| Options {
            enabled,
            swapped,
            delay: Duration::ZERO,
            hiding: Duration::ZERO,
            sticky: true,
            above: true,
        };
        let none = Modifiers::default();
        let (alt, control) = (Modifiers::alt(), Modifiers::control());
        assert!(options(Enabled::On, false).shows(&none));
        assert!(!options(Enabled::Off, false).shows(&control));
        let shows = |swapped, held| options(Enabled::Modifier, swapped).shows(held);
        assert!(!shows(false, &none) && !shows(false, &alt) && shows(false, &control));
        assert!(!shows(true, &none) && shows(true, &alt) && !shows(true, &control));
    }
}
